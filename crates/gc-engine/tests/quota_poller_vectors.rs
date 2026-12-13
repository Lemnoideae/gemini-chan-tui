//! Node vectors for asynchronous quota state transitions.
use gc_engine::sources::quota_poller::QuotaPollState;
use serde_json::{Value, json};
#[test]
fn quota_poll_state_should_match_deferred_node_refreshes() {
    let data: Value = serde_json::from_str(include_str!("vectors/quota-poller.json")).unwrap();
    for script in data["scripts"].as_array().unwrap() {
        let mut state = QuotaPollState::new(
            script["enabled"].as_bool().unwrap(),
            script["fetcher"].as_bool().unwrap(),
            900_000.0,
        );
        let mut fetches = 0;
        let mut updates = 0;
        for row in script["rows"].as_array().unwrap() {
            let now = row["now"].as_f64().unwrap();
            let started = match row["op"].as_str().unwrap() {
                "start" => state.start(),
                "refresh" => state.begin_refresh(),
                "complete" => {
                    if state.complete(row.get("value").cloned(), now) {
                        updates += 1;
                    }
                    false
                }
                "reject" => {
                    if state.complete(None, now) {
                        updates += 1;
                    }
                    false
                }
                "dispose" => {
                    state.dispose();
                    false
                }
                "current" => false,
                other => panic!("unknown operation {other}"),
            };
            if started {
                fetches += 1;
            }
            let current = state.current(now);
            let actual = json!({"quota":current.quota,"quotaUpdatedAt":current.quota_updated_at,"stale":current.stale});
            assert_eq!(
                gc_core::json::to_js_string(&actual),
                gc_core::json::to_js_string(&row["current"]),
                "{row}"
            );
            assert_eq!(started, row["started"].as_bool().unwrap(), "{row}");
            assert_eq!(
                state.is_refreshing(),
                row["refreshing"].as_bool().unwrap(),
                "{row}"
            );
            assert_eq!(fetches, row["fetches"].as_u64().unwrap(), "{row}");
            assert_eq!(updates, row["updates"].as_u64().unwrap(), "{row}");
        }
    }
}
#[cfg(feature = "oracle")]
#[test]
fn quota_poller_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-quota-poller.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

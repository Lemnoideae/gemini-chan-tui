//! Differential tests for source precedence in companion quota resolution.
use gc_engine::{
    clock::LocalClock,
    engine::quota::{QuotaError, QuotaOptions, resolve_quota},
    sources::quota_poller::CurrentQuota,
};
use serde_json::Value;
#[test]
fn quota_resolution_should_match_node_precedence_and_freshness() {
    let rows: Vec<Value> =
        serde_json::from_str(include_str!("vectors/resolve-quota.json")).unwrap();
    let clock = LocalClock::new(jiff::tz::TimeZone::UTC);
    for row in rows {
        let agy = &row["agy"];
        let current = CurrentQuota {
            quota: agy.get("quota").filter(|q| !q.is_null()).cloned(),
            quota_updated_at: agy["quotaUpdatedAt"].as_f64(),
            stale: agy["stale"].as_bool().unwrap(),
        };
        let options = QuotaOptions {
            now: row["now"].as_f64().unwrap(),
            language: "en",
            clock: &clock,
            selection: row["selection"].as_str(),
            updated_at: None,
        };
        let actual = resolve_quota(
            &current,
            row.get("snapshot"),
            row.get("telemetry"),
            &options,
        );
        if let Some(error) = row["error"].as_str() {
            assert_eq!(error, "RangeError");
            assert!(matches!(actual, Err(QuotaError::InvalidTime(_))), "{row}");
        } else {
            assert_eq!(
                gc_core::json::to_js_string(&actual.unwrap()),
                gc_core::json::to_js_string(&row["result"]),
                "{row}"
            );
        }
    }
}
#[cfg(feature = "oracle")]
#[test]
fn quota_resolver_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-resolve-quota.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

//! Node differential vectors for engine source arbitration.
use gc_engine::engine::selection::{
    active_hook_work, active_telemetry_state, fallback_context, should_follow_task,
};
use serde_json::{Value, json};
#[test]
fn engine_selection_should_match_node_vectors() {
    let rows: Vec<Value> =
        serde_json::from_str(include_str!("vectors/engine-selection.json")).unwrap();
    for row in rows {
        let value = match row["kind"].as_str().unwrap() {
            "context" => {
                fallback_context(row.get("ctx"), row.get("selection")).unwrap_or(Value::Null)
            }
            "telemetry" => json!(active_telemetry_state(
                row.get("telemetry"),
                row["now"].as_f64().unwrap()
            )),
            "hook" => active_hook_work(
                row.get("work"),
                row.get("hook"),
                row.get("telemetry"),
                row.get("hint"),
                row["background"].as_bool().unwrap(),
            )
            .unwrap_or(Value::Null),
            "follow" => json!(should_follow_task(
                row["auto"].as_bool().unwrap(),
                row["pinned"].as_str(),
                row.get("work"),
                row["state"].as_str()
            )),
            other => panic!("unknown kind {other}"),
        };
        assert_eq!(
            gc_core::json::to_js_string(&value),
            gc_core::json::to_js_string(&row["result"]),
            "{row}"
        );
    }
}
#[cfg(feature = "oracle")]
#[test]
fn engine_selection_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-engine-selection.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

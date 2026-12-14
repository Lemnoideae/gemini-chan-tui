//! Differential token ledger tests.
use gc_engine::sources::context::ledger::summarize_ledger;
use serde_json::Value;
#[test]
fn ledger_should_match_node() {
    let rows: Value = serde_json::from_str(include_str!("vectors/context-ledger.json")).unwrap();
    for row in rows.as_array().unwrap() {
        let result = summarize_ledger(row["steps"].as_array().unwrap());
        assert_eq!(
            gc_core::json::to_js_string(&result),
            gc_core::json::to_js_string(&row["result"]),
            "steps: {}",
            row["steps"]
        );
    }
}
#[cfg(feature = "oracle")]
#[test]
fn ledger_vectors_should_match_node() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-context-ledger.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

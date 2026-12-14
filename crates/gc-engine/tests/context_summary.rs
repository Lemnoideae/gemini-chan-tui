//! Differential summary formatting tests.
use gc_engine::sources::context::summary::{SummaryOptions, summarize};
use serde_json::Value;
#[test]
fn context_summary_should_match_node() {
    let rows: Value = serde_json::from_str(include_str!("vectors/context-summary.json")).unwrap();
    for row in rows.as_array().unwrap() {
        let o = &row["options"];
        let opts = SummaryOptions {
            id: o["id"].as_str(),
            known: o["known"].as_bool().unwrap(),
            updated_at: o["updatedAt"].as_f64().unwrap(),
            model: o["model"].as_str().unwrap(),
            database_limit: o["limit"].as_u64(),
            skills_count: o["skills"].as_u64().unwrap(),
            mcp_count: o["mcp"].as_u64().unwrap(),
        };
        let actual = summarize(row["steps"].as_array().unwrap(), &opts);
        assert_eq!(
            gc_core::json::to_js_string(&actual),
            gc_core::json::to_js_string(&row["result"]),
            "options {o}, steps {}",
            row["steps"]
        );
    }
}
#[cfg(feature = "oracle")]
#[test]
fn context_summary_vectors_should_match_node() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-context-summary.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

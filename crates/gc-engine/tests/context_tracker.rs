//! Differential vectors for context compaction tracking.
use gc_engine::sources::context::CompactionTracker;
use serde_json::Value;
#[test]
fn compaction_tracker_matches_node_vectors() {
    let scripts: Value =
        serde_json::from_str(include_str!("vectors/context-tracker.json")).unwrap();
    for rows in scripts.as_array().unwrap() {
        let mut tracker = CompactionTracker::default();
        for row in rows.as_array().unwrap() {
            let input = row.get("input").filter(|value| !value.is_null());
            assert_eq!(
                tracker.observe(input).unwrap_or(Value::Null),
                row["output"],
                "input {input:?}"
            );
        }
    }
}
#[cfg(feature = "oracle")]
#[test]
fn compaction_tracker_vectors_match_node() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-context-tracker.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

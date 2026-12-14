//! Differential tests for context transcript parsing and merging.
use gc_engine::sources::context::transcript::{
    estimate_step, estimate_text, merge_steps, parse_steps,
};
use serde_json::{Value, json};
#[test]
fn transcript_helpers_match_node_vectors() {
    let data: Value =
        gc_core::json::parse_js_json(include_str!("vectors/context-transcript.json")).unwrap();
    for row in data["parses"].as_array().unwrap() {
        assert_eq!(
            json!(parse_steps(row["text"].as_str().unwrap())),
            row["steps"],
            "{row}"
        );
    }
    for row in data["estimates"].as_array().unwrap() {
        assert_eq!(json!(estimate_text(&row["value"])), row["result"], "{row}");
    }
    for row in data["stepEstimates"].as_array().unwrap() {
        assert_eq!(json!(estimate_step(&row["step"])), row["result"], "{row}");
    }
    for row in data["merges"].as_array().unwrap() {
        assert_eq!(
            json!(merge_steps(
                row["full"].as_array().unwrap(),
                row["compact"].as_array().unwrap(),
                row["older"].as_bool().unwrap()
            )),
            row["result"],
            "{row}"
        );
    }
}
#[cfg(feature = "oracle")]
#[test]
fn transcript_vectors_match_node() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-context-transcript.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

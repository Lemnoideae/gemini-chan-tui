//! Differential host model parsing tests.
use gc_engine::sources::context::model::{model_id, model_slug, selected_model};
use serde_json::Value;
#[test]
fn model_helpers_match_node() {
    let data: Value = serde_json::from_str(include_str!("vectors/context-model.json")).unwrap();
    for row in data["models"].as_array().unwrap() {
        assert_eq!(
            model_slug(row["input"].as_str().unwrap()),
            row["output"].as_str().unwrap(),
            "{row}"
        );
    }
    for row in data["selected"].as_array().unwrap() {
        assert_eq!(
            selected_model(row["input"].as_str().unwrap()),
            row["output"].as_str().unwrap(),
            "{row}"
        );
    }
    for row in data["ids"].as_array().unwrap() {
        assert_eq!(
            model_id(u32::try_from(row["id"].as_u64().unwrap()).unwrap()),
            row["output"].as_str(),
            "{row}"
        );
    }
    assert_eq!(model_id(1), None);
}
#[cfg(feature = "oracle")]
#[test]
fn model_vectors_match_node() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-context-model.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

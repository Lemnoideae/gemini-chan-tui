//! Differential protobuf metadata tests.
use gc_engine::sources::context::metadata::{executor_limit, metadata_model};
use serde_json::Value;
fn bytes(value: &Value) -> Option<Vec<u8>> {
    value
        .as_array()?
        .iter()
        .map(|v| u8::try_from(v.as_u64()?).ok())
        .collect()
}
#[test]
fn protobuf_metadata_matches_node() {
    let data: Value = serde_json::from_str(include_str!("vectors/context-metadata.json")).unwrap();
    for row in data["models"].as_array().unwrap() {
        assert_eq!(
            metadata_model(
                &bytes(&row["bytes"]).unwrap(),
                row["step"].as_bool().unwrap()
            )
            .as_deref(),
            row["result"].as_str(),
            "{row}"
        );
    }
    for row in data["limits"].as_array().unwrap() {
        assert_eq!(
            executor_limit(&bytes(&row["bytes"]).unwrap()),
            row["result"].as_u64(),
            "{row}"
        );
    }
}
#[cfg(feature = "oracle")]
#[test]
fn protobuf_vectors_match_node() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-context-metadata.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

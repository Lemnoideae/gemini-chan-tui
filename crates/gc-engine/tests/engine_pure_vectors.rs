//! Differential vectors for engine helper functions.
use gc_engine::engine::pure::{
    TokenReward, default_renderer, filter_idle_ambient_actions, is_telemetry_cancelling_hook_work,
    pose_layout,
};
use serde_json::Value;
#[test]
fn engine_pure_helpers_should_match_node_vectors() {
    let data: Value = serde_json::from_str(include_str!("vectors/engine-pure.json")).unwrap();
    for row in data["layout"].as_array().unwrap() {
        let meta = (!row["meta"].is_null()).then_some(&row["meta"]);
        assert_eq!(
            pose_layout(row["pose"].as_str().unwrap(), meta),
            row["result"],
            "{row}"
        );
    }
    for row in data["telemetry"].as_array().unwrap() {
        assert_eq!(
            is_telemetry_cancelling_hook_work(&row["hook"], &row["tel"]),
            row["result"].as_bool().unwrap(),
            "{row}"
        );
    }
    for row in data["environments"].as_array().unwrap() {
        assert_eq!(
            default_renderer(&row["env"]),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
    let mut reward = TokenReward::default();
    for row in data["rewards"].as_array().unwrap() {
        assert_eq!(
            reward.update(&row["input"]),
            row["result"].as_bool().unwrap(),
            "{row}"
        );
    }
    assert_eq!(
        Value::Array(filter_idle_ambient_actions(
            data["actions"].as_array().unwrap()
        )),
        data["filtered"]
    );
}
#[cfg(feature = "oracle")]
#[test]
fn engine_pure_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-engine-pure.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

//! Node vectors for Korean particles and sanitized-name dialogue.
use gc_engine::l10n::player_name::{
    format_sanitized_dialogue, has_batchim, normalize_name_input, resolve_korean_josa,
};
use serde_json::Value;

#[test]
fn sanitized_dialogue_should_match_node_for_nested_templates_and_josa() {
    let data: Value = serde_json::from_str(include_str!("vectors/player-name.json")).unwrap();
    for row in data["normalized"].as_array().unwrap() {
        assert_eq!(
            normalize_name_input(
                row["input"].as_str().unwrap(),
                row["trim"].as_bool().unwrap()
            ),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
    for row in data["batchim"].as_array().unwrap() {
        assert_eq!(
            has_batchim(row["name"].as_str().unwrap()),
            row["result"].as_bool().unwrap(),
            "{row}"
        );
    }
    for row in data["josa"].as_array().unwrap() {
        assert_eq!(
            resolve_korean_josa(row["name"].as_str().unwrap(), row["spec"].as_str().unwrap()),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
    for row in data["dialogue"].as_array().unwrap() {
        assert_eq!(
            format_sanitized_dialogue(
                row["template"].as_str().unwrap(),
                row["name"].as_str().unwrap()
            ),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
}
#[cfg(feature = "oracle")]
#[test]
fn player_name_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-player-name.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

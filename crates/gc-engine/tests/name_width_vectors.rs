//! Node vectors for code point and grapheme terminal widths.
use gc_engine::l10n::name_width::{char_width, grapheme_width};
use serde_json::Value;
#[test]
fn name_width_should_match_node_for_property_boundaries_and_clusters() {
    let data: Value =
        serde_json::from_str(include_str!("vectors/name-width-vectors.json")).unwrap();
    for row in data["widths"].as_array().unwrap() {
        assert_eq!(
            grapheme_width(row["input"].as_str().unwrap()),
            usize::try_from(row["result"].as_u64().unwrap()).unwrap(),
            "{row}"
        );
    }
    for row in data["chars"].as_array().unwrap() {
        let cp = u32::try_from(row["cp"].as_u64().unwrap()).unwrap();
        assert_eq!(
            char_width(char::from_u32(cp).unwrap()),
            usize::try_from(row["result"].as_u64().unwrap()).unwrap(),
            "{row}"
        );
    }
}
#[cfg(feature = "oracle")]
#[test]
fn name_width_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-name-width.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

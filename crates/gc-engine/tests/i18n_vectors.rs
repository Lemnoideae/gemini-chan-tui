//! Differential vectors for pinned upstream translations.
use gc_engine::upstream::i18n::{action_label, context_tooltip, normalize_language, quota_name, t};
use serde_json::Value;
#[test]
fn i18n_should_match_node_for_catalog_and_interpolation() {
    let data: Value = serde_json::from_str(include_str!("vectors/i18n.json")).unwrap();
    for (key, translations) in data["translations"].as_object().unwrap() {
        for (lang, expected) in translations.as_object().unwrap() {
            assert_eq!(
                t(lang, key, &Value::Null).unwrap(),
                expected.as_str().unwrap(),
                "{lang}: {key}"
            );
        }
    }
    for (id, translations) in data["actions"].as_object().unwrap() {
        for (lang, expected) in translations.as_object().unwrap() {
            assert_eq!(
                action_label(lang, id, Some("fallback")),
                expected.as_str().unwrap(),
                "{lang}: {id}"
            );
        }
    }
    for row in data["cases"].as_array().unwrap() {
        assert_eq!(
            t(
                row["lang"].as_str().unwrap(),
                row["key"].as_str().unwrap(),
                &row["values"]
            )
            .unwrap(),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
    for row in data["names"].as_array().unwrap() {
        assert_eq!(
            quota_name(row["lang"].as_str().unwrap(), row["name"].as_str().unwrap()).unwrap(),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
    for row in data["contexts"].as_array().unwrap() {
        assert_eq!(
            context_tooltip(row["lang"].as_str().unwrap(), &row["context"]).unwrap(),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
    assert_eq!(normalize_language("ko"), "en");
}
#[cfg(feature = "oracle")]
#[test]
fn i18n_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-i18n.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

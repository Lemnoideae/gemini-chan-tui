//! Node vectors for the local localization helpers.
use gc_engine::{clock::LocalClock, l10n};
use serde_json::Value;

#[test]
fn localization_helpers_should_match_node_for_language_time_and_countdown() {
    let data: Value = serde_json::from_str(include_str!("vectors/l10n.json")).unwrap();
    for row in data["languages"].as_array().unwrap() {
        assert_eq!(
            l10n::normalize_language(row["input"].as_str().unwrap()),
            row["output"].as_str().unwrap(),
            "{row}"
        );
    }
    for row in data["times"].as_array().unwrap() {
        let zone = jiff::tz::TimeZone::get(row["zone"].as_str().unwrap()).unwrap();
        let clock = LocalClock::new(zone);
        let now = row["now"].as_f64().unwrap();
        assert_eq!(
            l10n::sleep_variant(now, &clock),
            row["sleep"].as_str().unwrap(),
            "{row}"
        );
        assert_eq!(
            l10n::idle_time_slot(now, &clock),
            row["slot"].as_str().unwrap(),
            "{row}"
        );
    }
    let clock = LocalClock::new(jiff::tz::TimeZone::UTC);
    for row in data["countdown"].as_array().unwrap() {
        let actual = l10n::format_countdown(
            row["input"].as_str().unwrap(),
            row["now"].as_f64().unwrap(),
            row["language"].as_str().unwrap(),
            &clock,
        )
        .unwrap();
        assert_eq!(actual.as_deref(), row["output"].as_str(), "{row}");
    }
}
#[test]
fn localization_catalog_should_match_node_for_translations_and_action_labels() {
    let data: Value =
        serde_json::from_str(include_str!("vectors/l10n-catalog-tests.json")).unwrap();
    for row in data["tests"].as_array().unwrap() {
        assert_eq!(
            l10n::t(
                row["lang"].as_str().unwrap(),
                row["key"].as_str().unwrap(),
                &row["values"]
            )
            .unwrap(),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
    let clock = LocalClock::new(jiff::tz::TimeZone::UTC);
    for row in data["actionTests"].as_array().unwrap() {
        assert_eq!(
            l10n::action_label(
                row["lang"].as_str().unwrap(),
                row["id"].as_str().unwrap(),
                Some("fallback"),
                row["now"].as_f64().unwrap(),
                &clock
            ),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
    for row in data["quotaTests"].as_array().unwrap() {
        assert_eq!(
            l10n::quota_name(
                row["lang"].as_str().unwrap(),
                row["value"].as_str().unwrap()
            )
            .unwrap(),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
    for row in data["skinTests"].as_array().unwrap() {
        assert_eq!(
            l10n::skin_label(row["lang"].as_str().unwrap(), &row["skin"]).unwrap(),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
    for row in data["poolTests"].as_array().unwrap() {
        assert_eq!(
            l10n::quota_pool_label(
                row["lang"].as_str().unwrap(),
                row["value"].as_str().unwrap()
            ),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
}
#[test]
fn korean_quote_merges_should_match_node_with_custom_books() {
    let data: Value = serde_json::from_str(include_str!("vectors/l10n-quotes.json")).unwrap();
    assert_eq!(l10n::korean_quotes(), &data["ko"]);
    for row in data["rows"].as_array().unwrap() {
        let ids: Vec<String> = serde_json::from_value(row["ids"].clone()).unwrap();
        assert_eq!(
            l10n::merge_quotes_with_ko(&ids, &row["builtin"], &row["localized"], &row["custom"]),
            row["result"],
            "{row}"
        );
    }
}
#[cfg(feature = "oracle")]
#[test]
fn korean_quote_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-l10n-quotes.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
#[cfg(feature = "oracle")]
#[test]
fn localization_catalog_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-l10n-catalog.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
#[cfg(feature = "oracle")]
#[test]
fn localization_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-l10n.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

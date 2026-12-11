//! Node vectors for quota formatting.
use gc_engine::upstream::quota_format::{
    format_countdown_ms, format_countdown_with, format_percent, format_percent_value,
};
use serde_json::Value;
#[test]
fn quota_format_should_match_node_rounding_and_countdown_boundaries() {
    let data: Value = serde_json::from_str(include_str!("vectors/quota-format.json")).unwrap();
    for row in data["percentages"].as_array().unwrap() {
        assert_eq!(
            format_percent(row["value"].as_f64().unwrap()),
            row["result"].as_str().unwrap(),
            "{row}"
        );
    }
    for row in data["percentValues"].as_array().unwrap() {
        let actual = format_percent_value(&row["value"]);
        if row["error"].as_bool().unwrap() {
            assert!(actual.is_err(), "{row}");
        } else {
            assert_eq!(actual.unwrap(), row["result"].as_str().unwrap(), "{row}");
        }
    }
    for row in data["parsed"].as_array().unwrap() {
        let parser = |s: &str| data["conversions"].get(s).and_then(Value::as_f64);
        let actual = format_countdown_with(
            &row["input"],
            1_700_000_000_000.0,
            row["lang"].as_str().unwrap(),
            &parser,
        );
        if row["error"].as_bool().unwrap() {
            assert!(actual.is_err(), "{row}");
        } else {
            assert_eq!(actual.unwrap().as_deref(), row["result"].as_str(), "{row}");
        }
    }
    for row in data["endToEnd"].as_array().unwrap() {
        let parser =
            |s: &str| gc_engine::upstream::date_parse::parse_in_zone(s, &jiff::tz::TimeZone::UTC);
        let actual = format_countdown_with(
            &row["input"],
            1_700_000_000_000.0,
            row["lang"].as_str().unwrap(),
            &parser,
        );
        if row["error"].as_bool().unwrap() {
            assert!(actual.is_err(), "{row}");
        } else {
            assert_eq!(actual.unwrap().as_deref(), row["result"].as_str(), "{row}");
        }
    }
    for row in data["countdowns"].as_array().unwrap() {
        assert_eq!(
            format_countdown_ms(
                row["target"].as_f64().unwrap(),
                row["now"].as_f64().unwrap(),
                row["lang"].as_str().unwrap()
            )
            .unwrap()
            .as_deref(),
            row["result"].as_str(),
            "{row}"
        );
    }
}
#[cfg(feature = "oracle")]
#[test]
fn quota_format_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-quota-format.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

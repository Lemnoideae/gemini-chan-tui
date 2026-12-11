//! Differential vectors for explicit-offset ISO parsing.
use gc_engine::upstream::date_parse::{parse_in_zone, parse_iso_in_zone, parse_iso_offset};
use serde_json::Value;
#[test]
fn date_parser_should_match_node_for_explicit_offset_subset() {
    let data: Value = serde_json::from_str(include_str!("vectors/date-parse.json")).unwrap();
    for row in data["rows"].as_array().unwrap() {
        assert_eq!(
            parse_iso_offset(row["input"].as_str().unwrap()),
            row["output"].as_f64(),
            "{row}"
        );
    }
    for row in data["rows"].as_array().unwrap() {
        assert_eq!(
            parse_in_zone(row["input"].as_str().unwrap(), &jiff::tz::TimeZone::UTC),
            row["output"].as_f64(),
            "{row}"
        );
    }
    for section in ["slash", "local", "fuzz", "history", "boundary"] {
        for row in data[section].as_array().unwrap() {
            let zone = jiff::tz::TimeZone::get(row["zone"].as_str().unwrap()).unwrap();
            assert_eq!(
                parse_in_zone(row["input"].as_str().unwrap(), &zone),
                row["output"].as_f64(),
                "{row}"
            );
        }
    }
    for row in data["local"].as_array().unwrap() {
        let zone = jiff::tz::TimeZone::get(row["zone"].as_str().unwrap()).unwrap();
        assert_eq!(
            parse_iso_in_zone(row["input"].as_str().unwrap(), &zone),
            row["output"].as_f64(),
            "{row}"
        );
    }
}
#[cfg(feature = "oracle")]
#[test]
fn date_parse_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-date-parse.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

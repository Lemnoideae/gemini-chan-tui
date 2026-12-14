//! Node-generated vectors for supported ECMAScript date-time strings.
use gc_engine::{
    clock::LocalClock,
    upstream::date_parse::{parse_iso_date, parse_iso_date_with_clock},
};
use serde_json::Value;

#[test]
fn iso_dates_should_match_node_in_utc_and_new_york() {
    let data: Value = serde_json::from_str(include_str!("vectors/date-parse.json")).unwrap();
    for row in data["rows"].as_array().unwrap() {
        let zone = jiff::tz::TimeZone::get(row["zone"].as_str().unwrap()).unwrap();
        let actual =
            parse_iso_date_with_clock(row["input"].as_str().unwrap(), &LocalClock::new(zone));
        if let Some(expected) = row["output"].as_f64() {
            assert_eq!(actual, expected, "{row}");
        } else {
            assert!(actual.is_nan(), "{row}: {actual}");
        }
    }
    for input in data["unsupported"].as_array().unwrap() {
        assert!(
            parse_iso_date_with_clock(
                input.as_str().unwrap(),
                &LocalClock::new(jiff::tz::TimeZone::UTC)
            )
            .is_nan(),
            "{input}"
        );
    }
    assert!(parse_iso_date("not a date").is_nan());
}

#[cfg(feature = "oracle")]
#[test]
fn date_parse_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-date-parse.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

//! Node-generated quota function vectors.
use gc_engine::upstream::quota::{
    bound_quota_tier, fresh_quota, is_quota_selection, parse_quota_in_zone, parse_quota_with,
    quota_pool, quota_signals,
};
use serde_json::Value;
#[test]
fn quota_functions_should_match_node_pool_tiers_and_freshness() {
    let data: Value = serde_json::from_str(include_str!("vectors/quota.json")).unwrap();
    for row in data["rows"].as_array().unwrap() {
        let q = &row["quota"];
        let id = row["id"].as_str().unwrap();
        assert_eq!(is_quota_selection(id), row["selection"].as_bool().unwrap());
        assert_eq!(
            quota_pool(q, id).unwrap_or(Value::Null),
            row["pool"],
            "{row}"
        );
        assert_eq!(bound_quota_tier(q, id), row["tier"], "{row}");
    }
    for row in data["fresh"].as_array().unwrap() {
        assert_eq!(
            fresh_quota(
                &row["quota"],
                10_000_000.0 - row["age"].as_f64().unwrap(),
                10_000_000.0
            ),
            row["result"],
            "{row}"
        );
    }
    for row in data["parses"].as_array().unwrap() {
        let parser = |s: &str| data["parsedDates"].get(s).and_then(Value::as_f64);
        assert_eq!(
            parse_quota_with(&row["payload"], &parser).unwrap(),
            row["result"],
            "{row}"
        );
        let clock = gc_engine::clock::LocalClock::new(jiff::tz::TimeZone::UTC);
        let iso_parser = |s: &str| {
            let value = gc_engine::upstream::date_parse::parse_iso_date_with_clock(s, &clock);
            value.is_finite().then_some(value)
        };
        assert_eq!(
            parse_quota_with(&row["payload"], &iso_parser).unwrap(),
            row["result"],
            "{row}"
        );
    }
    for row in data["endToEnd"].as_array().unwrap() {
        assert_eq!(
            parse_quota_in_zone(&row["payload"], &jiff::tz::TimeZone::UTC).unwrap(),
            row["result"],
            "{row}"
        );
    }
    for row in data["zoned"].as_array().unwrap() {
        let zone = jiff::tz::TimeZone::get(row["zone"].as_str().unwrap()).unwrap();
        assert_eq!(
            parse_quota_in_zone(&row["payload"], &zone).unwrap(),
            row["result"],
            "{row}"
        );
    }
    for row in data["signals"].as_array().unwrap() {
        assert_eq!(
            quota_signals(&row["previous"], &row["current"]),
            row["result"],
            "{row}"
        );
    }
}
#[cfg(feature = "oracle")]
#[test]
fn quota_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-quota.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

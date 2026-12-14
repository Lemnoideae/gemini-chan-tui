//! Differential tests for JavaScript calendar semantics.
use gc_engine::clock::{LocalClock, to_iso_string};
use serde_json::Value;

#[test]
fn clock_should_match_node_boundaries_and_dst() {
    let data: Value = serde_json::from_str(include_str!("vectors/clock.json")).unwrap();
    for zone in ["UTC", "America/New_York"] {
        let clock = LocalClock::new(jiff::tz::TimeZone::get(zone).unwrap());
        for row in data[zone]["iso"].as_array().unwrap() {
            let input = row["input"].as_f64().unwrap_or(f64::NAN);
            assert_eq!(
                to_iso_string(input).ok().as_deref(),
                row["output"].as_str(),
                "{zone} {input}"
            );
        }
        for row in data[zone]["calendar"].as_array().unwrap() {
            let c = clock.at(row["ms"].as_f64().unwrap());
            for (name, val) in [
                ("year", i64::from(c.year)),
                ("month", i64::from(c.month)),
                ("day", i64::from(c.day)),
                ("hour", i64::from(c.hour)),
                ("minute", i64::from(c.minute)),
                ("second", i64::from(c.second)),
                ("millisecond", i64::from(c.millisecond)),
                ("weekday", i64::from(c.weekday)),
            ] {
                assert_eq!(Some(val), row[name].as_i64(), "{zone} {row} {name}");
            }
        }
    }
}

#[cfg(feature = "oracle")]
#[test]
fn clock_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let status = std::process::Command::new("node")
        .arg(root.join("tests/oracle/upstream/gen-clock.mjs"))
        .arg("--check")
        .status()
        .unwrap();
    assert!(status.success());
}

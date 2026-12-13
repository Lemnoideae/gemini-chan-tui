//! Differential vectors for engine quota presentation.
use gc_engine::{
    clock::LocalClock,
    engine::quota::{QuotaError, QuotaOptions, parse_plugin, parse_telemetry},
};
use serde_json::Value;
#[test]
fn engine_quota_should_match_node_vectors() {
    let rows: Vec<Value> = serde_json::from_str(include_str!("vectors/engine-quota.json")).unwrap();
    for row in rows {
        let zone = row["tz"].as_str().unwrap_or("UTC");
        let clock = LocalClock::new(jiff::tz::TimeZone::get(zone).unwrap());
        let options = QuotaOptions {
            now: row["now"].as_f64().unwrap(),
            language: row["language"].as_str().unwrap(),
            clock: &clock,
            selection: row["selection"].as_str(),
            updated_at: row["updatedAt"].as_f64(),
        };
        let actual = if row["kind"] == "plugin" {
            parse_plugin(
                &row["input"],
                row["source"].as_str().unwrap(),
                row["stale"].as_bool().unwrap(),
                &options,
            )
            .map(|v| v.unwrap_or(Value::Null))
        } else {
            parse_telemetry(Some(&row["input"]), &options)
        };
        if let Some(error) = row["error"].as_str() {
            assert_eq!(error, "RangeError");
            assert!(matches!(actual, Err(QuotaError::InvalidTime(_))), "{row}");
        } else {
            let value = actual.unwrap();
            assert_eq!(
                gc_core::json::to_js_string(&value),
                gc_core::json::to_js_string(&row["result"]),
                "{row}"
            );
        }
    }
}
#[cfg(feature = "oracle")]
#[test]
fn engine_quota_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-engine-quota.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

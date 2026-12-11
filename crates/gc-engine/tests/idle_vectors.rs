//! Node scripts for stateful upstream idle helpers.
use gc_engine::{
    clock::LocalClock,
    upstream::{idle::SleepEdges, routine},
};
use serde_json::Value;
#[test]
fn sleep_edges_should_match_node_across_eligibility_and_transitions() {
    let data: Value = serde_json::from_str(include_str!("vectors/idle.json")).unwrap();
    let clock = LocalClock::new(jiff::tz::TimeZone::UTC);
    let mut edges = SleepEdges::default();
    for row in data["rows"].as_array().unwrap() {
        let available: Vec<String> = serde_json::from_value(row["available"].clone()).unwrap();
        let routine = routine::evaluate(clock.at(row["now"].as_f64().unwrap()));
        let output = edges.resolve(
            row["state"].as_str().unwrap(),
            row["eligible"].as_bool().unwrap(),
            &routine,
            row["work"].as_bool().unwrap(),
            &available,
        );
        assert_eq!(output, row["output"].as_str(), "{row}");
    }
}
#[cfg(feature = "oracle")]
#[test]
fn idle_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-idle.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

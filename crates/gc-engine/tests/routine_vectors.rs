//! Differential vectors for routine behavior.
use gc_engine::{
    clock::LocalClock,
    random::Mulberry32,
    upstream::routine::{evaluate, pick_ambient, sleep_edge},
};
use serde_json::Value;

#[test]
fn routine_should_match_node_across_boundaries_and_random_draws() {
    let data: Value = serde_json::from_str(include_str!("vectors/routine.json")).unwrap();
    let clock = LocalClock::new(jiff::tz::TimeZone::UTC);
    for row in data["routines"].as_array().unwrap() {
        assert_eq!(
            serde_json::to_value(evaluate(clock.at(row["ms"].as_f64().unwrap()))).unwrap(),
            row["value"]
        );
    }
    let ids: Vec<String> = serde_json::from_value(data["ids"].clone()).unwrap();
    for row in data["picks"].as_array().unwrap() {
        let ms = 1_717_200_000_000.0 + row["hour"].as_f64().unwrap() * 3_600_000.0;
        let routine = evaluate(clock.at(ms));
        let mut rng = Mulberry32::new(u32::try_from(row["seed"].as_u64().unwrap()).unwrap());
        let got = pick_ambient(
            &ids,
            &routine,
            row["nearEdge"].as_bool().unwrap(),
            row["quotaTier"].as_str().unwrap(),
            row["lastActionId"].as_str(),
            &mut rng,
        );
        assert_eq!(got, row["result"].as_str(), "{row}");
        assert_eq!(rng.calls(), row["calls"].as_u64().unwrap(), "{row}");
    }
    for row in data["edges"].as_array().unwrap() {
        let ms = 1_717_200_000_000.0 + row["hour"].as_f64().unwrap() * 3_600_000.0;
        let routine = evaluate(clock.at(ms));
        let ids: Vec<String> = serde_json::from_value(row["ids"].clone()).unwrap();
        assert_eq!(
            sleep_edge(
                row["prev"].as_str().unwrap(),
                row["next"].as_str().unwrap(),
                &routine,
                row["work"].as_bool().unwrap(),
                &ids
            ),
            row["result"].as_str(),
            "{row}"
        );
    }
}
#[cfg(feature = "oracle")]
#[test]
fn routine_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-routine.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

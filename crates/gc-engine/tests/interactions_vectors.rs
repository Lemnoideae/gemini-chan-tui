//! Node differential vectors for the interaction controllers.
use gc_engine::{
    Rng,
    upstream::interactions::{SleepTaps, ToyPlay},
};
use serde_json::{Value, json};
#[derive(Default)]
struct ScriptedRng {
    calls: u64,
}
impl Rng for ScriptedRng {
    fn next_f64(&mut self) -> f64 {
        let draws = [0.0, 0.99, 0.4, 0.7];
        let index = usize::try_from(self.calls % 4).unwrap_or_default();
        self.calls += 1;
        draws[index]
    }
}
#[test]
fn interactions_should_match_node_results_and_rng_consumption() {
    let data: Value = serde_json::from_str(include_str!("vectors/interactions.json")).unwrap();
    let mut sleep = SleepTaps::default();
    for row in data["taps"].as_array().unwrap() {
        let output = if row["reset"].as_bool() == Some(true) {
            sleep.reset();
            Value::Null
        } else {
            Value::Bool(sleep.tap(row["now"].as_f64().unwrap()))
        };
        assert_eq!(output, row["output"], "{row}");
    }
    let mut toy = ToyPlay::default();
    let mut rng = ScriptedRng::default();
    for row in data["toys"].as_array().unwrap() {
        let output = match row["op"].as_str().unwrap() {
            "select" => {
                toy.select(row["kind"].as_str());
                Value::Null
            }
            "approach" => toy
                .approach(
                    row["state"].as_str().unwrap(),
                    row["now"].as_f64().unwrap(),
                    row["manual"].as_bool().unwrap_or(false),
                    row["language"].as_str().unwrap_or("en"),
                    &mut rng,
                )
                .map_or(
                    Value::Null,
                    |reply| json!({"action":reply.action,"text":reply.text}),
                ),
            "finish" => {
                Value::Bool(toy.finish(row["token"].as_str(), row["now"].as_f64().unwrap()))
            }
            "resolve" => toy
                .resolve(row["state"].as_str().unwrap(), row["now"].as_f64().unwrap())
                .map_or(Value::Null, |action| json!(action)),
            op => panic!("unknown operation {op}"),
        };
        assert_eq!(output, row["output"], "{row}");
        assert_eq!(toy.kind(), row["selectedKind"].as_str(), "{row}");
        assert_eq!(toy.burst(), row["burst"].as_u64().unwrap(), "{row}");
        assert_eq!(
            toy.playback_token().as_deref(),
            row["activeToken"].as_str(),
            "{row}"
        );
        assert_eq!(rng.calls, row["calls"].as_u64().unwrap(), "{row}");
    }
}
#[cfg(feature = "oracle")]
#[test]
fn interaction_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-interactions.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

//! Node scripts for stateful upstream idle helpers.
use gc_engine::{
    clock::LocalClock,
    upstream::{
        idle::{ActiveClip, ClipCandidate, ClipPlayback, SleepEdges},
        routine,
    },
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
fn clip_json(active: Option<&ActiveClip<String>>) -> Value {
    active.map_or(Value::Null, |clip| serde_json::json!({"key":clip.candidate.key,"label":clip.candidate.payload,"token":clip.token,"deadline":clip.deadline}))
}
#[test]
fn clip_playback_should_match_node_for_receipts_and_interruptions() {
    let data: Value = serde_json::from_str(include_str!("vectors/idle.json")).unwrap();
    let mut clip = ClipPlayback::<String>::default();
    for row in data["clips"].as_array().unwrap() {
        let mut completions = Vec::new();
        let mut complete = |candidate: ClipCandidate<String>, now: f64| {
            completions.push(serde_json::json!({"label":candidate.payload,"now":now}));
        };
        let now = row["now"].as_f64().unwrap();
        let output = match row["op"].as_str().unwrap() {
            "resolve" => {
                let candidate = ClipCandidate {
                    key: row["key"].as_str().unwrap().to_owned(),
                    payload: row["label"].as_str().unwrap().to_owned(),
                };
                clip_json(clip.resolve(
                    Some(candidate),
                    now,
                    row["interrupt"].as_bool().unwrap_or(false),
                    row["ready"].as_bool().unwrap_or(true),
                    &mut complete,
                ))
            }
            "finish" => {
                Value::Bool(clip.finish(row["token"].as_u64().unwrap(), now, &mut complete))
            }
            "cancel" => Value::Bool(clip.cancel(now, &mut complete)),
            "expire" => {
                clip.expire(now, &mut complete);
                Value::Null
            }
            other => panic!("unexpected operation {other}"),
        };
        let js = gc_core::json::to_js_string;
        assert_eq!(js(&output), js(&row["output"]), "{row}");
        assert_eq!(js(&clip_json(clip.active())), js(&row["active"]), "{row}");
        assert_eq!(
            js(&Value::Array(completions)),
            js(&row["completions"]),
            "{row}"
        );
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

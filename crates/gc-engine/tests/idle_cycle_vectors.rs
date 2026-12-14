//! Differential vectors for the ambient idle controller.
use gc_engine::{
    Rng,
    clock::LocalClock,
    upstream::{
        idle_cycle::{IdleAction, IdleContext, IdleCycle},
        routine,
    },
};
use serde_json::Value;

#[derive(Default)]
struct ScriptedRng {
    calls: usize,
}
impl Rng for ScriptedRng {
    fn next_f64(&mut self) -> f64 {
        let draws = [0.0, 0.99, 0.3, 0.7, 0.1, 0.5];
        let value = draws[self.calls % draws.len()];
        self.calls += 1;
        value
    }
}
fn actions(value: &Value) -> Vec<IdleAction> {
    let Some(values) = value.as_array() else {
        panic!("actions must be an array")
    };
    values
        .iter()
        .map(|v| IdleAction {
            id: v["id"]
                .as_str()
                .unwrap_or_else(|| panic!("action ID must be a string"))
                .to_owned(),
            idle_ambient: v["idleAmbient"].as_bool().unwrap_or(false),
            video: v["video"].as_str().is_some_and(|s| !s.is_empty()),
            one_shot: v["oneShot"].as_bool().unwrap_or(false),
        })
        .collect()
}
#[test]
fn idle_cycle_should_match_node_states_receipts_and_rng_counts() {
    let data: Value = serde_json::from_str(include_str!("vectors/idle-cycle.json")).unwrap();
    let mut cycle = IdleCycle::new(&actions(&data["actions"]));
    let mut rng = ScriptedRng::default();
    let routine =
        routine::evaluate(LocalClock::new(jiff::tz::TimeZone::UTC).at(1_704_096_000_000.0));
    for row in data["rows"].as_array().unwrap() {
        let result = match row["op"].as_str().unwrap() {
            "resolve" => Value::String(
                cycle
                    .resolve(
                        IdleContext {
                            now: row["now"].as_f64().unwrap(),
                            activity_at: row["activity"].as_f64().unwrap(),
                            ambient_chatter: row["chatter"].as_bool().unwrap_or(true),
                            low_quota: row["low"].as_bool().unwrap_or(false),
                            routine: &routine,
                            quota_tier: row["tier"].as_str().unwrap_or(""),
                        },
                        &mut rng,
                    )
                    .to_owned(),
            ),
            "set" => {
                cycle.set_actions(&actions(&row["actions"]));
                Value::Null
            }
            "finish-current" => {
                let id = row["id"].as_str().unwrap();
                let key = cycle.clip_key(id);
                cycle.finish(id, row["now"].as_f64().unwrap(), key, &mut rng);
                Value::Null
            }
            "finish" => {
                cycle.finish(
                    row["id"].as_str().unwrap(),
                    row["now"].as_f64().unwrap(),
                    row["key"].as_u64(),
                    &mut rng,
                );
                Value::Null
            }
            other => panic!("unexpected operation {other}"),
        };
        assert_eq!(result, row["output"], "{row}");
        assert_eq!(rng.calls as u64, row["calls"].as_u64().unwrap(), "{row}");
        for key in row["keys"].as_array().unwrap() {
            let id = key["id"].as_str().unwrap();
            assert_eq!(cycle.clip_key(id), key["key"].as_u64(), "{row}");
            assert_eq!(cycle.is_video(id), key["video"].as_bool().unwrap(), "{row}");
        }
    }
}
#[cfg(feature = "oracle")]
#[test]
fn idle_cycle_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-idle-cycle.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

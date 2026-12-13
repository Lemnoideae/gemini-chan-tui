//! Stateful Node differential vectors for docked ambient idling.
use gc_engine::{
    Rng,
    clock::LocalClock,
    engine::docked_idle::{DockedIdleConfig, DockedIdleCycle, FinishKey, quiet_period},
    upstream::{
        idle_cycle::{IdleAction, IdleContext},
        routine,
    },
};
use serde_json::{Value, json};
#[derive(Default)]
struct ScriptedRng {
    calls: usize,
}
impl Rng for ScriptedRng {
    fn next_f64(&mut self) -> f64 {
        let draws = [0.0, 0.99, 0.3, 0.7, 0.1, 0.5];
        let v = draws[self.calls % draws.len()];
        self.calls += 1;
        v
    }
}
#[test]
fn docked_idle_should_match_node_states_receipts_and_rng() {
    let scripts: Vec<Value> =
        serde_json::from_str(include_str!("vectors/docked-idle.json")).unwrap();
    let routine =
        routine::evaluate(LocalClock::new(jiff::tz::TimeZone::UTC).at(1_704_096_000_000.0));
    for script in scripts {
        let actions: Vec<IdleAction> = script["actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| IdleAction {
                id: v["id"].as_str().unwrap().to_owned(),
                idle_ambient: v["idleAmbient"].as_bool().unwrap_or(false),
                video: v["video"].as_str().is_some_and(|s| !s.is_empty()),
                one_shot: v["oneShot"].as_bool().unwrap_or(false),
            })
            .collect();
        let config = DockedIdleConfig {
            edge_peek_weight: script["edgeWeight"].as_f64().unwrap(),
            one_shot_ms: script["oneShotMs"].as_f64().unwrap_or(5500.0),
            clip_timeout_ms: script["clipTimeoutMs"].as_f64().unwrap_or(12000.0),
        };
        let fixed = script["quiet"].as_f64();
        let mut quiet = |rng: &mut ScriptedRng| fixed.unwrap_or_else(|| quiet_period(rng));
        let mut rng = ScriptedRng::default();
        let mut cycle = DockedIdleCycle::new(&actions, config);
        let mut docked = false;
        for row in script["rows"].as_array().unwrap() {
            if let Some(value) = row["docked"].as_bool() {
                docked = value;
            }
            let now = row["now"].as_f64().unwrap();
            let output = match row["op"].as_str().unwrap() {
                "resolve" => json!(cycle.resolve(
                    IdleContext {
                        now,
                        activity_at: row["activity"].as_f64().unwrap_or(0.0),
                        ambient_chatter: row["chatter"].as_bool().unwrap_or(true),
                        low_quota: row["low"].as_bool().unwrap_or(false),
                        routine: &routine,
                        quota_tier: row["tier"].as_str().unwrap_or("")
                    },
                    docked,
                    &mut rng,
                    &mut quiet
                )),
                "cancel" => json!(cycle.cancel_edge_peek(now, &mut rng, &mut quiet)),
                "finish" => {
                    let key = match row.get("key") {
                        None => FinishKey::Current,
                        Some(Value::Null) => FinishKey::None,
                        Some(value) => FinishKey::Receipt(value.as_u64().unwrap()),
                    };
                    cycle.finish(row["id"].as_str().unwrap(), now, key, &mut rng, &mut quiet);
                    Value::Null
                }
                other => panic!("unknown operation {other}"),
            };
            assert_eq!(output, row["output"], "{row}");
            assert_eq!(rng.calls as u64, row["calls"].as_u64().unwrap(), "{row}");
            for key in row["keys"].as_array().unwrap() {
                let id = key["id"].as_str().unwrap();
                assert_eq!(cycle.clip_key(id), key["key"].as_u64(), "{row}");
                assert_eq!(cycle.is_video(id), key["video"].as_bool().unwrap(), "{row}");
            }
        }
    }
}
#[cfg(feature = "oracle")]
#[test]
fn docked_idle_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-docked-idle.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

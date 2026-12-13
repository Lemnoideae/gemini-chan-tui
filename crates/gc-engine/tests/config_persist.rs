//! Differential tests for config debouncing and atomic writes.
use gc_engine::{
    engine::{config::InitialConfig, persist::ConfigPersistence},
    random::Mulberry32,
};
use serde_json::{Value, json};
#[test]
fn config_persistence_should_match_node_timers_writes_and_rng() {
    let dir = std::env::temp_dir().join(format!("gc-config-persist-rust-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("block"), "x").unwrap();
    std::fs::create_dir(dir.join("target-dir")).unwrap();
    let data: Value = serde_json::from_str(include_str!("vectors/config-persist.json")).unwrap();
    let saved = data["saved"].clone();
    let mut config = InitialConfig {
        config: data["initial"].clone(),
        persisted_scale: "2x".into(),
        persisted_skin: "old".into(),
        persist_initial: false,
    };
    let mut persistence = ConfigPersistence::new(dir.join("nested/config.json"), saved.clone());
    let mut rng = Mulberry32::new(1);
    let mut now = 0.0;
    for step in data["steps"].as_array().unwrap() {
        match step["op"].as_str().unwrap() {
            "schedule" => persistence.schedule(now),
            "persist" => {
                let _ = persistence.persist(&config, &mut rng);
            }
            "flush" => {
                let _ = persistence.flush(&config, &mut rng);
            }
            "set" => config.config[step["key"].as_str().unwrap()] = step["value"].clone(),
            "skin" => config.persisted_skin = step["value"].as_str().unwrap().into(),
            "scale" => config.persisted_scale = step["value"].as_str().unwrap().into(),
            "path" => {
                persistence = ConfigPersistence::new(
                    dir.join(step["value"].as_str().unwrap()),
                    saved.clone(),
                );
            }
            "advance" => {
                now = step["now"].as_f64().unwrap();
                let _ = persistence.run_due(now, &config, &mut rng);
            }
            _ => panic!("bad step {step}"),
        }
        let actual = json!({"contents":std::fs::read_to_string(dir.join("nested/config.json")).ok(),"pending":persistence.deadline().is_some(),"calls":rng.calls()});
        assert_eq!(actual, step["result"], "step {step}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
#[cfg(feature = "oracle")]
#[test]
fn config_persistence_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-config-persist.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

//! Differential tests for companion configuration control decisions.
use gc_engine::engine::{
    config::InitialConfig,
    controls::{self, ControlResult, Persist, ScaleAction},
};
use serde_json::{Value, json};
#[test]
fn config_controls_should_match_node_action_sequence() {
    let data: Value = serde_json::from_str(include_str!("vectors/config-controls.json")).unwrap();
    let packs = data["packs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let mut config = InitialConfig {
        config: data["initial"].clone(),
        persisted_scale: "2x".into(),
        persisted_skin: "auto".into(),
        persist_initial: false,
    };
    let mut available: Vec<String> = Vec::new();
    for step in data["steps"].as_array().unwrap() {
        let value = &step["value"];
        let outcome: Option<ControlResult> = match step["op"].as_str().unwrap() {
            "skin" => Some(controls::set_skin(
                &mut config,
                value.as_str().unwrap(),
                &packs,
            )),
            "language" => Some(controls::set_language(&mut config, value.as_str().unwrap())),
            "quota" => Some(controls::set_quota_selection(
                &mut config,
                value.as_str(),
                &available,
            )),
            "cycleQuota" => {
                let next =
                    controls::next_quota_selection(&config, &available, value.as_i64() == Some(-1));
                Some(controls::set_quota_selection(
                    &mut config,
                    next.as_deref(),
                    &available,
                ))
            }
            "available" => {
                available = value
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().to_owned())
                    .collect();
                None
            }
            "action" => Some(match value.as_str().unwrap() {
                "scale_up" => controls::scale(&mut config, ScaleAction::Up),
                "scale_down" => controls::scale(&mut config, ScaleAction::Down),
                "cycle_scale" => controls::scale(&mut config, ScaleAction::Cycle),
                "set_scale_auto" => controls::scale(&mut config, ScaleAction::Set("auto")),
                "set_scale_4x" => controls::scale(&mut config, ScaleAction::Set("4x")),
                "toggle_renderer" => controls::toggle_renderer(&mut config),
                "cycle_skin" => controls::cycle_skin(&mut config, &packs),
                "cycle_language" => controls::cycle_language(&mut config),
                "toggle_bubbles" => controls::toggle_bubbles(&mut config, false),
                other => panic!("unknown action {other}"),
            }),
            _ => panic!("unknown operation {step}"),
        };
        let mut effects = Vec::new();
        let result = outcome.map_or(Value::Null, |outcome| {
            if outcome.apply_skin {
                effects.push("skin");
            }
            match outcome.persist {
                Persist::None => {}
                Persist::Schedule => effects.push("schedule"),
                Persist::Immediate => effects.push("persist"),
            }
            outcome.value
        });
        let actual = json!({"result":result,"config":config.config,"persistedScale":config.persisted_scale,"persistedSkin":config.persisted_skin,"effects":effects});
        assert_eq!(actual, step["result"], "step {step}");
    }
}
#[test]
fn side_effects_should_distinguish_valid_language_and_held_bubble() {
    let mut config = InitialConfig {
        config: json!({"language":"en","showBubble":false}),
        persisted_scale: "auto".into(),
        persisted_skin: "auto".into(),
        persist_initial: false,
    };
    assert!(!controls::set_language(&mut config, "invalid").relocalize_bubbles);
    assert!(controls::set_language(&mut config, "ko").relocalize_bubbles);
    assert!(controls::toggle_bubbles(&mut config, true).refresh_grab_bubble);
    assert!(!controls::toggle_bubbles(&mut config, true).refresh_grab_bubble);
}
#[cfg(feature = "oracle")]
#[test]
fn config_control_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-config-controls.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

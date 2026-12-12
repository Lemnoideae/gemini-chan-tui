//! Pinned production-engine control and caller-driven timer comparisons.
use super::{
    Engine, EngineOptions, LocalClock, MetadataExt, Mulberry32, Path, Value, file_paths, json,
    make_cache, plugin_path,
};
#[path = "basic_control_cases.rs"]
mod cases;

fn view(engine: &Engine<Mulberry32>, tick: &gc_engine::engine::companion::Tick) -> Value {
    let p = engine.presentation();
    let bubble=tick.bubble.as_ref().map(|b|json!({"id":b["id"],"text":b["text"],"style":b["style"],"expiresAt":b.get("expiresAt")}));
    json!({"pose":tick.pose,"frameIndex":tick.frame_index,"showHelp":p.show_help,"antigravityRunning":p.antigravity_running,"visibilityOverride":p.visibility_override,"characterVisible":p.character_visible,"bubble":bubble})
}

fn compare_saved(actual: &Value, expected: &Value, label: &str) {
    assert_eq!(
        actual["petCount"].as_f64(),
        expected["petCount"].as_f64(),
        "{label} saved petCount"
    );
    let mut a = actual.clone();
    let mut b = expected.clone();
    if let Some(object) = a.as_object_mut() {
        object.remove("petCount");
    }
    if let Some(object) = b.as_object_mut() {
        object.remove("petCount");
    }
    assert_eq!(a, b, "{label} saved config");
}

fn run_row(
    engine: &mut Engine<Mulberry32>,
    row: &Value,
    path: &Path,
    base: f64,
    label: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let now = base + row["at"].as_f64().ok_or("missing time")?;
    let before = engine.rng.calls();
    let ino = std::fs::metadata(path)?.ino();
    let arg = &row["arg"];
    let (result, display) = match row["op"].as_str().ok_or("missing operation")? {
        "action" => (
            engine.handle_action(arg.as_str().ok_or("missing action")?, now),
            Value::Null,
        ),
        "select" => (engine.select_pose(arg.as_str(), false, now), Value::Null),
        "always" => (
            engine.set_always_show(arg.as_bool().ok_or("missing bool")?),
            Value::Null,
        ),
        "service" => {
            engine.service_persist(now);
            (Value::Null, Value::Null)
        }
        "flush" => {
            engine.flush_persist();
            (Value::Null, Value::Null)
        }
        "tick" => {
            let tick = engine.tick_with_presence(
                now,
                arg.as_bool().ok_or("missing presence")?,
                &mut |_, _| false,
            )?;
            (Value::Null, view(engine, &tick))
        }
        op => panic!("unknown operation {op}"),
    };
    assert_eq!(result, row["result"], "{label} return");
    let mut expected_view = row["view"].clone();
    let mut actual_view = display;
    assert_eq!(
        actual_view["bubble"]["expiresAt"].as_f64(),
        expected_view["bubble"]["expiresAt"].as_f64(),
        "{label} expiry"
    );
    for value in [&mut actual_view, &mut expected_view] {
        if let Some(bubble) = value.get_mut("bubble").and_then(Value::as_object_mut) {
            bubble.remove("expiresAt");
        }
    }
    assert_eq!(actual_view, expected_view, "{label} view");
    assert_eq!(
        engine.rng.calls() - before,
        row["draws"].as_u64().ok_or("missing draws")?,
        "{label} draws"
    );
    assert_eq!(
        engine.persist_deadline().map(|v| v - base),
        row["deadline"].as_f64(),
        "{label} deadline"
    );
    assert_eq!(
        ino != std::fs::metadata(path)?.ino(),
        row["wrote"].as_bool().ok_or("missing write flag")?,
        "{label} write"
    );
    for key in ["scale", "renderer", "showBubble"] {
        assert_eq!(
            engine.config.config[key], row["config"][key],
            "{label} config {key}"
        );
    }
    let saved: Value = serde_json::from_slice(&std::fs::read(path)?)?;
    compare_saved(&saved, &row["saved"], label);
    Ok(())
}

#[test]
fn presentation_and_persistence_match_pinned_js() {
    let data: Value = serde_json::from_str(cases::CASES).unwrap();
    let plugin = plugin_path().expect("set GEMINI_CHAN_PLUGIN_DIR to the plugin 1.2.0 directory");
    let actions = gc_engine::frames::actions::load_actions(&plugin).unwrap_or_else(|e| {
        panic!("{e}; set GEMINI_CHAN_PLUGIN_DIR to the plugin 1.2.0 directory")
    });
    let base = 1_780_315_200_000.0;
    for case in data.as_array().unwrap() {
        let mode = case["mode"].as_str().unwrap();
        let scenario = case["scenario"].as_str().unwrap();
        let seed = case["seed"].as_u64().unwrap();
        let label = format!("{mode}-{scenario}-{seed}");
        let root = std::env::temp_dir().join(format!("gc-basic-{label}-{}", std::process::id()));
        let cache = root.join("cache");
        make_cache(&cache, &actions).unwrap();
        let path = root.join("tui-config.json");
        let saved =
            json!({"configVersion":2,"scale":"2x","marker":{"unknown":"retained"},"language":"ko"});
        std::fs::write(&path, saved.to_string()).unwrap();
        let mut options = json!({"transitionMode":mode,"language":"ko","skin":"default","renderer":"halfblock","alwaysShow":scenario=="always"});
        if scenario == "temp" {
            options["scale"] = json!("4x");
        }
        let mut engine = Engine::new(
            EngineOptions {
                plugin: plugin.clone(),
                cache,
                files: file_paths(&root),
                custom_quotes: None,
                config_output: Some(path.clone()),
                saved,
                options,
                environment: json!({}),
                now: base,
                clock: LocalClock::new(jiff::tz::TimeZone::UTC),
            },
            Mulberry32::new(u32::try_from(seed).unwrap()),
        )
        .unwrap();
        assert_eq!(
            engine.rng.calls(),
            case["initDraws"].as_u64().unwrap(),
            "{label} init draws"
        );
        let initial = engine.presentation();
        assert!(!initial.antigravity_running && !initial.show_help);
        assert_eq!(initial.character_visible, scenario == "always");
        for (index, row) in case["rows"].as_array().unwrap().iter().enumerate() {
            run_row(
                &mut engine,
                row,
                &path,
                base,
                &format!("{label} row {index}"),
            )
            .unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn failed_write_is_suppressed_and_cancels_pending_timer() {
    let now = 1_780_315_200_000.0;
    let (root, paths, old_engine) =
        super::setup_mode("basic-write-error", now, false, "immediate").unwrap();
    drop(old_engine);
    let blocker = root.join("not-a-directory");
    std::fs::write(&blocker, "file").unwrap();
    let mut engine = Engine::new(EngineOptions {
        plugin: plugin_path().unwrap(), cache: root.join("cache"), files: paths, custom_quotes: None,
        config_output: Some(blocker.join("config.json")), saved: json!({}),
        options: json!({"transitionMode":"immediate","language":"ko","skin":"default","renderer":"halfblock"}),
        environment: json!({}), now, clock: LocalClock::new(jiff::tz::TimeZone::UTC),
    }, Mulberry32::new(1)).unwrap();
    let before = engine.rng.calls();
    assert_eq!(engine.handle_action("scale_up", now), json!({"scale":"1x"}));
    assert_eq!(engine.persist_deadline(), Some(now + 500.0));
    assert_eq!(
        engine.handle_action("toggle_renderer", now + 1.0),
        json!({"rendererChanged":true,"renderer":"kitty"})
    );
    assert_eq!(engine.persist_deadline(), None);
    engine.service_persist(now + 500.0);
    engine.flush_persist();
    assert_eq!(engine.rng.calls(), before);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn disabled_persistence_has_no_deadline_or_rng_draw() {
    let (root, _, mut engine) =
        super::setup_mode("basic-disabled", 1_780_315_200_000.0, false, "immediate").unwrap();
    let before = engine.rng.calls();
    engine.handle_action("scale_up", 1_780_315_200_010.0);
    assert_eq!(engine.persist_deadline(), None);
    engine.service_persist(1_780_315_201_000.0);
    engine.flush_persist();
    assert_eq!(engine.rng.calls(), before);
    std::fs::remove_dir_all(root).unwrap();
}

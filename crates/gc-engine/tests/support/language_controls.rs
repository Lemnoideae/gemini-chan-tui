//! Production engine versus isolated pinned JS language and notice traces.
use super::{
    Engine, EngineOptions, LocalClock, MetadataExt, Mulberry32, Path, Value, file_paths, json,
    make_cache, plugin_path,
};
#[path = "builtin_snapshot.rs"]
mod builtin_snapshot;
#[path = "language_cases.rs"]
mod cases;
fn check_saved(mut actual: Value, mut expected: Value, label: &str) {
    assert_eq!(
        actual["petCount"].as_f64(),
        expected["petCount"].as_f64(),
        "{label} pet count"
    );
    for v in [&mut actual, &mut expected] {
        if let Some(o) = v.as_object_mut() {
            o.remove("petCount");
        }
    }
    assert_eq!(actual, expected, "{label} saved");
}
fn row(
    engine: &mut Engine<Mulberry32>,
    v: &Value,
    root: &Path,
    base: f64,
    label: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let now = base + v["at"].as_f64().ok_or("time")?;
    let arg = &v["arg"];
    let path = root.join("tui-config.json");
    let custom = root.join("custom-quotes.json");
    let ino = std::fs::metadata(&path)?.ino();
    let before = engine.rng.calls();
    let (result, mut view) = match v["op"].as_str().ok_or("op")? {
        "action" => (
            engine.handle_action(arg.as_str().ok_or("action")?, now),
            Value::Null,
        ),
        "language" => (
            engine.set_language(arg.as_str().ok_or("language")?, now),
            Value::Null,
        ),
        "name" => (
            engine.set_player_name(arg.as_str().ok_or("name")?, now),
            Value::Null,
        ),
        "select" => (engine.select_pose(arg.as_str(), false, now), Value::Null),
        "notice" => {
            engine.show_notice(
                arg[0].as_str().ok_or("text")?,
                arg[1].as_str(),
                now,
                arg[2].as_f64(),
            );
            (Value::Null, Value::Null)
        }
        "service" => {
            engine.service_persist(now);
            (Value::Null, Value::Null)
        }
        "telemetry" => {
            std::fs::write(
                root.join("telemetry.json"),
                json!({"updatedAt":now,"agent_state":"working"}).to_string(),
            )?;
            (Value::Null, Value::Null)
        }
        "replace" => {
            let p = root.join("custom.new");
            std::fs::write(&p, arg.to_string())?;
            std::fs::rename(p, custom)?;
            (Value::Null, Value::Null)
        }
        "remove" => {
            std::fs::remove_file(custom)?;
            (Value::Null, Value::Null)
        }
        "tick" => {
            let s = engine.tick(now, &mut |_, _| false)?;
            let bubble=s.bubble.as_ref().map(|b|json!({"id":b["id"],"text":b["text"],"style":b["style"],"expiresAt":b.get("expiresAt")}));
            (
                Value::Null,
                json!({"pose":s.pose,"frameIndex":s.frame_index,"frameCount":s.frame_count,"pendingPose":s.pending_pose,"pendingCount":s.pending_frame_paths.len(),"bubble":bubble}),
            )
        }
        op => return Err(format!("bad op {op}").into()),
    };
    assert_eq!(result, v["result"], "{label} result");
    let mut expected = v["view"].clone();
    // Event expiry remains internal in this provisional engine; its lifetime is
    // tested with boundary ticks. Manual bubble expiry is projected explicitly.
    if !label.contains("-event-") {
        assert_eq!(
            view["bubble"]["expiresAt"].as_f64(),
            expected["bubble"]["expiresAt"].as_f64(),
            "{label} expiry"
        );
    }
    for item in [&mut view, &mut expected] {
        if let Some(b) = item.get_mut("bubble").and_then(Value::as_object_mut) {
            b.remove("expiresAt");
        }
    }
    assert_eq!(view, expected, "{label} view");
    assert_eq!(
        engine.rng.calls() - before,
        v["draws"].as_u64().ok_or("draws")?,
        "{label} draws"
    );
    assert_eq!(
        engine.persist_deadline().map(|deadline| deadline - base),
        v["deadline"].as_f64(),
        "{label} deadline"
    );
    for (k, field) in [
        ("language", "language"),
        ("name", "playerName"),
        ("showBubble", "showBubble"),
    ] {
        assert_eq!(engine.config.config[field], v[k], "{label} config {field}");
    }
    assert_eq!(
        ino != std::fs::metadata(&path)?.ino(),
        v["wrote"].as_bool().ok_or("wrote")?,
        "{label} wrote"
    );
    let actual: Value = serde_json::from_slice(&std::fs::read(path)?)?;
    check_saved(actual, v["saved"].clone(), label);
    Ok(())
}
#[test]
fn language_name_notices_and_quotes_match_js() {
    let data: Value = serde_json::from_str(cases::CASES).unwrap();
    let plugin = plugin_path().expect("set GEMINI_CHAN_PLUGIN_DIR to the plugin 1.2.0 directory");
    let actions = gc_engine::frames::actions::load_actions(&plugin).unwrap_or_else(|e| {
        panic!("{e}; set GEMINI_CHAN_PLUGIN_DIR to the plugin 1.2.0 directory")
    });
    let base = 1_704_110_400_000.0;
    for case in data.as_array().unwrap() {
        let mode = case["mode"].as_str().unwrap();
        let scenario = case["scenario"].as_str().unwrap();
        let seed = case["seed"].as_u64().unwrap();
        let label = format!("{mode}-{scenario}-{seed}");
        let root = std::env::temp_dir().join(format!("gc-lang-{label}-{}", std::process::id()));
        let cache = root.join("cache");
        make_cache(&cache, &actions).unwrap();
        let path = root.join("tui-config.json");
        let saved = json!({"configVersion":2,"scale":"2x","marker":"preserved","language":"ko"});
        std::fs::write(&path, saved.to_string()).unwrap();
        let language = match scenario {
            "startup" => "en",
            "regional" => "zh-Hant-HK",
            _ => "ko",
        };
        let mut engine=Engine::new(EngineOptions {plugin:plugin.clone(),cache,files:file_paths(&root),custom_quotes:Some(root.join("custom-quotes.json")),config_output:Some(path),saved,options:json!({"transitionMode":mode,"language":language,"skin":"default","renderer":"halfblock"}),environment:json!({}),now:base,clock:LocalClock::new(jiff::tz::TimeZone::UTC)},Mulberry32::new(u32::try_from(seed).unwrap())).unwrap();
        assert_eq!(
            engine.rng.calls(),
            case["initDraws"].as_u64().unwrap(),
            "{label} init"
        );
        for (i, v) in case["rows"].as_array().unwrap().iter().enumerate() {
            row(&mut engine, v, &root, base, &format!("{label} row {i}")).unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

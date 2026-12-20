//! Full snapshot comparisons and source-boundary regressions.
use super::{
    EngineOptions, LocalClock, Mulberry32, ProductionEngine, Value, file_paths, json, make_cache,
    plugin_path, put_hook, setup_mode,
};
use std::{cell::RefCell, path::Path, rc::Rc};
type Error = Box<dyn std::error::Error>;
#[path = "clip_snapshot_case.rs"]
mod clip_snapshot_case;
#[path = "fields_snapshot_case.rs"]
mod fields_snapshot_case;
#[path = "getters_case.rs"]
mod getters_case;

#[test]
fn getters_match_fresh_js_with_runtime_override() -> Result<(), Error> {
    use gc_engine::engine::paths::CompanionPaths;
    let plugin = plugin_path().ok_or("plugin")?;
    let root = std::env::temp_dir().join(format!("gc-getters-rust-{}", std::process::id()));
    let default = root.join("default");
    let cache = root.join("cache");
    std::fs::create_dir_all(&default)?;
    let cases: Value = serde_json::from_str(getters_case::CASES)?;
    for case in cases.as_array().ok_or("cases")? {
        let mut paths = CompanionPaths::new(plugin.clone(), default.clone(), cache.clone());
        if case["override"] == true {
            paths.override_runtime_dir(&root.join("alternate"));
        }
        let engine = ProductionEngine::new_with_companion_paths(
            EngineOptions {
                plugin: plugin.clone(),
                cache: cache.clone(),
                files: file_paths(&default),
                custom_quotes: None,
                config_output: None,
                saved: json!({}),
                options: json!({"transitionMode":"immediate","language":"en","skin":"default","renderer":"halfblock"}),
                environment: json!({}),
                now: 1_780_315_200_000.0,
                clock: LocalClock::new(jiff::tz::TimeZone::UTC),
            },
            Mulberry32::new(1),
            paths,
        )?;
        let actual =
            json!({"paths":engine.paths(), "actions":engine.actions(), "config":engine.config()});
        let normalized = serde_json::to_string(&actual)?
            .replace(&plugin.to_string_lossy().to_string(), "$PLUGIN")
            .replace(&root.to_string_lossy().to_string(), "$ROOT");
        let mut actual: Value = serde_json::from_str(&normalized)?;
        let mut expected = case.clone();
        norm_number(&mut actual);
        norm_number(&mut expected);
        for key in ["paths", "actions", "config"] {
            assert_eq!(
                actual[key], expected[key],
                "override={} field={key}",
                case["override"]
            );
        }
    }
    std::fs::remove_dir_all(root)?;
    Ok(())
}
fn norm_number(value: &mut Value) {
    match value {
        Value::Number(n) => {
            if let Some(v) = n.as_f64() {
                *value = json!(v);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(norm_number),
        Value::Object(m) => m.values_mut().for_each(norm_number),
        _ => {}
    }
}
fn normalize_paths(value: &mut Value, cache: &Path, plugin: &Path) -> Result<(), Error> {
    let normalize = |v: &mut Value| -> Result<(), Error> {
        if let Some(path) = v.as_str() {
            let p = Path::new(path);
            let normalized = p
                .strip_prefix(cache)
                .map(|p| format!("cache/{}", p.display()))
                .or_else(|_| {
                    p.strip_prefix(plugin)
                        .map(|p| format!("plugin/{}", p.display()))
                })?;
            *v = json!(normalized);
        }
        Ok(())
    };
    normalize(&mut value["framePath"])?;
    for key in ["framePaths", "pendingFramePaths"] {
        if let Some(paths) = value[key].as_array_mut() {
            for path in paths {
                normalize(path)?;
            }
        }
    }
    Ok(())
}
fn dispatch(
    engine: &mut ProductionEngine<Mulberry32>,
    event: &Value,
    now: f64,
    cache: &Path,
    plugin: &Path,
) -> Result<Value, Error> {
    let args = &event["args"];
    let first = args[0].as_str();
    Ok(match event["method"].as_str().ok_or("method")? {
        "setPlayerName" => engine.set_player_name(first.unwrap_or(""), now),
        "setLanguage" => engine.set_language(first.unwrap_or(""), now),
        "setSkin" => engine.set_skin(first.unwrap_or(""), now),
        "selectPose" => engine.select_pose(first, args[1]["mode"] == "once", now),
        "beginGrab" => engine.begin_grab(now)?,
        "endGrab" => engine.end_grab(now),
        "refreshGrabBubble" => json!(engine.refresh_grab_bubble(now)),
        "setToy" => engine.set_toy(first, now),
        "setEdgeDocked" => engine.set_edge_docked(args[0] == true, now),
        "setAlwaysShow" => engine.set_always_show(args[0] == true),
        "showNotice" => {
            engine.show_notice(first.unwrap_or(""), args[1].as_str(), now, args[2].as_f64());
            Value::Null
        }
        "popBubble" => engine.pop_bubble(now),
        "getFirstFramePaths" => {
            let mut v = json!({"framePaths":engine.get_first_frame_paths()});
            normalize_paths(&mut v, cache, plugin)?;
            v["framePaths"].clone()
        }
        "flushPersist" => {
            engine.flush_persist();
            Value::Null
        }
        other => return Err(format!("unknown method {other}").into()),
    })
}
fn run_full(
    scenario: &str,
    scenario_data: &str,
    trace: &Value,
    plugin: &Path,
) -> Result<(), Error> {
    let fixture: Value = serde_json::from_str(scenario_data)?;
    let seed = trace["seed"].as_u64().ok_or("seed")?;
    let root =
        std::env::temp_dir().join(format!("gc-full-{}-{scenario}-{seed}", std::process::id()));
    let cache = root.join("cache");
    make_cache(&cache, &gc_engine::frames::actions::load_actions(plugin)?)?;
    for id in ["idle", "sleeping"] {
        let dst = cache.join("_skins/pajamas").join(id);
        std::fs::create_dir_all(&dst)?;
        std::fs::copy(
            cache.join(id).join(".manifest.json"),
            dst.join(".manifest.json"),
        )?;
        for i in 0..50 {
            std::fs::write(dst.join(format!("{i}.png")), [])?;
        }
    }
    let paths = file_paths(&root);
    let start = fixture["events"][0]["at"].as_f64().ok_or("time")?;
    let mut engine = ProductionEngine::new(
        EngineOptions {
            plugin: plugin.to_owned(),
            cache: cache.clone(),
            files: paths.clone(),
            custom_quotes: None,
            config_output: Some(root.join("config.json")),
            saved: json!({}),
            options: json!({"transitionMode":fixture.get("transitionMode").unwrap_or(&json!("loop-end")),"language":"ko","skin":"default","renderer":"halfblock"}),
            environment: json!({}),
            now: start,
            clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        },
        Mulberry32::new(u32::try_from(seed)?),
    )?;
    let rows: Vec<Value> = trace["ndjson"]
        .as_str()
        .ok_or("ndjson")?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    assert_eq!(
        engine.rng.calls(),
        rows[0]["randomCalls"].as_u64().ok_or("init draws")?,
        "{scenario} {seed} init draws"
    );
    let mut row = 1;
    for event in fixture["events"].as_array().ok_or("events")? {
        let now = event["at"].as_f64().ok_or("time")?;
        let before = engine.rng.calls();
        match event["type"].as_str().ok_or("event")? {
            "hook" => {
                put_hook(&root, &paths.hook, event, now)?;
                continue;
            }
            "action" => {
                let result = engine.handle_action(event["value"].as_str().ok_or("action")?, now);
                assert_eq!(
                    result, rows[row]["result"],
                    "{scenario} {seed} row {row} result"
                );
            }
            "call" => {
                let result = dispatch(&mut engine, event, now, &cache, plugin)?;
                assert_eq!(
                    result, rows[row]["result"],
                    "{scenario} {seed} row {row} result"
                );
            }
            "tick" => {
                let tick = engine.tick_with_presence(now, true, &mut |_, _| false)?;
                let mut actual = serde_json::to_value(&tick.snapshot)?;
                normalize_paths(&mut actual, &cache, plugin)?;
                norm_number(&mut actual);
                // Upstream 1.2.0 traces predate the API estimate; without transcripts or
                // quota pools it holds only the defaults.
                assert_eq!(
                    actual
                        .as_object_mut()
                        .and_then(|a| a.shift_remove("apiValue")),
                    Some(json!({"provider":"auto","period":"weekly",
                        "conversation":null,"cycle":null})),
                    "{scenario} seed {seed} row {row} apiValue"
                );
                assert_eq!(
                    actual
                        .as_object_mut()
                        .and_then(|a| a.shift_remove("character")),
                    Some(json!({"id":"gemini","mode":"auto","name":"Gemini-chan","duet":null})),
                    "{scenario} seed {seed} row {row} character"
                );
                for (key, value) in actual.as_object().ok_or("object")? {
                    let expected_key = match key.as_str() {
                        "bubble" => "bubbleFull",
                        "context" => "contextFull",
                        "quota" => "quotaFull",
                        _ => key,
                    };
                    let mut expected = rows[row][expected_key].clone();
                    norm_number(&mut expected);
                    assert_eq!(
                        *value, expected,
                        "{scenario} seed {seed} row {row} field {key}"
                    );
                }
            }
            other => return Err(format!("unknown event {other}").into()),
        }
        assert_eq!(
            engine.rng.calls() - before,
            rows[row]["randomCalls"].as_u64().ok_or("draws")?,
            "{scenario} seed {seed} row {row} randomCalls"
        );
        row += 1;
    }
    assert_eq!(row, rows.len());
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn four_full_scenarios_match_committed_js() -> Result<(), Error> {
    let vectors: Value = serde_json::from_str(include_str!("../vectors/trace.json"))?;
    let plugin = plugin_path().ok_or("plugin")?;
    for (name, data) in [
        (
            "interactions.json",
            include_str!("../scenarios/interactions.json"),
        ),
        (
            "p3-controls.json",
            include_str!("../scenarios/p3-controls.json"),
        ),
        (
            "transition-immediate.json",
            include_str!("../scenarios/transition-immediate.json"),
        ),
        (
            "transition-loop.json",
            include_str!("../scenarios/transition-loop.json"),
        ),
    ] {
        let traces: Vec<_> = vectors["traces"]
            .as_array()
            .ok_or("traces")?
            .iter()
            .filter(|t| t["scenario"] == name)
            .collect();
        assert_eq!(traces.len(), 3);
        for trace in traces {
            run_full(name, data, trace, &plugin)?;
        }
    }
    Ok(())
}

type PresenceCalls = Rc<RefCell<Vec<(Option<Value>, Option<Value>)>>>;
struct RecordingPresence(PresenceCalls);
impl gc_engine::sources::PresenceSource for RecordingPresence {
    fn is_present(&mut self, _: f64, hook: Option<&Value>, telemetry: Option<&Value>) -> bool {
        self.0
            .borrow_mut()
            .push((hook.cloned(), telemetry.cloned()));
        false
    }
}
#[test]
fn owned_presence_receives_fresh_hook_and_telemetry() -> Result<(), Error> {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_mode("presence-recording", now, false, "immediate")?;
    let calls = Rc::new(RefCell::new(Vec::new()));
    engine.set_presence_source(RecordingPresence(Rc::clone(&calls)));
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"fresh"}}),
        now,
    )?;
    std::fs::write(
        &paths.telemetry,
        json!({"updatedAt":now,"agent_state":"working"}).to_string(),
    )?;
    engine.tick_sources(now)?;
    let call = calls.borrow();
    assert_eq!(
        call[0].0.as_ref().and_then(|v| v["eventId"].as_str()),
        Some("fresh")
    );
    assert_eq!(
        call[0].1.as_ref().and_then(|v| v["agent_state"].as_str()),
        Some("working")
    );
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn extra_snapshot_fields_match_fresh_js() -> Result<(), Error> {
    let case: Value = serde_json::from_str(fields_snapshot_case::CASE)?;
    let now = case["base"].as_f64().ok_or("base")?;
    let (root, paths, mut engine) = setup_mode("snapshot-fields", now, false, "immediate")?;
    let present = Rc::new(RefCell::new(false));
    engine.set_presence_source(PresenceSwitch(Rc::clone(&present)));
    engine.set_background_source(HintBackground);
    for row in case["rows"].as_array().ok_or("rows")? {
        let at = now + row["at"].as_f64().ok_or("time")?;
        match row["op"].as_str().ok_or("op")? {
            "hook" => put_hook(&root, &paths.hook, &json!({"value":row["arg"]}), at)?,
            "presence" => *present.borrow_mut() = row["arg"] == true,
            "hint" => {
                if row["arg"] == "missing" {
                    std::fs::remove_file(&paths.hint)?;
                } else {
                    std::fs::write(&paths.hint,json!({"activeConversationId":"conv","conversations":{"conv":{"updatedAt":at,"backgroundTasksActive":true,"phase":"coding","category":"hint"}}}).to_string())?;
                }
            }
            "telemetry" => {
                let mut telemetry = row["arg"].clone();
                telemetry["updatedAt"] = json!(at);
                std::fs::write(&paths.telemetry, telemetry.to_string())?;
            }
            "tick" => {
                let snapshot = serde_json::to_value(engine.tick_sources(at)?.snapshot)?;
                for key in [
                    "activeWorkCategory",
                    "isAgentWorking",
                    "backgroundTasksActive",
                    "tool",
                    "characterVisible",
                ] {
                    assert_eq!(snapshot[key], row["view"][key], "at {at} {key}");
                }
            }
            other => return Err(format!("unexpected {other}").into()),
        }
    }
    std::fs::remove_dir_all(root)?;
    Ok(())
}

struct PresenceSwitch(Rc<RefCell<bool>>);
impl gc_engine::sources::PresenceSource for PresenceSwitch {
    fn is_present(&mut self, _: f64, _: Option<&Value>, _: Option<&Value>) -> bool {
        *self.0.borrow()
    }
}
struct HintBackground;
impl gc_engine::sources::BackgroundTaskSource for HintBackground {
    fn is_active(&mut self, hint: Option<&Value>, present: bool, _: f64) -> bool {
        present && hint.is_some_and(|h| h["backgroundTasksActive"] == true)
    }
}
#[test]
fn background_interrupts_live_immediate_clip_during_grab() -> Result<(), Error> {
    let case: Value = serde_json::from_str(clip_snapshot_case::CASE)?;
    let now = case["base"].as_f64().ok_or("base")?;
    let plugin = plugin_path().ok_or("plugin")?;
    let root = std::env::temp_dir().join(format!("gc-clip-case-{}", std::process::id()));
    let cache = root.join("cache");
    make_cache(&cache, &gc_engine::frames::actions::load_actions(&plugin)?)?;
    let paths = file_paths(&root);
    let saved = json!({"configVersion":2,"skin":"default","language":"en","showBubble":true,"quietBubbles":false});
    let mut engine = ProductionEngine::new(
        EngineOptions {
            plugin,
            cache,
            files: paths.clone(),
            custom_quotes: None,
            config_output: Some(root.join("config.json")),
            saved,
            options: json!({"transitionMode":"immediate","language":"en","skin":"default","renderer":"halfblock"}),
            environment: json!({}),
            now,
            clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        },
        Mulberry32::new(1),
    )?;
    engine.set_greeting_claim(super::RefuseGreeting);
    let present = Rc::new(RefCell::new(false));
    engine.set_presence_source(PresenceSwitch(Rc::clone(&present)));
    engine.set_background_source(HintBackground);
    for row in case["rows"].as_array().ok_or("rows")? {
        let at = now + row["at"].as_f64().ok_or("time")?;
        match row["op"].as_str().ok_or("op")? {
            "hook" => put_hook(&root,&paths.hook,&json!({"value":row["arg"]}),at)?,
            "grab" => {engine.begin_grab(at)?;}, "drop" => {engine.end_grab(at);},
            "presence" => *present.borrow_mut()=row["arg"]==true,
            "hint" => std::fs::write(&paths.hint,json!({"activeConversationId":"conv","conversations":{"conv":{"updatedAt":at,"backgroundTasksActive":true,"phase":"coding","category":"hint"}}}).to_string())?,
            "tick" => { let tick=engine.tick_sources(at)?; assert_eq!(tick.pose,row["view"]["pose"].as_str().ok_or("pose")?,"at {at}"); assert_eq!(tick.frame_index,usize::try_from(row["view"]["frameIndex"].as_u64().ok_or("index")?)?,"at {at}"); },
            other => return Err(format!("unexpected {other}").into()),
        }
    }
    std::fs::remove_dir_all(root)?;
    Ok(())
}

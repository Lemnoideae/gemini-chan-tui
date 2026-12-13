//! Engine-owned source integration tests.
use super::{
    EngineOptions, LocalClock, Mulberry32, ProductionEngine, RefuseGreeting, Value, file_paths,
    json, make_cache, plugin_path, put_hook, setup_mode,
};
use gc_engine::sources::{BackgroundTaskSource, PresenceSource};
use std::{cell::RefCell, rc::Rc};

#[path = "live_cases.rs"]
mod live_cases;
type Error = Box<dyn std::error::Error>;
fn normalize_numbers(v: &mut Value) {
    match v {
        Value::Number(n) => {
            if let Some(x) = n.as_f64() {
                *v = json!(x);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(normalize_numbers),
        Value::Object(o) => o.values_mut().for_each(normalize_numbers),
        _ => {}
    }
}
struct Presence(Rc<RefCell<bool>>);
impl PresenceSource for Presence {
    fn is_present(&mut self, _: f64, _: Option<&Value>, _: Option<&Value>) -> bool {
        *self.0.borrow()
    }
}
type BackgroundCalls = Rc<RefCell<Vec<(Option<Value>, bool)>>>;
struct Background(BackgroundCalls);
impl BackgroundTaskSource for Background {
    fn is_active(&mut self, hint: Option<&Value>, present: bool, _: f64) -> bool {
        self.0.borrow_mut().push((hint.cloned(), present));
        present && hint.is_some_and(|v| v["backgroundTasksActive"] == true)
    }
}
#[test]
fn owned_sources_match_pinned_js() -> Result<(), Error> {
    let plugin = plugin_path().ok_or("plugin required")?;
    let cases: Value = serde_json::from_str(live_cases::CASES)?;
    for case in cases.as_array().ok_or("cases")? {
        replay_case(case, &plugin)?;
    }
    Ok(())
}
fn assert_config(
    config: &std::path::Path,
    previous: &mut String,
    row: &Value,
    label: &str,
    i: usize,
) -> Result<(), Error> {
    let current = std::fs::read_to_string(config)?;
    assert_eq!(
        current != *previous,
        row["configChanged"].as_bool().ok_or("config")?,
        "{label} row {i} config"
    );
    *previous = current;
    Ok(())
}
fn replay_case(case: &Value, plugin: &std::path::Path) -> Result<(), Error> {
    let mode = case["mode"].as_str().ok_or("mode")?;
    let seed = case["seed"].as_u64().ok_or("seed")?;
    let base = case["base"].as_f64().ok_or("base")?;
    let label = format!("{mode}-{seed}");
    let root = std::env::temp_dir().join(format!("gc-live-{label}-{}", std::process::id()));
    let cache = root.join("cache");
    make_cache(&cache, &gc_engine::frames::actions::load_actions(plugin)?)?;
    let paths = file_paths(&root);
    let config = root.join("tui-config.json");
    let saved = json!({"configVersion":2,"skin":"default","language":"en","showBubble":true,"quietBubbles":false});
    std::fs::write(&config, saved.to_string())?;
    let mut engine = ProductionEngine::new(
        EngineOptions {
            plugin: plugin.to_owned(),
            cache: cache.clone(),
            files: paths.clone(),
            custom_quotes: None,
            config_output: Some(config.clone()),
            saved,
            options: json!({"transitionMode":mode,"language":"en","skin":"default","renderer":"halfblock"}),
            environment: json!({}),
            now: base,
            clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        },
        Mulberry32::new(u32::try_from(seed)?),
    )?;
    engine.set_greeting_claim(RefuseGreeting);
    let present = Rc::new(RefCell::new(false));
    let calls = Rc::new(RefCell::new(Vec::new()));
    engine.set_presence_source(Presence(Rc::clone(&present)));
    engine.set_background_source(Background(Rc::clone(&calls)));
    assert_eq!(
        engine.rng.calls(),
        case["initDraws"].as_u64().ok_or("draws")?
    );
    let mut previous = std::fs::read_to_string(&config)?;
    for (i, row) in case["rows"].as_array().ok_or("rows")?.iter().enumerate() {
        let now = base + row["at"].as_f64().ok_or("time")?;
        let arg = &row["arg"];
        let before = engine.rng.calls();
        let mut result = Value::Null;
        let mut view = Value::Null;
        match row["op"].as_str().ok_or("op")? {
            "presence" => *present.borrow_mut() = arg.as_bool().ok_or("presence")?,
            "hook" => put_hook(&root, &paths.hook, &json!({"value":arg}), now)?,
            "telemetry" => {
                let mut t = arg.clone();
                t["updatedAt"] = json!(now);
                std::fs::write(&paths.telemetry, t.to_string())?;
            }
            "hint" => {
                if arg == "missing" {
                    std::fs::remove_file(&paths.hint)?;
                } else {
                    std::fs::write(&paths.hint,json!({"activeConversationId":"conv","conversations":{"conv":{"updatedAt":now+if arg=="future" {3000.0} else {0.0},"backgroundTasksActive":true,"phase":"coding","category":"hint"}}}).to_string())?;
                }
            }
            "action" => result = engine.handle_action(arg.as_str().ok_or("action")?, now),
            "tick" => {
                let tick = engine.tick_sources(now)?;
                let p = engine.presentation();
                let norm = |path: Option<&std::path::Path>| {
                    path.map_or(Value::Null, |path| {
                        json!(
                            path.to_string_lossy()
                                .replace(&*cache.to_string_lossy(), "$CACHE")
                                .replace(&*plugin.to_string_lossy(), "$PLUGIN")
                                .replace(&*root.to_string_lossy(), "$RUNTIME")
                        )
                    })
                };
                let bubble=tick.bubble.as_ref().map(|b|json!({"id":b["id"],"text":b["text"],"style":b["style"],"expiresAt":b.get("expiresAt")}));
                let call = calls.borrow();
                let (hint, observed_presence) = call.last().ok_or("background call")?;
                view = json!({"pose":tick.pose,"frameIndex":tick.frame_index,"frameCount":tick.frame_count,"frame":norm(tick.frame.as_deref()),"pendingPose":tick.pending_pose,"pendingFirst":norm(tick.pending_frame_paths.first().map(std::path::PathBuf::as_path)),"bubble":bubble,"quota":tick.quota,"context":tick.context,"modelName":tick.model_name,"characterVisible":p.character_visible,"visibilityOverride":p.visibility_override,"backgroundTasksActive":tick.active_work_category==Some(json!("background-tasks")),"observed":{"hint":hint,"present":observed_presence}});
            }
            _ => return Err("unknown operation".into()),
        }
        let mut expected = row["view"].clone();
        normalize_numbers(&mut expected);
        normalize_numbers(&mut view);
        if view["bubble"]["expiresAt"].is_null() && !expected["bubble"]["expiresAt"].is_null() {
            expected["bubble"]["expiresAt"] = Value::Null;
        }
        assert_eq!(view, expected, "{label} row {i} view");
        assert_eq!(result, row["result"], "{label} row {i} result");
        assert_eq!(
            engine.rng.calls() - before,
            row["draws"].as_u64().ok_or("draws")?,
            "{label} row {i} draws"
        );
        assert_config(&config, &mut previous, row, &label, i)?;
    }
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn owned_sources_receive_fresh_hint_and_presence() -> Result<(), Error> {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_mode("owned-sources", now, false, "immediate")?;
    let present = Rc::new(RefCell::new(false));
    let calls = Rc::new(RefCell::new(Vec::new()));
    engine.set_presence_source(Presence(Rc::clone(&present)));
    engine.set_background_source(Background(Rc::clone(&calls)));
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"PreToolUse","state":"coding"}}),
        now,
    )?;
    std::fs::write(&paths.hint, json!({"activeConversationId":"conv","conversations":{"conv":{"updatedAt":now,"backgroundTasksActive":true}}}).to_string())?;
    engine.tick_sources(now)?;
    assert!(!engine.presentation().antigravity_running);
    engine.handle_action("toggle_visibility", now + 1.0);
    engine.handle_action("toggle_visibility", now + 1.0);
    assert_eq!(engine.presentation().visibility_override, "hidden");
    *present.borrow_mut() = true;
    let tick = engine.tick_sources(now + 2.0)?;
    assert_eq!(engine.presentation().visibility_override, "auto");
    assert_eq!(tick.active_work_category, Some(json!("background-tasks")));
    assert_eq!(
        calls
            .borrow()
            .last()
            .and_then(|(hint, _)| hint.as_ref())
            .map(|hint| &hint["backgroundTasksActive"]),
        Some(&json!(true))
    );
    assert!(calls.borrow().last().is_some_and(|(_, p)| *p));
    std::fs::remove_dir_all(root)?;
    Ok(())
}

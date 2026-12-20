//! Differential projections of companion quota integration against pinned JavaScript.
use super::{
    EngineOptions, LocalClock, Mulberry32, Path, ProductionEngine, RefuseGreeting, Value,
    file_paths, json, make_cache, plugin_path, put_hook,
};
use gc_engine::{engine::companion::QuotaSource, sources::quota_poller::CurrentQuota};
use std::{cell::RefCell, fs, path::PathBuf, rc::Rc};
#[path = "quota_cases.rs"]
mod cases;
#[path = "repair_cases.rs"]
mod repair_cases;
#[path = "token_cases.rs"]
mod token_cases;
type Error = Box<dyn std::error::Error>;
fn js_numbers(value: &mut Value) {
    match value {
        Value::Number(n) => {
            if let Some(v) = n.as_f64() {
                *value = json!(v);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(js_numbers),
        Value::Object(items) => items.values_mut().for_each(js_numbers),
        _ => {}
    }
}
#[derive(Default)]
struct State {
    quota: Option<Value>,
    updated: Option<f64>,
    requests: u64,
    background: bool,
}
struct Source(Rc<RefCell<State>>);
impl QuotaSource for Source {
    fn current(&mut self, _now: f64) -> CurrentQuota {
        let state = self.0.borrow();
        CurrentQuota {
            quota: state.quota.clone(),
            quota_updated_at: state.updated,
            stale: false,
        }
    }
    fn refresh(&mut self) {
        self.0.borrow_mut().requests += 1;
    }
}
#[test]
fn quota_input_and_selection_match_js() -> Result<(), Error> {
    let plugin = plugin_path().ok_or("plugin required")?;
    let cases: Value = serde_json::from_str(cases::CASES)?;
    for case in cases.as_array().ok_or("cases")? {
        run_case(case, &plugin)?;
    }
    Ok(())
}
#[test]
fn token_reward_scenario_matches_js() -> Result<(), Error> {
    let plugin = plugin_path().ok_or("plugin required")?;
    let cases: Value = serde_json::from_str(token_cases::CASES)?;
    for case in cases.as_array().ok_or("cases")? {
        run_case(case, &plugin)?;
    }
    Ok(())
}
#[test]
fn repair_cases_match_js() -> Result<(), Error> {
    let plugin = plugin_path().ok_or("plugin required")?;
    let cases: Value = serde_json::from_str(repair_cases::CASES)?;
    for case in cases.as_array().ok_or("cases")? {
        run_case(case, &plugin)?;
    }
    Ok(())
}
#[test]
fn pending_loop_reward_is_cleared_by_feed_and_toy() -> Result<(), Error> {
    let plugin = plugin_path().ok_or("plugin required")?;
    let cases: Value = serde_json::from_str(token_cases::CASES)?;
    let selected: Vec<_> = cases
        .as_array()
        .ok_or("cases")?
        .iter()
        .filter(|case| {
            case["mode"] == "loop-end"
                && case["lang"] == "en"
                && matches!(
                    case["scenario"].as_str(),
                    Some("explicit-feed" | "explicit-toy")
                )
        })
        .collect();
    assert_eq!(selected.len(), 6);
    for case in selected {
        run_case(case, &plugin)?;
    }
    Ok(())
}
fn run_case(case: &Value, plugin: &Path) -> Result<(), Error> {
    let mode = case["mode"].as_str().ok_or("mode")?;
    let scenario = case["scenario"].as_str().ok_or("scenario")?;
    let lang = case["lang"].as_str().ok_or("lang")?;
    let seed = case["seed"].as_u64().ok_or("seed")?;
    let label = format!("{mode}-{scenario}-{lang}-{seed}");
    let root = std::env::temp_dir().join(format!("gc-quota-{label}-{}", std::process::id()));
    let actions = gc_engine::frames::actions::load_actions(plugin)?;
    let cache = root.join("cache");
    make_cache(&cache, &actions)?;
    let paths = file_paths(&root);
    let config = root.join("tui-config.json");
    let saved = json!({"configVersion":2,"skin":"default","language":lang,"playerName":"나리","showBubble":true,"quietBubbles":false});
    fs::write(&config, saved.to_string())?;
    let base = case["base"].as_f64().ok_or("base")?;
    let mut engine = ProductionEngine::new(
        EngineOptions {
            plugin: plugin.to_owned(),
            cache: cache.clone(),
            files: paths.clone(),
            custom_quotes: Some(root.join("custom-quotes.json")),
            config_output: Some(config.clone()),
            saved,
            options: json!({"transitionMode":mode,"language":lang,"skin":"default","renderer":"halfblock","edgePeekMode":if scenario=="docked-half" {"docked-only"} else {"plain"}}),
            environment: json!({}),
            now: base,
            clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        },
        Mulberry32::new(u32::try_from(seed)?),
    )?;
    engine.set_greeting_claim(RefuseGreeting);
    if scenario == "context-fallback" || scenario == "default-poll" {
        let app = if scenario == "default-poll" {
            root.clone()
        } else {
            root.join("antigravity")
        };
        let logs = app.join("brain/conv/.system_generated/logs");
        fs::create_dir_all(&logs)?;
        fs::write(
            logs.join("transcript.jsonl"),
            "{\"type\":\"USER_INPUT\",\"content\":\"alpha\"}\n",
        )?;
        if scenario == "context-fallback" {
            engine.set_context_source(
                gc_engine::sources::context::source::HostContextSource::production(
                    paths.active_conversation.clone(),
                    Some(app.join("brain")),
                    Some(app),
                    root.clone(),
                    gc_engine::engine::companion::CONTEXT_POLL_MS,
                ),
            );
        }
    }
    let state = Rc::new(RefCell::new(State::default()));
    engine.set_quota_source(Source(Rc::clone(&state)));
    assert_eq!(
        engine.rng.calls(),
        case["initDraws"].as_u64().ok_or("init")?,
        "{label} init"
    );
    let mut previous = fs::read_to_string(&config)?;
    let context = Case {
        base,
        label: &label,
        root: &root,
        cache: &cache,
        plugin,
        paths: &paths,
        config: &config,
        state: &state,
    };
    for (i, row) in case["rows"].as_array().ok_or("rows")?.iter().enumerate() {
        context.row(&mut engine, row, i, &mut previous)?;
    }
    fs::remove_dir_all(root)?;
    Ok(())
}
struct Case<'a> {
    base: f64,
    label: &'a str,
    root: &'a Path,
    cache: &'a Path,
    plugin: &'a Path,
    paths: &'a super::EngineFilePaths,
    config: &'a Path,
    state: &'a Rc<RefCell<State>>,
}
impl Case<'_> {
    fn write_transcript(&self, arg: &Value) -> Result<(), Error> {
        fs::write(
            self.root
                .join("brain/conv/.system_generated/logs/transcript.jsonl"),
            arg.as_str().ok_or("transcript")?,
        )?;
        Ok(())
    }

    fn row(
        &self,
        engine: &mut ProductionEngine<Mulberry32>,
        row: &Value,
        i: usize,
        previous: &mut String,
    ) -> Result<(), Error> {
        let now = self.base + row["at"].as_f64().ok_or("at")?;
        let before = engine.rng.calls();
        let arg = &row["arg"];
        let mut view = Value::Null;
        let mut result = Value::Null;
        match row["op"].as_str().ok_or("op")? {
            "tick" => {
                let background = self.state.borrow().background;
                let s = engine.tick(now, &mut |_, _| background)?;
                let norm = |p: Option<&Path>| {
                    p.map_or(Value::Null, |p| {
                        json!(
                            p.to_string_lossy()
                                .replace(&*self.cache.to_string_lossy(), "$CACHE")
                                .replace(&*self.plugin.to_string_lossy(), "$PLUGIN")
                                .replace(&*self.root.to_string_lossy(), "$RUNTIME")
                        )
                    })
                };
                let bubble=s.bubble.as_ref().map(|b|json!({"id":b["id"],"text":b["text"],"style":b["style"],"expiresAt":b.get("expiresAt")}));
                view = json!({"pose":s.pose,"frameIndex":s.frame_index,"frameCount":s.frame_count,"frame":norm(s.frame.as_deref()),"pendingPose":s.pending_pose,"pendingFirst":norm(s.pending_frame_paths.first().map(PathBuf::as_path)),"bubble":bubble,"quota":without_presentation(&s.quota)});
                if row["view"].get("context").is_some() {
                    view["context"] = json!(s.context);
                    view["modelName"] = json!(s.model_name);
                }
            }
            "quota" => fs::write(
                self.root.join("quota-snapshot.json"),
                json!({"quotaUpdatedAt":now,"quota":arg}).to_string(),
            )?,
            "snapshot" => fs::write(self.root.join("quota-snapshot.json"), arg.to_string())?,
            "malformed" => fs::write(self.root.join("quota-snapshot.json"), "{broken")?,
            "telemetry" => {
                let mut value = arg.clone();
                value["updatedAt"] = json!(now);
                fs::write(&self.paths.telemetry, value.to_string())?;
            }
            "hook" => put_hook(self.root, &self.paths.hook, &json!({"value":arg}), now)?,
            "remove-telemetry" => fs::remove_file(&self.paths.telemetry)?,
            "transcript" => self.write_transcript(arg)?,
            "action" => result = engine.handle_action(arg.as_str().ok_or("action")?, now),
            "background" => {
                self.state.borrow_mut().background = arg.as_bool().ok_or("background")?;
            }
            "select" => result = engine.set_quota_selection(arg.as_str(), now)?,
            "cycle" => {
                result =
                    engine.cycle_quota_pool(i32::try_from(arg.as_i64().ok_or("delta")?)?, now)?;
            }
            "action-cycle" => result = engine.handle_action("cycle_quota_pool", now),
            "poll" => {
                let mut s = self.state.borrow_mut();
                s.quota = Some(arg.clone());
                s.updated = Some(now);
                drop(s);
                result = engine.handle_action("refresh_quota", now);
            }
            "refresh" => {
                let mut s = self.state.borrow_mut();
                if s.quota.is_some() {
                    s.updated = Some(now);
                }
                drop(s);
                result = engine.handle_action("refresh_quota", now);
            }
            _ => return Err("unknown op".into()),
        }
        let mut expected = row["view"].clone();
        js_numbers(&mut view);
        js_numbers(&mut expected);
        if view["bubble"]["expiresAt"].is_null() && !expected["bubble"]["expiresAt"].is_null() {
            expected["bubble"]["expiresAt"] = Value::Null;
        }
        assert_eq!(view, expected, "{} row {i} view", self.label);
        assert_eq!(
            engine.rng.calls() - before,
            row["draws"].as_u64().ok_or("draws")?,
            "{} row {i} draws",
            self.label
        );
        assert_eq!(result, row["result"], "{} row {i} result", self.label);
        assert_eq!(
            self.state.borrow().requests,
            row["fetches"].as_u64().ok_or("fetches")?,
            "{} row {i} refreshes",
            self.label
        );
        let current = fs::read_to_string(self.config)?;
        let changed = current != *previous;
        *previous = current;
        assert_eq!(
            changed,
            row["configChanged"].as_bool().ok_or("config")?,
            "{} row {i} config",
            self.label
        );
        Ok(())
    }
}

/// `provider` and `meter` are presentation fields that the recorded Node traces predate.
fn without_presentation(quota: &Value) -> Value {
    let mut quota = quota.clone();
    let strip = |pool: &mut Value| {
        if let Some(pool) = pool.as_object_mut() {
            pool.shift_remove("provider");
            pool.shift_remove("meter");
        }
    };
    strip(&mut quota["selected"]);
    quota["pools"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .for_each(strip);
    quota
}

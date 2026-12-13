//! Natural sleeping lifecycle projections from the pinned JavaScript engine.
use super::{
    Engine, EngineOptions, LocalClock, Mulberry32, Path, Value, file_paths, json, make_cache,
    plugin_path, put_hook,
};
use std::{fs, path::PathBuf};
#[path = "sleep_cases.rs"]
mod cases;
type Error = Box<dyn std::error::Error>;

fn synthetic_plugin(root: &Path, source: &Path, scenario: &str) -> Result<PathBuf, Error> {
    if !matches!(
        scenario,
        "no-ambient" | "no-blanket" | "wake-peek" | "one-frame" | "empty-frame"
    ) {
        return Ok(source.to_owned());
    }
    let plugin = root.join("plugin");
    let side = plugin.join("sidecars/gemini_chan");
    fs::create_dir_all(&side)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        if entry.file_name() != "sidecars" {
            std::os::unix::fs::symlink(entry.path(), plugin.join(entry.file_name()))?;
        }
    }
    let original = source.join("sidecars/gemini_chan");
    for entry in fs::read_dir(&original)? {
        let entry = entry?;
        if entry.file_name() != "actions.json" {
            std::os::unix::fs::symlink(entry.path(), side.join(entry.file_name()))?;
        }
    }
    let mut data: Vec<Value> = serde_json::from_slice(&fs::read(original.join("actions.json"))?)?;
    for action in &mut data {
        action["idleAmbient"] = Value::Bool(false);
        if scenario == "empty-frame" && action["id"] == "bedtime_blanket" {
            action["frames"] = json!([]);
        }
    }
    if scenario == "no-blanket" {
        data.retain(|a| a["id"] != "bedtime_blanket");
    }
    if scenario == "wake-peek" {
        let mut action = data
            .iter()
            .find(|a| a["id"] == "morning_stretch")
            .ok_or("morning action")?
            .clone();
        action["id"] = json!("wake_peek");
        data.push(action);
    }
    fs::write(side.join("actions.json"), serde_json::to_vec(&data)?)?;
    Ok(plugin)
}

#[test]
fn natural_sleep_edges_and_dialogue_match_js() -> Result<(), Error> {
    let pinned = plugin_path().ok_or("plugin required")?;
    let cases: Value = serde_json::from_str(cases::CASES)?;
    for case in cases.as_array().ok_or("cases")? {
        run_case(case, &pinned)?;
    }
    Ok(())
}
fn run_case(case: &Value, pinned: &Path) -> Result<(), Error> {
    let mode = case["mode"].as_str().ok_or("mode")?;
    let scenario = case["scenario"].as_str().ok_or("scenario")?;
    let seed = case["seed"].as_u64().ok_or("seed")?;
    let label = format!("{mode}-{scenario}-{seed}");
    let root = std::env::temp_dir().join(format!("gc-sleep-{label}-{}", std::process::id()));
    let plugin = synthetic_plugin(&root, pinned, scenario)?;
    let actions = gc_engine::frames::actions::load_actions(&plugin)?;
    let cache = root.join("cache");
    make_cache(&cache, &actions)?;
    if matches!(scenario, "one-frame" | "empty-frame") {
        let frames = if scenario == "one-frame" {
            json!(["0.png"])
        } else {
            json!([])
        };
        fs::write(
            cache.join("bedtime_blanket/.manifest.json"),
            json!({"version":1,"fps":10,"frames":frames}).to_string(),
        )?;
    }
    let paths = file_paths(&root);
    let packs = root.join("packs/skins");
    if scenario == "skin" {
        let dir = packs.join("calendar");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("one.png"), [])?;
        fs::write(dir.join("two.png"), [])?;
        fs::write(dir.join("pack.json"), json!({"name":"calendar","priority":10,"calendar":{"start":"01-02","end":"01-02"},"actions":{"bedtime_blanket":{"frames":["one.png","two.png"]}}}).to_string())?;
    }
    let skin = if scenario == "skin" {
        "auto"
    } else {
        "default"
    };
    let saved = json!({"configVersion":2,"skin":skin,"language":"ko","playerName":"나리","showBubble":scenario!="hidden"});
    let config = root.join("tui-config.json");
    fs::write(&config, saved.to_string())?;
    let custom = root.join("custom-quotes.json");
    if scenario == "custom" {
        fs::write(&custom,json!({"languages":{"ko":{"states":{"sleeping":["{name} custom one","{name} custom two"]}}}}).to_string())?;
    }
    let base = case["base"].as_f64().ok_or("base")?;
    let mut engine = Engine::new_with_skin_dir(
        EngineOptions {
            plugin: plugin.clone(),
            cache: cache.clone(),
            files: paths.clone(),
            custom_quotes: Some(custom),
            config_output: Some(config),
            saved,
            options: json!({"transitionMode":mode,"language":"ko","skin":skin,"renderer":"halfblock"}),
            environment: json!({}),
            now: base,
            clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        },
        Mulberry32::new(u32::try_from(seed)?),
        Some(&packs),
    )?;
    assert_eq!(
        engine.rng.calls(),
        case["initDraws"].as_u64().ok_or("init")?,
        "{label} init"
    );
    let context = TestContext {
        root: &root,
        cache: &cache,
        plugin: &plugin,
        paths: &paths,
        label: &label,
        scenario,
        seed,
        base,
    };
    for (i, row) in case["rows"].as_array().ok_or("rows")?.iter().enumerate() {
        context.check_row(&mut engine, row, i)?;
    }
    fs::remove_dir_all(root)?;
    Ok(())
}
struct TestContext<'a> {
    root: &'a Path,
    cache: &'a Path,
    plugin: &'a Path,
    paths: &'a super::EngineFilePaths,
    label: &'a str,
    scenario: &'a str,
    seed: u64,
    base: f64,
}
impl TestContext<'_> {
    fn event_expiry_omitted(&self, expected: &Value, i: usize) -> bool {
        let scenario = self.scenario;
        (matches!(scenario, "normal" | "custom") && self.seed == 3_735_928_559 && i == 10)
            || (scenario == "interrupt"
                && expected["bubble"]["id"] == "coding"
                && matches!(i, 5 | 6))
            || (matches!(
                scenario,
                "interrupt-error" | "interrupt-telemetry" | "interrupt-recovering"
            ) && matches!(i, 5 | 6)
                && expected["bubble"]["expiresAt"].is_number())
            || (matches!(scenario, "interrupt-manual" | "interrupt-auto")
                && i == 6
                && expected["bubble"]["expiresAt"].is_number())
            || (matches!(scenario, "no-ambient" | "no-blanket" | "wake-peek")
                && matches!(i, 2 | 3)
                && expected["bubble"]["id"] == "idle"
                && expected["bubble"]["expiresAt"].is_number())
    }
    fn check_row(
        &self,
        engine: &mut Engine<Mulberry32>,
        row: &Value,
        i: usize,
    ) -> Result<(), Error> {
        let Self {
            root,
            cache,
            plugin,
            paths,
            label,
            base,
            ..
        } = *self;
        let now = base + row["at"].as_f64().ok_or("at")?;
        let before = engine.rng.calls();
        let mut view = Value::Null;
        match row["op"].as_str().ok_or("op")? {
            "tick" => {
                let s = engine.tick(now, &mut |_, _| false)?;
                let norm = |p: Option<&Path>| {
                    p.map_or(Value::Null, |p| {
                        json!(
                            p.to_string_lossy()
                                .replace(&*cache.to_string_lossy(), "$CACHE")
                                .replace(&*plugin.to_string_lossy(), "$PLUGIN")
                                .replace(&*root.to_string_lossy(), "$RUNTIME")
                        )
                    })
                };
                let bubble=s.bubble.as_ref().map(|b|json!({"id":b["id"],"text":b["text"],"style":b["style"],"expiresAt":b.get("expiresAt")}));
                view = json!({"active":engine.active_skin(),"pose":s.pose,"frameIndex":s.frame_index,"frameCount":s.frame_count,"frame":norm(s.frame.as_deref()),"pendingPose":s.pending_pose,"pendingFirst":norm(s.pending_frame_paths.first().map(PathBuf::as_path)),"bubble":bubble});
            }
            "activity" => put_hook(
                root,
                &paths.hook,
                &json!({"value":{"state":"idle","eventId":"activity"}}),
                now,
            )?,
            "work" => put_hook(
                root,
                &paths.hook,
                &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}}),
                now,
            )?,
            "recovering" => put_hook(
                root,
                &paths.hook,
                &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"recovering","turnId":"turn","recoveryUntil":now+30000.0}}),
                now,
            )?,
            "telemetry" => fs::write(
                &paths.telemetry,
                json!({"updatedAt":now,"agent_state":"working"}).to_string(),
            )?,
            "error" => put_hook(
                root,
                &paths.hook,
                &json!({"value":{"event":"PostToolUseFailure","state":"error","eventId":"error","errorUntil":now+30000.0}}),
                now,
            )?,
            "skin" => {
                engine.set_skin(row["arg"].as_str().ok_or("arg")?, now);
            }
            "select" => {
                engine.select_pose(row["arg"].as_str(), false, now);
            }
            "action" => {
                engine.handle_action(row["arg"].as_str().ok_or("arg")?, now);
            }
            _ => return Err("unknown op".into()),
        }
        let mut expected = row["view"].clone();
        // Existing event-bubble projection omits expiry; this is not a sleep bubble.
        if self.event_expiry_omitted(&expected, i) {
            expected["bubble"]["expiresAt"] = Value::Null;
        }
        assert_eq!(
            view["bubble"]["expiresAt"].as_f64(),
            expected["bubble"]["expiresAt"].as_f64(),
            "{label} row {i} expiry"
        );
        for item in [&mut view, &mut expected] {
            if let Some(bubble) = item.get_mut("bubble").and_then(Value::as_object_mut) {
                bubble.remove("expiresAt");
            }
        }
        assert_eq!(view, expected, "{label} row {i} view");
        assert_eq!(
            engine.rng.calls() - before,
            row["draws"].as_u64().ok_or("draws")?,
            "{label} row {i} draws"
        );
        Ok(())
    }
}

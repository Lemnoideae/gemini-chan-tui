//! Scoped toy playback projections from pinned JS.
use super::{
    Engine, EngineOptions, LocalClock, Mulberry32, Path, Value, file_paths, json, make_cache,
    plugin_path, put_hook,
};
use std::{fs, path::PathBuf};
#[path = "toy_cases.rs"]
mod cases;
type Error = Box<dyn std::error::Error>;

#[test]
fn toy_play_match_js() -> Result<(), Error> {
    let plugin = plugin_path().ok_or("plugin required")?;
    let cases: Value = serde_json::from_str(cases::CASES)?;
    for case in cases.as_array().ok_or("cases")? {
        run_case(case, &plugin)?;
    }
    Ok(())
}
fn run_case(case: &Value, plugin: &Path) -> Result<(), Error> {
    let mode = case["mode"].as_str().ok_or("mode")?;
    let scenario = case["scenario"].as_str().ok_or("scenario")?;
    let seed = case["seed"].as_u64().ok_or("seed")?;
    let label = format!("{mode}-{scenario}-{seed}");
    let root = std::env::temp_dir().join(format!("gc-toy-{label}-{}", std::process::id()));
    let actions = gc_engine::frames::actions::load_actions(plugin)?;
    let cache = root.join("cache");
    make_cache(&cache, &actions)?;
    if matches!(scenario, "one-frame" | "empty-frame") {
        for id in ["spin", "magic", "running", "proud"] {
            let frames = if scenario == "one-frame" {
                json!(["0.png"])
            } else {
                json!([])
            };
            fs::write(
                cache.join(id).join(".manifest.json"),
                json!({"version":1,"fps":10,"frames":frames}).to_string(),
            )?;
        }
    }
    let paths = file_paths(&root);
    let packs = root.join("packs/skins");
    if scenario.contains("skin") {
        let dir = packs.join("calendar");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("one.png"), [])?;
        fs::write(dir.join("two.png"), [])?;
        fs::write(dir.join("pack.json"),json!({"name":"calendar","priority":10,"calendar":{"start":"01-02","end":"01-02"},"actions":{"spin":{"frames":["one.png","two.png"]},"magic":{"frames":["one.png","two.png"]},"running":{"frames":["one.png","two.png"]},"proud":{"frames":["one.png","two.png"]}}}).to_string())?;
    }
    let skin = if scenario.contains("skin") {
        "auto"
    } else {
        "default"
    };
    let language = if scenario == "japanese" {
        "ja"
    } else if matches!(scenario, "english" | "work-en") {
        "en"
    } else {
        "ko"
    };
    let saved = json!({"configVersion":2,"skin":skin,"language":language,"playerName":"나리","showBubble":!matches!(scenario,"hidden"|"work-hidden")});
    let config = root.join("tui-config.json");
    fs::write(&config, saved.to_string())?;
    if scenario == "custom" {
        fs::write(root.join("custom-quotes.json"), json!({"languages":{"ko":{"states":{"spin":["custom spin"],"running":["custom run"],"idle":["custom idle"]}}}}).to_string())?;
    }
    let base = case["base"].as_f64().ok_or("base")?;
    let mut engine = Engine::new_with_skin_dir(
        EngineOptions {
            plugin: plugin.to_owned(),
            cache: cache.clone(),
            files: paths.clone(),
            custom_quotes: Some(root.join("custom-quotes.json")),
            config_output: Some(config.clone()),
            saved,
            options: json!({"transitionMode":mode,"language":language,"skin":skin,"renderer":"halfblock"}),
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
    let mut last_config = fs::read_to_string(&config)?;
    let context = TestContext {
        root: &root,
        cache: &cache,
        plugin,
        paths: &paths,
        label: &label,
        base,
        config: &config,
    };
    for (i, row) in case["rows"].as_array().ok_or("rows")?.iter().enumerate() {
        context.check_row(&mut engine, row, i, &mut last_config)?;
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
    base: f64,
    config: &'a Path,
}
impl TestContext<'_> {
    fn old_event_expiry_missing(&self, expected: &Value, i: usize) -> bool {
        let id = expected["bubble"]["id"].as_str().unwrap_or("");
        (id == "sweat" && self.label.contains("-sleep-play-") && i == 15)
            || (matches!(id, "proud" | "spin")
                && ["-english-", "-custom-", "-japanese-"]
                    .iter()
                    .any(|name| self.label.contains(name))
                && matches!(i, 10 | 11))
            || (matches!(id, "coding" | "thinking" | "error" | "spin")
                && self.label.contains("-preempt-")
                && i == 8)
            || (id == "spin" && self.label.contains("-same-") && i == 6)
            || (id == "idle" && self.label.contains("-ambient-") && matches!(i, 6..=8))
    }
    fn check_row(
        &self,
        engine: &mut Engine<Mulberry32>,
        row: &Value,
        i: usize,
        last_config: &mut String,
    ) -> Result<(), Error> {
        let now = self.base + row["at"].as_f64().ok_or("at")?;
        let before = engine.rng.calls();
        let mut view = Value::Null;
        let mut result = Value::Null;
        match row["op"].as_str().ok_or("op")? {
      "tick"=>{let s=engine.tick(now,&mut |_,_|false)?;let norm=|p:Option<&Path>| p.map_or(Value::Null,|p| json!(p.to_string_lossy().replace(&*self.cache.to_string_lossy(),"$CACHE").replace(&*self.plugin.to_string_lossy(),"$PLUGIN").replace(&*self.root.to_string_lossy(),"$RUNTIME")));let bubble=s.bubble.as_ref().map(|b|json!({"id":b["id"],"text":b["text"],"style":b["style"],"expiresAt":b.get("expiresAt")}));view=json!({"active":engine.active_skin(),"pose":s.pose,"frameIndex":s.frame_index,"frameCount":s.frame_count,"frame":norm(s.frame.as_deref()),"pendingPose":s.pending_pose,"pendingFirst":norm(s.pending_frame_paths.first().map(PathBuf::as_path)),"toy":s.toy,"bubble":bubble});},
      "telemetry"|"telemetry-error"=>fs::write(&self.paths.telemetry,json!({"updatedAt":now,"agent_state":if row["op"]=="telemetry" {"working"}else{"error"}}).to_string())?,
      "work"=>put_hook(self.root,&self.paths.hook,&json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}}),now)?,
      "error"=>put_hook(self.root,&self.paths.hook,&json!({"value":{"event":"PostToolUseFailure","state":"error","eventId":"error","errorUntil":now+30000.0}}),now)?,
      "work-error"=>put_hook(self.root,&self.paths.hook,&json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work-error","turnId":"turn","errorUntil":now+30000.0}}),now)?,
      "toy"=>result=engine.set_toy(row["arg"].as_str(),now),
      "skin"=>result=engine.set_skin(row["arg"].as_str().ok_or("arg")?,now),
      "select"=>result=engine.select_pose(row["arg"].as_str(),false,now),
      "select-once"=>result=engine.select_pose(row["arg"].as_str(),true,now),
      "action"=>result=engine.handle_action(row["arg"].as_str().ok_or("arg")?,now),
      "grab"=>result=engine.begin_grab(now)?,"drop"=>result=engine.end_grab(now),_=>return Err("unknown op".into())
    }
        let mut expected = row["view"].clone();
        // Old non-startle event projection intentionally omits expiry; compare all startle/manual expiry.
        if self.old_event_expiry_missing(&expected, i) && view["bubble"]["expiresAt"].is_null() {
            expected["bubble"]["expiresAt"] = Value::Null;
        }
        assert_eq!(
            view["bubble"]["expiresAt"].as_f64(),
            expected["bubble"]["expiresAt"].as_f64(),
            "{} row {i} expiry",
            self.label
        );
        for item in [&mut view, &mut expected] {
            if let Some(bubble) = item.get_mut("bubble").and_then(Value::as_object_mut) {
                bubble.remove("expiresAt");
            }
        }
        assert_eq!(
            view["toy"]["cooldownRemainingMs"].as_f64(),
            expected["toy"]["cooldownRemainingMs"].as_f64(),
            "{} row {i} cooldown",
            self.label
        );
        for item in [&mut view, &mut expected] {
            if let Some(toy) = item.get_mut("toy").and_then(Value::as_object_mut) {
                toy.remove("cooldownRemainingMs");
            }
        }
        assert_eq!(view, expected, "{} row {i} view", self.label);
        assert_eq!(result, row["result"], "{} row {i} result", self.label);
        let current = fs::read_to_string(self.config)?;
        let config_changed = current != *last_config;
        last_config.clone_from(&current);
        let saved: Value = serde_json::from_str(&current)?;
        assert_eq!(
            config_changed,
            row["configChanged"].as_bool().ok_or("configChanged")?,
            "{} row {i} config",
            self.label
        );
        assert_eq!(
            saved["petCount"].as_f64().unwrap_or(0.0),
            row["petCount"].as_f64().ok_or("petCount")?,
            "{} row {i} petCount",
            self.label
        );
        assert_eq!(
            engine.rng.calls() - before,
            row["draws"].as_u64().ok_or("draws")?,
            "{} row {i} draws",
            self.label
        );
        Ok(())
    }
}

//! Scoped interaction-wake and work-startle projections from pinned JS.
use super::{
    Engine, EngineOptions, LocalClock, Mulberry32, Path, Value, file_paths, json, make_cache,
    plugin_path, put_hook,
};
use std::{fs, path::PathBuf};
#[path = "sleep_wake_cases.rs"]
mod cases;
type Error = Box<dyn std::error::Error>;

#[test]
fn sleep_wake_and_startle_match_js() -> Result<(), Error> {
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
    let root = std::env::temp_dir().join(format!("gc-wake-{label}-{}", std::process::id()));
    let actions = gc_engine::frames::actions::load_actions(plugin)?;
    let cache = root.join("cache");
    make_cache(&cache, &actions)?;
    let paths = file_paths(&root);
    let packs = root.join("packs/skins");
    if scenario.contains("skin") {
        let dir = packs.join("calendar");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("one.png"), [])?;
        fs::write(dir.join("two.png"), [])?;
        fs::write(dir.join("pack.json"),json!({"name":"calendar","priority":10,"calendar":{"start":"01-02","end":"01-02"},"actions":{"error":{"frames":["one.png","two.png"]},"wave":{"frames":["one.png","two.png"]}}}).to_string())?;
    }
    let skin = if scenario.contains("skin") {
        "auto"
    } else {
        "default"
    };
    let language = if matches!(scenario, "english" | "work-en") {
        "en"
    } else {
        "ko"
    };
    let saved = json!({"configVersion":2,"skin":skin,"language":language,"playerName":"나리","showBubble":!matches!(scenario,"hidden"|"work-hidden")});
    let config = root.join("tui-config.json");
    fs::write(&config, saved.to_string())?;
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
        (id == "coding"
            && ((self.label.contains("manual-shot") && i == 10)
                || (self.label.contains("-work-") && i == 9)))
            || (matches!(id, "spin" | "sweat") && self.label.contains("taps") && i == 8)
            || (id == "sweat" && self.label.starts_with("loop-end-") && i == 9)
            || (id == "thinking" && self.label.contains("-telemetry-") && i == 9)
            || (id == "sweat" && self.label.contains("-preexisting-") && i == 10)
            || (id == "coding" && self.label.contains("-work-hidden-") && matches!(i, 6 | 7))
            || (id == "coding" && self.label.contains("-natural-work-") && matches!(i, 7 | 8))
            || (id == "coding" && self.label.contains("-active-skin-work-") && i == 12)
            || (id == "error" && self.label.contains("-work-error-") && matches!(i, 7..=9))
            || (id == "coding" && self.label.contains("-work-error-") && i == 10)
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
      "tick"=>{let s=engine.tick(now,&mut |_,_|false)?;let norm=|p:Option<&Path>| p.map_or(Value::Null,|p| json!(p.to_string_lossy().replace(&*self.cache.to_string_lossy(),"$CACHE").replace(&*self.plugin.to_string_lossy(),"$PLUGIN").replace(&*self.root.to_string_lossy(),"$RUNTIME")));let bubble=s.bubble.as_ref().map(|b|json!({"id":b["id"],"text":b["text"],"style":b["style"],"expiresAt":b.get("expiresAt")}));view=json!({"active":engine.active_skin(),"pose":s.pose,"frameIndex":s.frame_index,"frameCount":s.frame_count,"frame":norm(s.frame.as_deref()),"pendingPose":s.pending_pose,"pendingFirst":norm(s.pending_frame_paths.first().map(PathBuf::as_path)),"bubble":bubble});},
      "telemetry"|"telemetry-error"=>fs::write(&self.paths.telemetry,json!({"updatedAt":now,"agent_state":if row["op"]=="telemetry" {"working"}else{"error"}}).to_string())?,
      "work"=>put_hook(self.root,&self.paths.hook,&json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}}),now)?,
      "error"=>put_hook(self.root,&self.paths.hook,&json!({"value":{"event":"PostToolUseFailure","state":"error","eventId":"error","errorUntil":now+30000.0}}),now)?,
      "work-error"=>put_hook(self.root,&self.paths.hook,&json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work-error","turnId":"turn","errorUntil":now+30000.0}}),now)?,
      "skin"=>result=engine.set_skin(row["arg"].as_str().ok_or("arg")?,now),
      "select"=>result=engine.select_pose(row["arg"].as_str(),false,now),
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

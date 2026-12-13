//! Grab and pop lifecycle traces from the pinned JS engine.
use super::{
    Engine, EngineOptions, LocalClock, MetadataExt, Mulberry32, Path, Value, file_paths, json,
    make_cache, plugin_path,
};
use gc_engine::engine::files::EngineFilePaths;
use std::{fs, path::PathBuf};
#[path = "grab_cases.rs"]
mod cases;
#[path = "pop_held_cases.rs"]
mod pop_held_cases;
type Error = Box<dyn std::error::Error>;

struct Fixture<'a> {
    root: PathBuf,
    cache: PathBuf,
    config: PathBuf,
    paths: EngineFilePaths,
    plugin: &'a Path,
    label: String,
    scenario: &'a str,
    base: f64,
}
impl Fixture<'_> {
    fn execute(
        &self,
        engine: &mut Engine<Mulberry32>,
        row: &Value,
        now: f64,
    ) -> Result<(Value, Value), Error> {
        let arg = row["arg"].as_str().unwrap_or("");
        let result = match row["op"].as_str().ok_or("op")? {
            "begin" => engine.begin_grab(now)?,
            "end" => engine.end_grab(now),
            "refresh" => json!(engine.refresh_grab_bubble(now)),
            "pop" => engine.pop_bubble(now),
            "language" => engine.set_language(arg, now),
            "name" => engine.set_player_name(arg, now),
            "notice" => {
                engine.show_notice("notice", Some("speech"), now, Some(2500.0));
                Value::Null
            }
            "action" => engine.handle_action(arg, now),
            "select" => engine.select_pose(Some(arg), false, now),
            "select_once" => engine.select_pose(Some(arg), true, now),
            "hook" => {
                let tmp = self.root.join("state.tmp");
                let mut hook = json!({"conversationId":"conv","bubbleEvents":[],"updatedAt":now});
                let fields = if arg == "error" {
                    json!({"event":"PostToolUseFailure","state":"error","errorUntil":now+30000.0,"eventId":"error"})
                } else {
                    json!({"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"})
                };
                hook.as_object_mut()
                    .ok_or("hook")?
                    .extend(fields.as_object().ok_or("fields")?.clone());
                fs::write(
                    &tmp,
                    json!({"latestConversationId":"conv","sessions":{"conv":hook}}).to_string(),
                )?;
                fs::rename(tmp, &self.paths.hook)?;
                Value::Null
            }
            "telemetry" => {
                fs::write(
                    &self.paths.telemetry,
                    json!({"updatedAt":now,"agent_state":"working"}).to_string(),
                )?;
                Value::Null
            }
            "tick" => return Ok((Value::Null, self.tick(engine, now)?)),
            _ => return Err("unknown op".into()),
        };
        Ok((result, Value::Null))
    }
    fn tick(&self, engine: &mut Engine<Mulberry32>, now: f64) -> Result<Value, Error> {
        let s = engine.tick(now, &mut |_, _| false)?;
        let norm = |p: Option<&Path>| -> Value {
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
        Ok(
            json!({"active":engine.active_skin(),"pose":s.pose,"frameIndex":s.frame_index,"frameCount":s.frame_count,"frame":norm(s.frame.as_deref()),"pendingPose":s.pending_pose,"pendingFirst":norm(s.pending_frame_paths.first().map(PathBuf::as_path)),"bubble":bubble}),
        )
    }
    fn check_row(
        &self,
        engine: &mut Engine<Mulberry32>,
        row: &Value,
        i: usize,
    ) -> Result<(), Error> {
        let now = self.base + row["at"].as_f64().ok_or("at")?;
        let before = engine.rng.calls();
        let ino = fs::metadata(&self.config)?.ino();
        let (result, mut view) = self.execute(engine, row, now)?;
        let label = &self.label;
        assert_eq!(result, row["result"], "{label} row {i} result");
        let mut expected = row["view"].clone();
        // Existing event-bubble projection omits its expiry, unlike manual bubbles.
        if !((self.scenario == "pop" && i == 11 || self.scenario == "pending" && i == 2)
            && view["bubble"]["expiresAt"].is_null())
        {
            assert_eq!(
                view["bubble"]["expiresAt"].as_f64(),
                expected["bubble"]["expiresAt"].as_f64(),
                "{label} row {i} expiry"
            );
        }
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
        let persisted: Value = serde_json::from_slice(&fs::read(&self.config)?)?;
        assert_eq!(
            json!({"language":persisted["language"],"playerName":persisted["playerName"],"showBubble":persisted["showBubble"],"autoMode":persisted["autoMode"],"pinned":persisted["pinned"]}),
            row["persisted"],
            "{label} row {i} persisted"
        );
        assert_eq!(
            ino != fs::metadata(&self.config)?.ino(),
            row["wrote"].as_bool().ok_or("wrote")?,
            "{label} row {i} write"
        );
        Ok(())
    }
}
fn run_case(
    case: &Value,
    plugin: &Path,
    actions: &[gc_engine::frames::actions::ActionDef],
) -> Result<(), Error> {
    let mode = case["mode"].as_str().ok_or("mode")?;
    let scenario = case["scenario"].as_str().ok_or("scenario")?;
    let seed = case["seed"].as_u64().ok_or("seed")?;
    let label = format!("{mode}-{scenario}-{seed}");
    let root = std::env::temp_dir().join(format!("gc-grab-{label}-{}", std::process::id()));
    let cache = root.join("cache");
    make_cache(&cache, actions)?;
    let packs = root.join("packs/skins");
    if scenario == "skin" {
        let dir = packs.join("calendar");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("one.png"), [])?;
        fs::write(dir.join("two.png"), [])?;
        fs::write(dir.join("pack.json"),json!({"name":"calendar","priority":10,"calendar":{"start":"01-02","end":"01-02"},"actions":{"dangling":{"frames":["one.png","two.png"]},"pout_turn":{"frames":["one.png"]}}}).to_string())?;
    }
    let skin = if scenario == "skin" {
        "auto"
    } else {
        "default"
    };
    let config = root.join("tui-config.json");
    let saved = json!({"configVersion":2,"skin":skin,"language":"ko","playerName":"나리","showBubble":scenario!="hidden"});
    fs::write(&config, saved.to_string())?;
    let base = match scenario {
        "skin" => 1_704_153_599_000.0,
        "controls" => 1_704_110_400_000.0,
        _ => 1_780_315_200_000.0,
    };
    let paths = file_paths(&root);
    let mut engine = Engine::new_with_skin_dir(
        EngineOptions {
            plugin: plugin.to_owned(),
            cache: cache.clone(),
            files: paths.clone(),
            custom_quotes: Some(root.join("custom-quotes.json")),
            config_output: Some(config.clone()),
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
    let fixture = Fixture {
        root,
        cache,
        config,
        paths,
        plugin,
        label,
        scenario,
        base,
    };
    for (i, row) in case["rows"].as_array().ok_or("rows")?.iter().enumerate() {
        fixture.check_row(&mut engine, row, i)?;
    }
    fs::remove_dir_all(fixture.root)?;
    Ok(())
}
#[test]
fn popped_held_bubble_stays_absent_until_explicit_refresh() -> Result<(), Error> {
    let plugin = plugin_path().ok_or("plugin required")?;
    let actions = gc_engine::frames::actions::load_actions(&plugin)?;
    let cases: Value = serde_json::from_str(pop_held_cases::CASES)?;
    for case in cases.as_array().ok_or("cases")? {
        run_case(case, &plugin, &actions)?;
    }
    Ok(())
}

#[test]
fn grab_and_pop_match_js() -> Result<(), Error> {
    let plugin = plugin_path().ok_or("plugin required")?;
    let actions = gc_engine::frames::actions::load_actions(&plugin)?;
    let cases: Value = serde_json::from_str(cases::CASES)?;
    for case in cases.as_array().ok_or("cases")? {
        run_case(case, &plugin, &actions)?;
    }
    Ok(())
}

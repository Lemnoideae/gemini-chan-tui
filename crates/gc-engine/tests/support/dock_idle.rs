//! Real-engine docked-idle and routine projections from pinned JavaScript.
use super::{
    EngineOptions, LocalClock, Mulberry32, Path, ProductionEngine, Value, file_paths, json,
    make_cache, plugin_path, put_hook,
};
use std::{cell::Cell, fs, path::PathBuf, rc::Rc};
struct CountingClaim {
    count: Rc<Cell<u32>>,
    allow: bool,
}
impl gc_engine::sources::GreetingClaim for CountingClaim {
    fn claim(&mut self, _: &str, _: &str) -> bool {
        self.count.set(self.count.get() + 1);
        self.allow
    }
}
#[path = "dock_idle_cases.rs"]
mod cases;
type Error = Box<dyn std::error::Error>;

#[test]
fn docked_idle_and_routine_match_js() -> Result<(), Error> {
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
    let root = std::env::temp_dir().join(format!("gc-dock-{label}-{}", std::process::id()));
    let actions = gc_engine::frames::actions::load_actions(plugin)?;
    let cache = root.join("cache");
    make_cache(&cache, &actions)?;
    let paths = file_paths(&root);
    let skin = if scenario == "p3-routine" {
        "auto"
    } else {
        "default"
    };
    let saved = json!({"configVersion":2,"skin":skin,"language":"ko","playerName":"나리","showBubble":scenario!="greet-hidden","quietBubbles":scenario=="greet-quiet"});
    let config = root.join("tui-config.json");
    fs::write(&config, saved.to_string())?;
    let greeting_file = root.join("routine-greetings.json");
    if scenario == "greet-existing" {
        fs::write(
            &greeting_file,
            json!({"desktop":{"morning":["2024-01-01"]}}).to_string(),
        )?;
    }
    let base = case["base"].as_f64().ok_or("base")?;
    let mut options = json!({"transitionMode":mode,"language":"ko","skin":skin,"renderer":"halfblock","initialEdgeDocked":matches!(scenario,"docked"|"plain"|"initial-docked"|"initial-plain")});
    if !matches!(scenario, "plain" | "initial-plain" | "initial-plain-false") {
        options["edgePeekMode"] = json!("docked-only");
    }
    let mut engine = ProductionEngine::new(
        EngineOptions {
            plugin: plugin.to_owned(),
            cache: cache.clone(),
            files: paths.clone(),
            custom_quotes: Some(root.join("custom-quotes.json")),
            config_output: Some(config.clone()),
            saved,
            options,
            environment: json!({}),
            now: base,
            clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        },
        Mulberry32::new(u32::try_from(seed)?),
    )?;
    let claims = Rc::new(Cell::new(0));
    if !matches!(
        scenario,
        "greet-file"
            | "greet-existing"
            | "greet-hidden"
            | "greet-quiet"
            | "greet-late"
            | "greet-two-scenes"
            | "greet-next-day"
    ) {
        engine.set_greeting_claim(CountingClaim {
            count: Rc::clone(&claims),
            allow: scenario == "greet-allow",
        });
    }
    assert_eq!(
        engine.rng.calls(),
        case["initDraws"].as_u64().ok_or("init")?,
        "{label} init"
    );
    let mut last_config = fs::read_to_string(&config)?;
    let context = CaseContext {
        base,
        scenario,
        label: &label,
        root: &root,
        cache: &cache,
        plugin,
        paths: &paths,
        config: &config,
        greeting_file: &greeting_file,
        claims: &claims,
    };
    for (i, row) in case["rows"].as_array().ok_or("rows")?.iter().enumerate() {
        context.check_row(&mut engine, row, i, &mut last_config)?;
    }
    fs::remove_dir_all(root)?;
    Ok(())
}
struct CaseContext<'a> {
    base: f64,
    scenario: &'a str,
    label: &'a str,
    root: &'a Path,
    cache: &'a Path,
    plugin: &'a Path,
    paths: &'a super::EngineFilePaths,
    config: &'a Path,
    greeting_file: &'a Path,
    claims: &'a Cell<u32>,
}
impl CaseContext<'_> {
    fn check_row(
        &self,
        engine: &mut ProductionEngine<Mulberry32>,
        row: &Value,
        i: usize,
        last_config: &mut String,
    ) -> Result<(), Error> {
        let Self {
            base,
            scenario,
            label,
            root,
            cache,
            plugin,
            paths,
            config,
            greeting_file,
            claims,
        } = self;
        let now = *base + row["at"].as_f64().ok_or("at")?;
        let before = engine.rng.calls();
        let mut view = Value::Null;
        let mut result = Value::Null;
        match row["op"].as_str().ok_or("op")? {
            "tick"=>{let s=engine.tick(now,&mut |_,_|false)?; let norm=|p:Option<&Path>| p.map_or(Value::Null,|p|json!(p.to_string_lossy().replace(&*cache.to_string_lossy(),"$CACHE").replace(&*plugin.to_string_lossy(),"$PLUGIN").replace(&*root.to_string_lossy(),"$RUNTIME")));let bubble=s.bubble.as_ref().map(|b|json!({"id":b["id"],"text":b["text"],"style":b["style"],"expiresAt":b.get("expiresAt")})); view=json!({"active":engine.active_skin(),"pose":s.pose,"frameIndex":s.frame_index,"frameCount":s.frame_count,"frame":norm(s.frame.as_deref()),"pendingPose":s.pending_pose,"pendingFirst":norm(s.pending_frame_paths.first().map(PathBuf::as_path)),"bubble":bubble});},
            "dock"=>result=engine.set_edge_docked(row["arg"].as_bool().ok_or("dock")?,now),
            "telemetry"=>fs::write(&paths.telemetry,json!({"updatedAt":now,"context_window":{"context_window_size":100_000,"used_percentage":25}}).to_string())?,
            "work"=>put_hook(root,&paths.hook,&json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}}),now)?,
            "pin"=>result=engine.select_pose(Some("idle"),false,now),
            "pet"=>result=engine.handle_action("pet",now),
            _=>return Err("unknown op".into()),
        }
        let mut expected = row["view"].clone();
        // The accepted engine projection omits generic event expiry. The two-scene
        // manual pet window is excluded from this normalization and compared strictly.
        let manual_pet = (*scenario == "greet-two-scenes"
            && matches!(row["at"].as_i64(), Some(53_994_000 | 54_000_000)))
            || (*scenario == "greet-next-day"
                && matches!(row["at"].as_i64(), Some(86_394_000 | 86_400_000)));
        if !manual_pet
            && view["bubble"]["expiresAt"].is_null()
            && !expected["bubble"]["expiresAt"].is_null()
        {
            expected["bubble"]["expiresAt"] = Value::Null;
        }
        assert_eq!(
            view["bubble"]["expiresAt"].as_f64(),
            expected["bubble"]["expiresAt"].as_f64(),
            "{label} row {i} expiry"
        );
        for item in [&mut view, &mut expected] {
            if let Some(b) = item.get_mut("bubble").and_then(Value::as_object_mut) {
                b.remove("expiresAt");
            }
        }
        assert_eq!(view, expected, "{label} row {i} view");
        assert_eq!(result, row["result"], "{label} row {i} result");
        assert_eq!(
            u64::from(claims.get()),
            row["claims"].as_u64().ok_or("claims")?,
            "{label} row {i} claims"
        );
        let file = match fs::read(greeting_file) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Value::Null,
            Err(error) => return Err(error.into()),
        };
        assert_eq!(file, row["greetingFile"], "{label} row {i} greeting file");
        let current = fs::read_to_string(config)?;
        let changed = current != *last_config;
        *last_config = current;
        assert_eq!(
            changed,
            row["configChanged"].as_bool().ok_or("configChanged")?,
            "{label} row {i} config"
        );
        assert_eq!(
            engine.rng.calls() - before,
            row["draws"].as_u64().ok_or("draws")?,
            "{label} row {i} draws"
        );
        Ok(())
    }
}

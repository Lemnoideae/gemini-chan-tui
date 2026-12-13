//! Production tick projections against committed JS traces.
#![cfg(feature = "oracle")]
use gc_engine::{
    clock::LocalClock,
    engine::{
        companion::{Engine as ProductionEngine, EngineOptions},
        files::EngineFilePaths,
    },
    random::Mulberry32,
};
use serde_json::{Value, json};
use std::{
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

// Earlier probe-based suites (skin, grab, sleep, toy, and others) inject
// claimGreeting: () => false; production and tests/oracle/trace.mjs use the file claim.
struct RefuseGreeting;
impl gc_engine::sources::GreetingClaim for RefuseGreeting {
    fn claim(&mut self, _day: &str, _scene: &str) -> bool {
        false
    }
}
struct Engine<R: gc_engine::Rng>(ProductionEngine<R>);
impl<R: gc_engine::Rng> Engine<R> {
    fn new(input: EngineOptions, rng: R) -> Result<Self, Box<dyn std::error::Error>> {
        let mut engine = ProductionEngine::new(input, rng)?;
        engine.set_greeting_claim(RefuseGreeting);
        Ok(Self(engine))
    }
    fn new_with_skin_dir(
        input: EngineOptions,
        rng: R,
        dir: Option<&Path>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let mut engine = ProductionEngine::new_with_skin_dir(input, rng, dir)?;
        engine.set_greeting_claim(RefuseGreeting);
        Ok(Self(engine))
    }
}
impl<R: gc_engine::Rng> std::ops::Deref for Engine<R> {
    type Target = ProductionEngine<R>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl<R: gc_engine::Rng> std::ops::DerefMut for Engine<R> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

#[path = "support/awake_interaction_cases.rs"]
mod awake_interaction_cases;
#[path = "support/basic_controls.rs"]
mod basic_controls;
#[path = "support/completion_quote_cases.rs"]
mod completion_quote_cases;
#[path = "support/dock_idle.rs"]
mod dock_idle;
#[path = "support/full_snapshot.rs"]
mod full_snapshot;
#[path = "support/grab_controls.rs"]
mod grab_controls;
#[path = "support/language_controls.rs"]
mod language_controls;
#[path = "support/live_sources.rs"]
mod live_sources;
#[path = "support/live_worker_tests.rs"]
mod live_worker_tests;
#[path = "support/loop_hook_cases.rs"]
mod loop_hook_cases;
#[path = "support/manual_pose_cases.rs"]
mod manual_pose_cases;
#[path = "support/quota_controls.rs"]
mod quota_controls;
#[path = "support/reward_context.rs"]
mod reward_context;
#[path = "support/skin_controls.rs"]
mod skin_controls;
#[path = "support/sleep_edges.rs"]
mod sleep_edges;
#[path = "support/sleep_wake.rs"]
mod sleep_wake;
#[path = "support/toy_play.rs"]
mod toy_play;
#[path = "support/wake_lifecycle.rs"]
mod wake_lifecycle;

fn make_cache(
    cache: &Path,
    actions: &[gc_engine::frames::actions::ActionDef],
) -> std::io::Result<()> {
    for action in actions {
        let dir = cache.join(&action.id);
        std::fs::create_dir_all(&dir)?;
        let frames: Vec<_> = (0..50).map(|i| format!("{i}.png")).collect();
        std::fs::write(
            dir.join(".manifest.json"),
            json!({"version":1,"fps":10,"frames":frames}).to_string(),
        )?;
        for frame in frames {
            std::fs::write(dir.join(frame), [])?;
        }
    }
    Ok(())
}
fn put_hook(
    root: &Path,
    path: &Path,
    event: &Value,
    now: f64,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut hook = json!({"conversationId":"conv","bubbleEvents":[],"updatedAt":now});
    if let (Some(target), Some(source)) = (hook.as_object_mut(), event["value"].as_object()) {
        target.extend(source.clone());
    }
    let tmp = root.join("state.new");
    std::fs::write(
        &tmp,
        json!({"latestConversationId":"conv","sessions":{"conv":hook}}).to_string(),
    )?;
    std::fs::rename(tmp, path)?;
    Ok(())
}
fn check_fresh_inputs(
    engine: &mut Engine<Mulberry32>,
    paths: &EngineFilePaths,
    now: f64,
) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::write(
        &paths.telemetry,
        json!({"updatedAt": now, "agent_state": "working"}).to_string(),
    )?;
    std::fs::write(&paths.hint, json!({"activeConversationId":"conv", "conversations":{"conv":{"updatedAt":now,"phase":"coding","category":"fresh"}}}).to_string())?;
    let mut called = false;
    let output = engine.tick(now, &mut |files, _| {
        called = true;
        assert_eq!(
            files.hook.as_ref().and_then(|v| v["eventId"].as_str()),
            Some("work")
        );
        assert_eq!(
            files
                .telemetry
                .as_ref()
                .and_then(|v| v["agent_state"].as_str()),
            Some("working")
        );
        assert_eq!(
            files
                .active_hint
                .as_ref()
                .and_then(|v| v["category"].as_str()),
            Some("fresh")
        );
        true
    })?;
    assert!(called);
    assert_eq!(output.active_work_category, Some(json!("background-tasks")));
    Ok(())
}
fn check_expiry(
    engine: &mut Engine<Mulberry32>,
    paths: &EngineFilePaths,
    hook_at: f64,
) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::remove_file(&paths.telemetry)?;
    let expired = engine.tick(
        hook_at + gc_engine::upstream::pose_scheduler::WORK_LEASE_MS,
        &mut |_, _| false,
    )?;
    assert!(!expired.working, "work must expire at the lease boundary");
    assert_ne!(expired.pose, "coding");
    assert_ne!(expired.pose, "running");
    Ok(())
}
fn file_paths(root: &Path) -> EngineFilePaths {
    EngineFilePaths {
        hook: root.join("state.json"),
        active_conversation: root.join("active.json"),
        telemetry: root.join("telemetry.json"),
        quota_snapshot: None,
        hint: root.join("hint.json"),
    }
}
fn setup_loop(
    name: &str,
    now: f64,
    single: bool,
) -> Result<(PathBuf, EngineFilePaths, Engine<Mulberry32>), Box<dyn std::error::Error>> {
    setup_mode(name, now, single, "loop-end")
}
fn setup_mode(
    name: &str,
    now: f64,
    single: bool,
    mode: &str,
) -> Result<(PathBuf, EngineFilePaths, Engine<Mulberry32>), Box<dyn std::error::Error>> {
    let plugin = plugin_path().ok_or("plugin location requires HOME or an override")?;
    let actions = gc_engine::frames::actions::load_actions(&plugin)?;
    let root = std::env::temp_dir().join(format!("gc-loop-{name}-{}", std::process::id()));
    let cache = root.join("cache");
    make_cache(&cache, &actions)?;
    if single {
        std::fs::write(
            cache.join("idle/.manifest.json"),
            json!({"version":1,"fps":10,"frames":["0.png"]}).to_string(),
        )?;
    }
    let paths = file_paths(&root);
    let engine = Engine::new(
        EngineOptions {
            plugin,
            cache,
            files: paths.clone(),
            custom_quotes: None,
            config_output: None,
            saved: json!({}),
            options: json!({"transitionMode":mode,"language":"ko","skin":"default","renderer":"halfblock"}),
            environment: json!({}),
            now,
            clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        },
        Mulberry32::new(1),
    )?;
    Ok((root, paths, engine))
}
fn plugin_path() -> Option<PathBuf> {
    std::env::var_os("GEMINI_CHAN_PLUGIN_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|home| PathBuf::from(home).join(".gemini/config/plugins/gemini-chan"))
        })
}
fn compare_tick(
    output: &gc_engine::engine::companion::Tick,
    cache: &Path,
    expected: &Value,
    draws: u64,
    location: (&str, u64, usize),
) -> Result<(), std::path::StripPrefixError> {
    let (scenario, seed, index) = location;
    let frame = output
        .frame
        .as_ref()
        .map(|p| {
            p.strip_prefix(cache)
                .map(|rel| format!("cache/{}", rel.display()))
        })
        .transpose()?;
    let pending: Vec<_> = output
        .pending_frame_paths
        .iter()
        .map(|p| {
            p.strip_prefix(cache)
                .map(|rel| format!("cache/{}", rel.display()))
        })
        .collect::<Result<_, _>>()?;
    assert_eq!(
        Some(output.at),
        expected["at"].as_f64(),
        "scenario {scenario} seed {seed} row {index} field at"
    );
    for (key, actual) in [
        ("pendingFramePaths", json!(pending)),
        ("randomCalls", json!(draws)),
        ("pose", json!(output.pose)),
        ("pendingPose", json!(output.pending_pose)),
        ("bubble", json!(output.bubble)),
        ("working", json!(output.working)),
        ("activeWorkCategory", json!(output.active_work_category)),
        ("frame", json!(frame)),
        ("frameIndex", json!(output.frame_index)),
        ("frameCount", json!(output.frame_count)),
    ] {
        assert_eq!(
            actual, expected[key],
            "scenario {scenario} seed {seed} row {index} field {key}"
        );
    }
    Ok(())
}
fn compare_manual_tick(
    engine: &mut Engine<Mulberry32>,
    cache: &Path,
    row: &Value,
    label: &str,
    index: usize,
) -> Result<(), Box<dyn std::error::Error>> {
    let before = engine.rng.calls();
    let tick = engine.tick(row["at"].as_f64().ok_or("missing time")?, &mut |_, _| false)?;
    let expiry = tick.bubble.as_ref().and_then(|v| v.get("expiresAt"));
    assert_eq!(
        json!(expiry.is_some()),
        row["manualBubble"],
        "{label} row {index} manual bubble presence"
    );
    if let Some(expires) = expiry {
        assert_eq!(
            expires.as_f64(),
            row["bubbleExpiresAt"].as_f64(),
            "{label} row {index} manual bubble expiry"
        );
    }
    let mut bubble = tick.bubble.clone();
    if let Some(object) = bubble.as_mut().and_then(Value::as_object_mut) {
        object.remove("expiresAt");
    }
    let frame = tick
        .frame
        .as_ref()
        .map(|path| {
            path.strip_prefix(cache)
                .map(|p| format!("cache/{}", p.display()))
        })
        .transpose()?;
    let pending: Vec<_> = tick
        .pending_frame_paths
        .iter()
        .map(|path| {
            path.strip_prefix(cache)
                .map(|p| format!("cache/{}", p.display()))
        })
        .collect::<Result<_, _>>()?;
    let expected_pending: Vec<_> = row["pendingPose"].as_str().map_or_else(Vec::new, |id| {
        (0..50).map(|i| format!("cache/{id}/{i}.png")).collect()
    });
    assert_eq!(
        pending, expected_pending,
        "{label} row {index} pending paths"
    );
    for (key, actual) in [
        ("pose", json!(tick.pose)),
        ("pendingPose", json!(tick.pending_pose)),
        ("frame", json!(frame)),
        ("frameIndex", json!(tick.frame_index)),
        ("frameCount", json!(tick.frame_count)),
        ("working", json!(tick.working)),
        ("activeWorkCategory", json!(tick.active_work_category)),
        ("bubble", json!(bubble)),
        ("randomCalls", json!(engine.rng.calls() - before)),
    ] {
        assert_eq!(actual, row[key], "{label} row {index} {key}");
    }
    Ok(())
}

#[test]
fn awake_interactions_match_pinned_js() {
    let cases: Value = serde_json::from_str(awake_interaction_cases::CASES).unwrap();
    let plugin = plugin_path().expect("set GEMINI_CHAN_PLUGIN_DIR to the plugin 1.2.0 directory");
    let actions = gc_engine::frames::actions::load_actions(&plugin).unwrap_or_else(|e| {
        panic!("{e}; set GEMINI_CHAN_PLUGIN_DIR to the plugin 1.2.0 directory")
    });
    let base = 1_780_315_200_000.0;
    for case in cases.as_array().unwrap() {
        let mode = case["mode"].as_str().unwrap();
        let scenario = case["scenario"].as_str().unwrap();
        let seed = case["seed"].as_u64().unwrap();
        let label = format!("{mode}-{scenario}-{seed}");
        let root = std::env::temp_dir().join(format!("gc-awake-{label}-{}", std::process::id()));
        let cache = root.join("cache");
        make_cache(&cache, &actions).unwrap();
        if scenario == "long" {
            for id in ["petting", "pet_nuzzle"] {
                let dir = cache.join(id);
                let frames: Vec<_> = (0..100).map(|i| format!("{i}.png")).collect();
                for f in &frames {
                    std::fs::write(dir.join(f), []).unwrap();
                }
                std::fs::write(
                    dir.join(".manifest.json"),
                    json!({"version":1,"fps":10,"frames":frames}).to_string(),
                )
                .unwrap();
            }
        }
        let paths = file_paths(&root);
        let config_path = root.join("tui-config.json");
        let saved = if matches!(scenario, "hidden" | "visible") {
            json!({"showBubble":scenario == "visible","quietBubbles":false,"playerName":"나리"})
        } else {
            json!({"playerName":"나리"})
        };
        std::fs::write(&config_path, saved.to_string()).unwrap();
        let mut engine = Engine::new(EngineOptions {
            plugin:plugin.clone(), cache:cache.clone(), files:paths.clone(), custom_quotes:None,
            config_output:Some(config_path.clone()), saved,
            options:json!({"transitionMode":mode,"language":"ko","skin":"default","renderer":"halfblock"}),
            environment:json!({}), now:base, clock:LocalClock::new(jiff::tz::TimeZone::UTC),
        }, Mulberry32::new(u32::try_from(seed).unwrap())).unwrap();
        if scenario == "busy" {
            put_hook(&root, &paths.hook, &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}}),base).unwrap();
        }
        for (index, row) in case["rows"].as_array().unwrap().iter().enumerate() {
            match row["type"].as_str().unwrap() {
                "init" => assert_eq!(engine.rng.calls(),row["draws"].as_u64().unwrap(),"{label} init"),
                "cmd" => {
                    let before=engine.rng.calls();
                    let prev=std::fs::read(&config_path).ok();
                    let inode=std::fs::metadata(&config_path).unwrap().ino();
                    let now=base+row["offset"].as_f64().unwrap();
                    let id=row["id"].as_str();
                    let result=if row["method"]=="select" {engine.select_pose(id,row["option"]["mode"]=="once",now)} else {engine.handle_action(id.unwrap(),now)};
                    assert_eq!(result,row["result"],"{label} row {index} return");
                    assert_eq!(engine.rng.calls()-before,row["draws"].as_u64().unwrap(),"{label} row {index} draws");
                    assert_eq!(engine.config.config["petCount"].as_f64(),row["petCount"].as_f64(),"{label} row {index} pet count");
                    let after=std::fs::read(&config_path).ok();
                    assert_eq!(prev!=after,row["changed"].as_bool().unwrap(),"{label} row {index} content change");
                    assert_eq!(inode!=std::fs::metadata(&config_path).unwrap().ino(),row["wrote"].as_bool().unwrap(),"{label} row {index} write");
                    let persisted:Value=serde_json::from_slice(after.as_ref().unwrap()).unwrap();
                    for key in ["autoMode","pinned"] {assert_eq!(persisted[key],row["persisted"][key],"{label} row {index} persisted {key}");}
                    assert_eq!(persisted["petCount"].as_f64(),row["persisted"]["petCount"].as_f64(),"{label} row {index} persisted count");
                }
                "hook" => put_hook(&root, &paths.hook, &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}}),base+row["offset"].as_f64().unwrap()).unwrap(),
                "tick" => {
                    let before=engine.rng.calls();
                    let tick=engine.tick(row["at"].as_f64().unwrap(), &mut |_,_|false).unwrap();
                    let expires=tick.bubble.as_ref().and_then(|v|v.get("expiresAt")).and_then(Value::as_f64);
                    if row["manualBubble"] == true { assert_eq!(expires,row["bubbleExpiresAt"].as_f64(),"{label} row {index} manual expiry"); }
                    let mut bubble=tick.bubble.clone();
                    if let Some(obj)=bubble.as_mut().and_then(Value::as_object_mut) {obj.remove("expiresAt");}
                    let frame=tick.frame.as_ref().map(|p|format!("cache/{}",p.strip_prefix(&cache).unwrap().display()));
                    let pending:Vec<_>=tick.pending_frame_paths.iter().map(|p|format!("cache/{}",p.strip_prefix(&cache).unwrap().display())).collect();
                    assert_eq!(json!(pending),row["pendingFramePaths"],"{label} row {index} pending paths");
                    for (key,actual) in [("pose",json!(tick.pose)),("pendingPose",json!(tick.pending_pose)),("frame",json!(frame)),("frameIndex",json!(tick.frame_index)),("frameCount",json!(tick.frame_count)),("working",json!(tick.working)),("activeWorkCategory",json!(tick.active_work_category)),("bubble",json!(bubble)),("randomCalls",json!(engine.rng.calls()-before))] {assert_eq!(actual,row[key],"{label} row {index} {key}");}
                }
                other=>panic!("unexpected row {other}"),
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn manual_pose_commands_and_ticks_match_pinned_js() {
    let cases: Value = serde_json::from_str(manual_pose_cases::CASES).unwrap();
    let plugin = plugin_path().unwrap();
    let actions = gc_engine::frames::actions::load_actions(&plugin).unwrap();
    let base = 1_780_315_200_000.0;
    for case in cases.as_array().unwrap() {
        let mode = case["mode"].as_str().unwrap();
        let scenario = case["scenario"].as_str().unwrap();
        let seed = case["seed"].as_u64().unwrap();
        let label = format!("{mode}-{scenario}-{seed}");
        let root = std::env::temp_dir().join(format!("gc-manual-{label}-{}", std::process::id()));
        let cache = root.join("cache");
        make_cache(&cache, &actions).unwrap();
        let paths = file_paths(&root);
        let config_path = root.join("tui-config.json");
        let saved = match scenario {
            "saved" => json!({"autoMode":false,"pinned":"reading"}),
            "flags" => json!({"showBubble":false,"quietBubbles":false}),
            "visible-flags" => json!({"showBubble":true,"quietBubbles":false}),
            _ => json!({}),
        };
        if matches!(scenario, "saved" | "flags" | "visible-flags") {
            std::fs::write(&config_path, saved.to_string()).unwrap();
        }
        let mut engine = Engine::new(EngineOptions {
            plugin: plugin.clone(), cache: cache.clone(), files: paths.clone(), custom_quotes: None,
            config_output: Some(config_path.clone()), saved,
            options: json!({"transitionMode":mode,"language":"ko","skin":"default","renderer":"halfblock"}),
            environment: json!({}), now:base, clock:LocalClock::new(jiff::tz::TimeZone::UTC),
        }, Mulberry32::new(u32::try_from(seed).unwrap())).unwrap();
        let hook = if matches!(scenario, "preempt" | "once-preempt") {
            json!({"value":{"event":"Stop","state":"proud","eventId":"stop","until":base+30000.0}})
        } else {
            json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}})
        };
        put_hook(&root, &paths.hook, &hook, base).unwrap();
        for (index, row) in case["rows"].as_array().unwrap().iter().enumerate() {
            match row["type"].as_str().unwrap() {
                "init" => assert_eq!(
                    engine.rng.calls(),
                    row["draws"].as_u64().unwrap(),
                    "{label} init"
                ),
                "cmd" => {
                    let before = engine.rng.calls();
                    let existing = std::fs::metadata(&config_path).ok();
                    let now = base + row["offset"].as_f64().unwrap();
                    let id = row["id"].as_str();
                    let result = if row["method"] == "select" {
                        engine.select_pose(id, row["option"]["mode"] == "once", now)
                    } else {
                        engine.handle_action(id.unwrap(), now)
                    };
                    assert_eq!(result, row["result"], "{label} row {index} return");
                    assert_eq!(
                        engine.rng.calls() - before,
                        row["draws"].as_u64().unwrap(),
                        "{label} row {index} command draws"
                    );
                    let persisted = std::fs::read(&config_path).ok().map(|bytes| {
                        let v: Value = serde_json::from_slice(&bytes).unwrap();
                        json!({"autoMode":v["autoMode"],"pinned":v["pinned"]})
                    });
                    assert_eq!(
                        json!(persisted),
                        row["persisted"],
                        "{label} row {index} persisted"
                    );
                    if row["result"].get("oneShot").is_some() || row["result"] == json!({}) {
                        assert_eq!(
                            existing.as_ref().map(|m| (
                                m.ino(),
                                m.mtime(),
                                m.mtime_nsec(),
                                m.len()
                            )),
                            std::fs::metadata(&config_path).ok().as_ref().map(|m| (
                                m.ino(),
                                m.mtime(),
                                m.mtime_nsec(),
                                m.len()
                            )),
                            "{label} row {index} must not write"
                        );
                    }
                }
                "tick" => compare_manual_tick(&mut engine, &cache, row, &label, index).unwrap(),
                other => panic!("unexpected row {other}"),
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn transition_traces_run_through_engine_tick() {
    for (scenario, input) in [
        (
            "transition-immediate.json",
            include_str!("../../../tests/oracle/scenarios/transition-immediate.json"),
        ),
        (
            "transition-loop.json",
            include_str!("../../../tests/oracle/scenarios/transition-loop.json"),
        ),
        (
            "work.json",
            include_str!("../../../tests/oracle/scenarios/work.json"),
        ),
    ] {
        let fixture: Value = serde_json::from_str(input).unwrap();
        let vectors: Value = serde_json::from_str(include_str!("vectors/trace.json")).unwrap();
        let plugin = plugin_path().expect("plugin location requires HOME or an override");
        let actions = gc_engine::frames::actions::load_actions(&plugin).unwrap_or_else(|error| {
            panic!("{error}; set GEMINI_CHAN_PLUGIN_DIR to the plugin 1.2.0 directory")
        });
        let mut tested = 0;
        for trace in vectors["traces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["scenario"] == scenario)
        {
            tested += 1;
            let seed = trace["seed"].as_u64().unwrap();
            let root = std::env::temp_dir().join(format!(
                "gc-companion-{}-{scenario}-{seed}",
                std::process::id()
            ));
            let cache = root.join("cache");
            make_cache(&cache, &actions).unwrap();
            let paths = file_paths(&root);
            let mut engine = Engine::new(EngineOptions { plugin: plugin.clone(), cache: cache.clone(), files: paths.clone(), custom_quotes: None, config_output: None, saved: json!({}), options: json!({"transitionMode":fixture["transitionMode"],"language":"ko","skin":"default","renderer":"halfblock"}), environment: json!({}), now: fixture["events"][0]["at"].as_f64().unwrap(), clock: LocalClock::new(jiff::tz::TimeZone::UTC) }, Mulberry32::new(u32::try_from(seed).unwrap())).unwrap();
            let init: Value =
                serde_json::from_str(trace["ndjson"].as_str().unwrap().lines().next().unwrap())
                    .unwrap();
            assert_eq!(
                engine.rng.calls(),
                init["randomCalls"].as_u64().unwrap(),
                "scenario {scenario} seed {seed} init field randomCalls"
            );
            let rows: Vec<Value> = trace["ndjson"]
                .as_str()
                .unwrap()
                .lines()
                .map(|s| serde_json::from_str(s).unwrap())
                .filter(|v: &Value| v.get("call").is_none())
                .collect();
            let mut index = 0;
            for event in fixture["events"].as_array().unwrap() {
                let now = event["at"].as_f64().unwrap();
                match event["type"].as_str().unwrap() {
                    "hook" => put_hook(&root, &paths.hook, event, now).unwrap(),
                    "tick" => {
                        let before = engine.rng.calls();
                        let output = engine.tick(now, &mut |_, _| false).unwrap();
                        let draws = engine.rng.calls() - before;
                        compare_tick(
                            &output,
                            &cache,
                            &rows[index],
                            draws,
                            (scenario, seed, index),
                        )
                        .unwrap();
                        index += 1;
                    }
                    other => panic!("unexpected event {other}"),
                }
            }
            assert_eq!(index, rows.len());
            if scenario == "transition-immediate.json" {
                let now = fixture["events"].as_array().unwrap().last().unwrap()["at"]
                    .as_f64()
                    .unwrap()
                    + 100.0;
                check_fresh_inputs(&mut engine, &paths, now).unwrap();
                let hook_at = fixture["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|event| event["type"] == "hook")
                    .unwrap()["at"]
                    .as_f64()
                    .unwrap();
                check_expiry(&mut engine, &paths, hook_at).unwrap();
            }
            std::fs::remove_dir_all(root).unwrap();
        }
        assert_eq!(tested, vectors["seeds"].as_array().unwrap().len());
    }
}

#[test]
fn loop_hook_traces_match_pinned_js() {
    let cases: Value = serde_json::from_str(loop_hook_cases::CASES).unwrap();
    let plugin = plugin_path().expect("plugin location requires HOME or an override");
    let actions = gc_engine::frames::actions::load_actions(&plugin).unwrap();
    for case in cases.as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let seed = case["seed"].as_u64().unwrap();
        let root = std::env::temp_dir().join(format!(
            "gc-loop-hooks-{}-{name}-{seed}",
            std::process::id()
        ));
        let cache = root.join("cache");
        make_cache(&cache, &actions).unwrap();
        let paths = file_paths(&root);
        let events = case["events"].as_array().unwrap();
        let now = events[0]["at"].as_f64().unwrap();
        let mut engine = Engine::new(EngineOptions { plugin: plugin.clone(), cache: cache.clone(), files: paths.clone(), custom_quotes: None, config_output: None, saved: json!({}), options: json!({"transitionMode":"loop-end","language":"ko","skin":"default","renderer":"halfblock"}), environment: json!({}), now, clock: LocalClock::new(jiff::tz::TimeZone::UTC) }, Mulberry32::new(u32::try_from(seed).unwrap())).unwrap();
        assert_eq!(
            engine.rng.calls(),
            case["init"].as_u64().unwrap(),
            "{name} seed {seed} init"
        );
        let mut row = 0;
        for event in events {
            let now = event["at"].as_f64().unwrap();
            match event["type"].as_str().unwrap() {
                "hook" => put_hook(&root, &paths.hook, event, now).unwrap(),
                "tick" => {
                    let before = engine.rng.calls();
                    let tick = engine.tick(now, &mut |_, _| false).unwrap();
                    let mut expected = case["rows"][row].clone();
                    let pending = expected["pendingPose"]
                        .as_str()
                        .map_or_else(Vec::new, |pose| {
                            (0..50)
                                .map(|i| format!("cache/{pose}/{i}.png"))
                                .collect::<Vec<_>>()
                        });
                    expected["pendingFramePaths"] = json!(pending);
                    compare_tick(
                        &tick,
                        &cache,
                        &expected,
                        engine.rng.calls() - before,
                        (name, seed, row),
                    )
                    .unwrap();
                    row += 1;
                }
                other => panic!("unexpected event {other}"),
            }
        }
        assert_eq!(row, case["rows"].as_array().unwrap().len());
        std::fs::remove_dir_all(root).unwrap();
    }
}

fn write_custom_quotes(root: &Path, pose: &str, replacement: bool) -> std::io::Result<()> {
    let lines = if replacement {
        ["REPLACED A", "REPLACED B"]
    } else {
        ["CUSTOM A", "CUSTOM B"]
    };
    let path = root.join("custom-quotes.json");
    let tmp = root.join("quotes.new");
    std::fs::write(
        &tmp,
        json!({"languages":{"ko":{"states":{pose:lines}}}}).to_string(),
    )?;
    std::fs::rename(tmp, path)
}
#[test]
fn completion_quote_traces_match_pinned_js() {
    let cases: Value = serde_json::from_str(completion_quote_cases::CASES).unwrap();
    let plugin = plugin_path().unwrap();
    let actions = gc_engine::frames::actions::load_actions(&plugin).unwrap();
    for case in cases.as_array().unwrap() {
        let mode = case["mode"].as_str().unwrap();
        let pose = case["pose"].as_str().unwrap();
        let kind = case["kind"].as_str().unwrap();
        let seed = case["seed"].as_u64().unwrap();
        let name = format!("{mode}-{pose}-{kind}");
        let root = std::env::temp_dir().join(format!(
            "gc-completion-{}-{name}-{seed}",
            std::process::id()
        ));
        let cache = root.join("cache");
        make_cache(&cache, &actions).unwrap();
        let paths = file_paths(&root);
        if kind.starts_with("custom") {
            write_custom_quotes(&root, pose, false).unwrap();
        }
        let now = 1_780_315_200_000.0;
        let mut engine = Engine::new(EngineOptions {
            plugin: plugin.clone(), cache: cache.clone(), files: paths.clone(),
            custom_quotes: kind.starts_with("custom").then(|| root.join("custom-quotes.json")),
            config_output: None,
            saved: if kind == "hidden" { json!({"showBubble":false}) } else { json!({}) },
            options: json!({"transitionMode":mode,"language":"ko","skin":"default","renderer":"halfblock"}),
            environment: json!({}), now, clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        }, Mulberry32::new(u32::try_from(seed).unwrap())).unwrap();
        assert_eq!(
            engine.rng.calls(),
            case["init"].as_u64().unwrap(),
            "{name} seed {seed} init"
        );
        for (row, offset) in [
            0, 100, 4900, 5000, 5100, 10000, 10100, 14900, 15000, 15100, 20000, 20100, 25000,
        ]
        .into_iter()
        .enumerate()
        {
            if offset == 10100 && kind.starts_with("custom") {
                write_custom_quotes(&root, pose, kind == "custom").unwrap();
            }
            if offset == 20100 && kind.starts_with("custom") {
                std::fs::remove_file(root.join("custom-quotes.json")).unwrap();
            }
            if let Some(seq) = [(0, 0), (5100, 1), (15100, 2)]
                .iter()
                .find_map(|(time, seq)| (*time == offset).then_some(seq))
            {
                put_hook(&root, &paths.hook, &json!({"value":{"event":"PreToolUse","state":"coding","eventId":format!("work{seq}"),"turnId":format!("turn{seq}")}}), now+f64::from(offset)).unwrap();
            }
            if let Some(seq) = [(100, 1), (10100, 2), (20100, 3)]
                .iter()
                .find_map(|(time, seq)| (*time == offset).then_some(seq))
            {
                put_hook(&root, &paths.hook, &json!({"value":{"event":"Stop","state":pose,"eventId":format!("stop{seq}"),"until":now+f64::from(offset)+30_000.0}}), now+f64::from(offset)).unwrap();
            }
            let before = engine.rng.calls();
            let tick = engine
                .tick(now + f64::from(offset), &mut |_, _| false)
                .unwrap();
            let mut expected = case["rows"][row].clone();
            let pending = expected["pendingPose"]
                .as_str()
                .map_or_else(Vec::new, |id| {
                    (0..50)
                        .map(|i| format!("cache/{id}/{i}.png"))
                        .collect::<Vec<_>>()
                });
            expected["pendingFramePaths"] = json!(pending);
            compare_tick(
                &tick,
                &cache,
                &expected,
                engine.rng.calls() - before,
                (&name, seed, row),
            )
            .unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn hidden_long_completion_does_not_refresh_pose_bubble() {
    // Pinned JS controller probe: 300 frames at 10 fps, Stop lease 6 seconds.
    let plugin = plugin_path().unwrap();
    let actions = gc_engine::frames::actions::load_actions(&plugin).unwrap();
    let root = std::env::temp_dir().join(format!("gc-hidden-completion-{}", std::process::id()));
    let cache = root.join("cache");
    for action in &actions {
        let dir = cache.join(&action.id);
        std::fs::create_dir_all(&dir).unwrap();
        let frames: Vec<_> = (0..300).map(|i| format!("{i}.png")).collect();
        std::fs::write(
            dir.join(".manifest.json"),
            json!({"version":1,"fps":10,"frames":frames}).to_string(),
        )
        .unwrap();
        for frame in frames {
            std::fs::write(dir.join(frame), []).unwrap();
        }
    }
    let paths = file_paths(&root);
    let now = 1_780_315_200_000.0;
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"Stop","state":"proud","eventId":"stop","until":now+6000.0}}),
        now,
    )
    .unwrap();
    let mut engine = Engine::new(
        EngineOptions {
            plugin,
            cache,
            files: paths,
            custom_quotes: None,
            config_output: None,
            saved: json!({"showBubble":false}),
            options: json!({"transitionMode":"loop-end","language":"ko","skin":"default","renderer":"halfblock"}),
            environment: json!({}),
            now,
            clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        },
        Mulberry32::new(1),
    )
    .unwrap();
    for (offset, frame, draws) in [(0, 0, 10), (100, 1, 0), (18_001, 180, 0)] {
        let before = engine.rng.calls();
        let tick = engine
            .tick(now + f64::from(offset), &mut |_, _| false)
            .unwrap();
        assert_eq!(tick.pose, "proud", "offset {offset}");
        assert_eq!(tick.frame_index, frame, "offset {offset}");
        assert_eq!(tick.bubble, None, "offset {offset}");
        assert_eq!(engine.rng.calls() - before, draws, "offset {offset}");
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn immediate_proud_completion_uses_work_done_quote() {
    // Pinned JS reference: immediate-proud-1-builtin.ndjson in this step's artifacts.
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_mode("proud-red", now, false, "immediate").unwrap();
    put_hook(&root, &paths.hook, &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work0","turnId":"turn0"}}), now).unwrap();
    engine.tick(now, &mut |_, _| false).unwrap();
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"Stop","state":"proud","eventId":"stop1","until":now+30_100.0}}),
        now + 100.0,
    )
    .unwrap();
    let before = engine.rng.calls();
    let tick = engine.tick(now + 100.0, &mut |_, _| false).unwrap();
    assert_eq!(
        tick.bubble,
        Some(json!({"id":"proud","text":"꼼꼼하게 끝낸 작업이라 더 뿌듯해 ✨","style":"burst"}))
    );
    assert_eq!(engine.rng.calls() - before, 13);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn immediate_completion_consumes_receipt_on_loop_and_does_not_replay() {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_mode("completion-loop", now, false, "immediate").unwrap();
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"Stop","state":"done","eventId":"stop","until":now + 20_000.0}}),
        now,
    )
    .unwrap();
    let start = engine.tick(now, &mut |_, _| false).unwrap();
    assert_eq!(start.pose, "done");
    assert_eq!(start.frame_index, 0);
    let crossed = engine.tick(now + 4_300.0, &mut |_, _| false).unwrap();
    assert_eq!(crossed.pose, "done");
    assert_eq!(crossed.frame_index, 1);
    let next = engine.tick(now + 4_301.0, &mut |_, _| false).unwrap();
    assert_ne!(next.pose, "done");
    let later = engine.tick(now + 4_500.0, &mut |_, _| false).unwrap();
    assert_ne!(later.pose, "done");
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn immediate_clip_deadline_matches_js_and_loop_consumes_receipt() {
    // Seed 1 reference: controller-checks/js-immediate-clip-timeout.log.
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_mode("clip-timeout", now, false, "immediate").unwrap();
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"Stop","state":"done","eventId":"stop","until":now + 20_000.0}}),
        now,
    )
    .unwrap();
    assert_eq!(engine.rng.calls(), 27);
    for (offset, pose, frame, draws, text, style) in [
        (
            0.0,
            "done",
            0,
            11,
            "깔끔하게 클리어! 나 제법 잘했지? 🎉✨",
            "speech",
        ),
        (
            12_000.0,
            "done",
            44,
            0,
            "반짝반짝 빛나는 완료 마크 띄웠다냥 ✧🎉",
            "speech",
        ),
        (
            12_001.0,
            "magic",
            0,
            14,
            "반짝이는 문법 가루 뿌리는 중… 예쁘게 돌아가라 ✧",
            "burst",
        ),
    ] {
        let before = engine.rng.calls();
        let tick = engine.tick(now + offset, &mut |_, _| false).unwrap();
        assert_eq!(tick.pose, pose, "offset {offset} pose");
        assert_eq!(tick.frame_index, frame, "offset {offset} frame");
        assert_eq!(
            engine.rng.calls() - before,
            draws,
            "offset {offset} random draws"
        );
        assert_eq!(
            tick.bubble,
            Some(json!({"id":pose,"text":text,"style":style})),
            "offset {offset} bubble"
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn immediate_completion_lease_expiry_releases_to_telemetry() {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) =
        setup_mode("completion-expiry", now, false, "immediate").unwrap();
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"Stop","state":"done","eventId":"stop","until":now + 1_000.0}}),
        now,
    )
    .unwrap();
    std::fs::write(
        &paths.telemetry,
        json!({"updatedAt":now,"agent_state":"working","conversation_id":"conv"}).to_string(),
    )
    .unwrap();
    assert_eq!(engine.tick(now, &mut |_, _| false).unwrap().pose, "done");
    assert_eq!(
        engine.tick(now + 999.0, &mut |_, _| false).unwrap().pose,
        "done"
    );
    let expired = engine.tick(now + 1_000.0, &mut |_, _| false).unwrap();
    assert_ne!(expired.pose, "done");
    assert!(expired.working);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn immediate_error_preempts_clip_and_work_until_strict_expiry() {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_mode("error-priority", now, false, "immediate").unwrap();
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"Stop","state":"done","eventId":"stop","until":now + 20_000.0}}),
        now,
    )
    .unwrap();
    assert_eq!(engine.tick(now, &mut |_, _| false).unwrap().pose, "done");
    put_hook(&root, &paths.hook, &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn","errorUntil":now + 2_000.0}}), now + 100.0).unwrap();
    let error = engine.tick(now + 100.0, &mut |_, _| false).unwrap();
    assert_eq!(error.pose, "error");
    assert!(error.working);
    assert_eq!(
        engine.tick(now + 1_999.0, &mut |_, _| false).unwrap().pose,
        "error"
    );
    let expiry = engine.tick(now + 2_000.0, &mut |_, _| false).unwrap();
    assert_eq!(expiry.pose, "coding");
    assert!(expiry.working);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn immediate_raw_error_without_active_deadline_does_not_override_telemetry() {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_mode("raw-error", now, false, "immediate").unwrap();
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"PostToolUseFailure","state":"error","eventId":"error"}}),
        now,
    )
    .unwrap();
    std::fs::write(
        &paths.telemetry,
        json!({"updatedAt":now,"agent_state":"working","conversation_id":"conv"}).to_string(),
    )
    .unwrap();
    let tick = engine.tick(now, &mut |_, _| false).unwrap();
    assert_ne!(tick.pose, "error");
    assert!(tick.working);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn immediate_new_work_preempts_completion_clip() {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) =
        setup_mode("work-preempts-clip", now, false, "immediate").unwrap();
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"Stop","state":"done","eventId":"stop","until":now + 20_000.0}}),
        now,
    )
    .unwrap();
    assert_eq!(engine.tick(now, &mut |_, _| false).unwrap().pose, "done");
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}}),
        now + 100.0,
    )
    .unwrap();
    let work = engine.tick(now + 100.0, &mut |_, _| false).unwrap();
    assert_eq!(work.pose, "coding");
    assert!(work.working);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn background_start_at_ambient_boundary_matches_js_rng_and_bubble() {
    // Independent reference: controller-checks/js-force-at-boundary.log, seed 1.
    let now = 1_780_315_200_000.0;
    for (offset, draws, bubble) in [
        (15_900.0, 11, "같이 기다리니까 결과 나올 때 더 떨려 💓"),
        (
            16_000.0,
            12,
            "로그 올라오는 속도 꽤 빠르지? 지켜보는 중 👀⚡",
        ),
    ] {
        let (root, _, mut engine) = setup_loop(&format!("force-{offset}"), now, false).unwrap();
        assert_eq!(engine.rng.calls(), 27);
        let initial = engine.tick(now, &mut |_, _| false).unwrap();
        assert_eq!(initial.pose, "idle");
        assert_eq!(engine.rng.calls(), 29);
        let ambient = engine.tick(now + 11_000.0, &mut |_, _| false).unwrap();
        assert_eq!(ambient.pose, "noon_wrist_stretch");
        assert_eq!(engine.rng.calls(), 41);
        let before = engine.rng.calls();
        let result = engine.tick(now + offset, &mut |_, _| true).unwrap();
        assert_eq!(result.pose, "running", "offset {offset}");
        assert_eq!(result.frame_index, 0, "offset {offset}");
        assert_eq!(engine.rng.calls() - before, draws, "offset {offset}");
        assert_eq!(
            result.bubble.as_ref().and_then(|b| b["text"].as_str()),
            Some(bubble),
            "offset {offset}"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
#[test]
fn loop_unstarted_latches_expire_and_dedupe_while_producer_is_active() {
    // lifecycle-probe.mjs, expiry and expiry-hook, seed 1: 200-frame cache.
    let now = 1_780_315_200_000.0;
    for kind in ["error", "done"] {
        let (root, paths, mut engine) =
            setup_loop(&format!("latch-expiry-{kind}"), now, false).unwrap();
        let plugin = plugin_path().unwrap();
        for action in gc_engine::frames::actions::load_actions(&plugin).unwrap() {
            let dir = root.join("cache").join(action.id);
            let frames: Vec<_> = (0..200).map(|i| format!("{i}.png")).collect();
            std::fs::write(
                dir.join(".manifest.json"),
                json!({"version":1,"fps":10,"frames":frames}).to_string(),
            )
            .unwrap();
            for frame in frames.iter().skip(50) {
                std::fs::write(dir.join(frame), []).unwrap();
            }
        }
        put_hook(&root, &paths.hook, &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}}), now).unwrap();
        assert_eq!(engine.tick(now, &mut |_, _| false).unwrap().pose, "coding");
        let value = if kind == "error" {
            json!({"event":"PostToolUseFailure","state":"error","eventId":"failure","errorUntil":now + 30_000.0})
        } else {
            json!({"event":"Stop","state":"done","eventId":"stop","until":now + 30_000.0})
        };
        put_hook(&root, &paths.hook, &json!({"value":value}), now + 100.0).unwrap();
        for (offset, pose, pending, frame, draws) in [
            (100.0, "coding", Some(kind), 1, 0),
            (15_099.0, "coding", Some(kind), 150, 0),
            (15_100.0, "coding", Some("magic"), 150, 4),
            (20_000.0, "coding", Some("magic"), 199, 1),
            (20_100.0, "magic", None, 0, 10),
        ] {
            let before = engine.rng.calls();
            let tick = engine.tick(now + offset, &mut |_, _| false).unwrap();
            assert_eq!(
                (
                    tick.pose.as_str(),
                    tick.pending_pose.as_deref(),
                    tick.frame_index,
                    engine.rng.calls() - before
                ),
                (pose, pending, frame, draws),
                "{kind} offset {offset}"
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn loop_background_onset_interrupts_started_completion_using_peek() {
    // lifecycle-probe.mjs background, seed 1.
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_loop("hook-background", now, false).unwrap();
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"Stop","state":"done","eventId":"stop","until":now + 20_000.0}}),
        now,
    )
    .unwrap();
    assert_eq!(engine.tick(now, &mut |_, _| false).unwrap().pose, "done");
    for (offset, pose, index, draws) in [
        (10.0, "running", 0, 10),
        (110.0, "running", 1, 0),
        (5000.0, "running", 8, 0),
    ] {
        let before = engine.rng.calls();
        let tick = engine.tick(now + offset, &mut |_, _| true).unwrap();
        assert_eq!(
            (
                tick.pose.as_str(),
                tick.frame_index,
                engine.rng.calls() - before
            ),
            (pose, index, draws),
            "offset {offset}"
        );
        assert_eq!(tick.active_work_category, Some(json!("background-tasks")));
        assert!(tick.pending_pose.is_none());
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn loop_short_error_survives_deadline_until_boundary() {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_loop("short-error-red", now, false).unwrap();
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}}),
        now,
    )
    .unwrap();
    assert_eq!(engine.tick(now, &mut |_, _| false).unwrap().pose, "coding");
    put_hook(&root, &paths.hook, &json!({"value":{"event":"PostToolUseFailure","state":"error","errorUntil":now + 3300.0,"eventId":"failure"}}), now + 100.0).unwrap();
    let pending = engine.tick(now + 100.0, &mut |_, _| false).unwrap();
    assert_eq!(pending.pending_pose.as_deref(), Some("error"));
    assert_eq!(
        engine
            .tick(now + 4900.0, &mut |_, _| false)
            .unwrap()
            .pending_pose
            .as_deref(),
        Some("error")
    );
    assert_eq!(
        engine.tick(now + 5000.0, &mut |_, _| false).unwrap().pose,
        "error"
    );
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn loop_first_tick_commits_work_after_delayed_start() {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_loop("first", now, false).unwrap();
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}}),
        now + 1000.0,
    )
    .unwrap();
    let tick = engine.tick(now + 1000.0, &mut |_, _| false).unwrap();
    assert_eq!(tick.pose, "coding");
    assert_eq!(tick.frame_index, 0);
    assert!(tick.pending_pose.is_none());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn loop_pending_target_replaced_without_reloading_unchanged_paths() {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_loop("pending", now, false).unwrap();
    engine.tick(now, &mut |_, _| false).unwrap();
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"first","turnId":"turn"}}),
        now + 100.0,
    )
    .unwrap();
    let first = engine.tick(now + 100.0, &mut |_, _| false).unwrap();
    let repeat = engine.tick(now + 200.0, &mut |_, _| false).unwrap();
    assert_eq!(first.pose, "idle");
    assert_eq!(first.pending_pose.as_deref(), Some("coding"));
    assert!(std::sync::Arc::ptr_eq(
        &first.pending_frame_paths,
        &repeat.pending_frame_paths
    ));
    put_hook(&root, &paths.hook, &json!({"value":{"event":"PreToolUse","state":"searching","eventId":"next","turnId":"turn"}}), now + 300.0).unwrap();
    let replacement = engine.tick(now + 300.0, &mut |_, _| false).unwrap();
    assert_eq!(replacement.pose, "idle");
    assert_eq!(replacement.pending_pose.as_deref(), Some("searching"));
    assert!(
        replacement
            .pending_frame_paths
            .iter()
            .all(|p| p.parent().is_some_and(|p| p.ends_with("searching")))
    );
    assert!(!std::sync::Arc::ptr_eq(
        &first.pending_frame_paths,
        &replacement.pending_frame_paths
    ));
    let committed = engine.tick(now + 5000.0, &mut |_, _| false).unwrap();
    assert_eq!(committed.pose, "searching");
    assert!(committed.pending_pose.is_none());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn loop_single_frame_waits_minimum_boundary() {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_loop("single", now, true).unwrap();
    assert_eq!(
        engine
            .tick(now + 1000.0, &mut |_, _| false)
            .unwrap()
            .frame_count,
        1
    );
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}}),
        now + 1100.0,
    )
    .unwrap();
    let before = engine.tick(now + 1449.0, &mut |_, _| false).unwrap();
    assert_eq!(before.pose, "idle");
    assert_eq!(before.pending_pose.as_deref(), Some("coding"));
    let at = engine.tick(now + 1450.0, &mut |_, _| false).unwrap();
    assert_eq!(at.pose, "coding");
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn loop_expired_work_waits_for_boundary() {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_loop("expiry", now, false).unwrap();
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}}),
        now - 89_900.0,
    )
    .unwrap();
    assert_eq!(engine.tick(now, &mut |_, _| false).unwrap().pose, "coding");
    let expired = engine.tick(now + 100.0, &mut |_, _| false).unwrap();
    assert!(!expired.working);
    assert_eq!(expired.pose, "coding");
    assert!(expired.pending_pose.is_some());
    let committed = engine.tick(now + 5000.0, &mut |_, _| false).unwrap();
    assert_ne!(committed.pose, "coding");
    assert!(committed.pending_pose.is_none());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn loop_background_start_and_new_idle_telemetry_preempt() {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_loop("preempt", now, false).unwrap();
    engine.tick(now, &mut |_, _| false).unwrap();
    let background = engine.tick(now + 100.0, &mut |_, _| true).unwrap();
    assert_eq!(background.pose, "running");
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"PreToolUse","state":"coding","eventId":"work","turnId":"turn"}}),
        now + 200.0,
    )
    .unwrap();
    let pending = engine.tick(now + 200.0, &mut |_, _| false).unwrap();
    assert_eq!(pending.pose, "running");
    assert_eq!(pending.pending_pose.as_deref(), Some("coding"));
    let work = engine.tick(now + 5100.0, &mut |_, _| false).unwrap();
    assert_eq!(work.pose, "coding");
    std::fs::write(
        &paths.telemetry,
        json!({"updatedAt":now + 5200.0,"agent_state":"idle","conversation_id":"conv"}).to_string(),
    )
    .unwrap();
    let cancelled = engine.tick(now + 5200.0, &mut |_, _| false).unwrap();
    assert!(!cancelled.working);
    assert_eq!(cancelled.pose, "idle");
    assert!(cancelled.pending_pose.is_none());
    std::fs::remove_dir_all(root).unwrap();
}

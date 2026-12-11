//! Immediate-mode production tick projection against committed JS traces.
#![cfg(feature = "oracle")]
use gc_engine::{
    clock::LocalClock,
    engine::{
        companion::{Engine, EngineOptions},
        files::EngineFilePaths,
    },
    random::Mulberry32,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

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
fn plugin_path() -> Option<PathBuf> {
    std::env::var_os("GEMINI_CHAN_PLUGIN_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|home| PathBuf::from(home).join(".gemini/config/plugins/gemini-chan"))
        })
}
#[test]
fn immediate_transition_runs_through_engine_tick() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/oracle/scenarios/transition-immediate.json"
    ))
    .unwrap();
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
        .filter(|v| v["scenario"] == "transition-immediate.json")
    {
        tested += 1;
        let seed = trace["seed"].as_u64().unwrap();
        let root = std::env::temp_dir().join(format!("gc-companion-{}-{seed}", std::process::id()));
        let cache = root.join("cache");
        make_cache(&cache, &actions).unwrap();
        let paths = file_paths(&root);
        let mut engine = Engine::new(EngineOptions { plugin: plugin.clone(), cache: cache.clone(), files: paths.clone(), saved: json!({}), options: json!({"transitionMode":fixture["transitionMode"],"language":"ko","skin":"default","renderer":"halfblock"}), environment: json!({}), now: fixture["events"][0]["at"].as_f64().unwrap(), clock: LocalClock::new(jiff::tz::TimeZone::UTC) }, Mulberry32::new(u32::try_from(seed).unwrap())).unwrap();
        let init: Value =
            serde_json::from_str(trace["ndjson"].as_str().unwrap().lines().next().unwrap())
                .unwrap();
        assert_eq!(
            engine.rng.calls(),
            init["randomCalls"].as_u64().unwrap(),
            "scenario transition-immediate.json seed {seed} init field randomCalls"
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
                    let frame = output
                        .frame
                        .as_ref()
                        .map(|p| format!("cache/{}", p.strip_prefix(&cache).unwrap().display()));
                    let expected = &rows[index];
                    assert_eq!(
                        output.at,
                        expected["at"].as_f64().unwrap(),
                        "scenario transition-immediate.json seed {seed} row {index} field at"
                    );
                    for (key, actual) in [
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
                            "scenario transition-immediate.json seed {seed} row {index} field {key}"
                        );
                    }
                    index += 1;
                }
                other => panic!("unexpected event {other}"),
            }
        }
        assert_eq!(index, rows.len());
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
        std::fs::remove_dir_all(root).unwrap();
    }
    assert_eq!(tested, vectors["seeds"].as_array().unwrap().len());
}

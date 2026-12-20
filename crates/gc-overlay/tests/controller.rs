//! Headless tests for the in-process overlay bridge.
use gc_engine::{
    clock::LocalClock,
    engine::{companion::EngineOptions, files::EngineFilePaths, paths::CompanionPaths},
    random::Mulberry32,
    sources::PresenceSource,
};
use gc_overlay::{
    controller::{Command, Controller, HqExtract, TickChange},
    monitor::MonitorInfo,
    sprite::{PREFETCH_LIMIT, RenderCache, Sprite},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    error::Error,
    fs,
    path::{Path, PathBuf},
};

const ACTIONS_JSON: &str = include_str!("../../gc-frames/tests/vectors/actions.json");
const PAJAMAS_PACK_JSON: &str = r#"{
  "schemaVersion": 1,
  "kind": "skin",
  "id": "pajamas",
  "name": {
    "en": "Starlight Pajamas",
    "zh": "星月睡衣",
    "zh-TW": "星月睡衣",
    "ja": "星月パジャマ"
  },
  "priority": 10,
  "autoTrigger": {
    "routineSlots": ["late_night"],
    "festivals": []
  },
  "actions": {
    "idle": { "video": "idle.webm" },
    "sleeping": { "video": "sleeping.webm" }
  }
}"#;

fn tiny_png() -> Result<Vec<u8>, Box<dyn Error>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&[255_u8; 16])?;
    drop(writer);
    Ok(bytes)
}

struct FixturePlugin {
    _root: tempfile::TempDir,
    dir: PathBuf,
}

impl FixturePlugin {
    fn new() -> Result<Self, Box<dyn Error>> {
        let root = tempfile::tempdir()?;
        let dir = fs::canonicalize(root.path())?.join("plugin");
        let sidecar = dir.join("sidecars/gemini_chan");
        let states = dir.join("assets/states");
        let pajamas = dir.join("assets/skins/pajamas");
        fs::create_dir_all(&sidecar)?;
        fs::create_dir_all(&states)?;
        fs::create_dir_all(&pajamas)?;

        fs::write(sidecar.join("actions.json"), ACTIONS_JSON)?;

        let png_bytes = tiny_png()?;
        fs::write(dir.join("assets/logo.png"), &png_bytes)?;

        let actions: Vec<Value> = serde_json::from_str(ACTIONS_JSON)?;
        let mut frames = BTreeSet::new();
        for action in &actions {
            if let Some(list) = action.get("frames").and_then(Value::as_array) {
                for entry in list {
                    if let Some(name) = entry.as_str() {
                        frames.insert(name.to_owned());
                    }
                }
            }
        }
        for name in frames {
            fs::write(states.join(name), &png_bytes)?;
        }

        fs::write(pajamas.join("pack.json"), PAJAMAS_PACK_JSON)?;
        fs::write(pajamas.join("idle.webm"), b"webm")?;
        fs::write(pajamas.join("sleeping.webm"), b"webm")?;

        Ok(Self { _root: root, dir })
    }

    fn path(&self) -> &Path {
        &self.dir
    }
}

type TestResult = Result<(), Box<dyn Error>>;
fn make_controller(
    plugin_dir: &Path,
    dir: &Path,
    overrides: &Value,
) -> Result<Controller<Mulberry32>, Box<dyn Error>> {
    make_saved_controller(plugin_dir, dir, overrides, json!({}))
}

fn make_saved_controller(
    plugin_dir: &Path,
    dir: &Path,
    overrides: &Value,
    saved: Value,
) -> Result<Controller<Mulberry32>, Box<dyn Error>> {
    make_output_controller(plugin_dir, dir, overrides, saved, None)
}

fn make_output_controller(
    plugin_dir: &Path,
    dir: &Path,
    overrides: &Value,
    saved: Value,
    config_output: Option<PathBuf>,
) -> Result<Controller<Mulberry32>, Box<dyn Error>> {
    let paths = CompanionPaths::new(plugin_dir.to_owned(), dir.to_owned(), dir.join("frames"));
    let files = EngineFilePaths {
        hook: paths.hook_state_path.clone(),
        active_conversation: dir.join("active-conversation.json"),
        telemetry: paths.telemetry_path.clone(),
        quota_snapshot: Some(paths.quota_snapshot_path.clone()),
        hint: paths.hook_hint_path.clone(),
    };
    let input = EngineOptions {
        plugin: paths.plugin_dir.clone(),
        cache: paths.frame_cache_dir.clone(),
        files,
        custom_quotes: None,
        config_output,
        saved,
        options: json!({"skin":"default","language":"en"}),
        environment: json!({}),
        now: 1_780_315_200_000.0,
        clock: LocalClock::new(jiff::tz::TimeZone::UTC),
    };
    Controller::new(input, Mulberry32::new(1), paths, overrides, None)
}
/// A controller that writes its companion settings to `output`.
fn make_persisting_controller(
    plugin_dir: &Path,
    dir: &Path,
    output: &Path,
) -> Result<Controller<Mulberry32>, Box<dyn Error>> {
    make_output_controller(
        plugin_dir,
        dir,
        &json!({}),
        json!({}),
        Some(output.to_owned()),
    )
}
fn send(controller: &mut Controller<Mulberry32>, value: &Value) -> Result<Value, Box<dyn Error>> {
    let command = Command::from_json(value).ok_or("invalid command")?;
    Ok(controller
        .handle(command, 1_780_315_200_000.0)?
        .ok_or("missing snapshot")?
        .value)
}
#[test]
fn command_guards_match_bridge_inputs() {
    for raw in [
        json!({"type":"action","name":"not-real"}),
        json!({"type":"set_language","language":"fr"}),
        json!({"type":"set_toy","kind":"mouse"}),
        json!({"type":"set_visibility","mode":"bad"}),
        json!({"type":"select_pose","poseId":3}),
    ] {
        assert!(Command::from_json(&raw).is_none());
    }
    assert_eq!(
        Command::from_json(&json!({"type":"select_pose"})),
        Some(Command::SelectPose(None))
    );
    assert_eq!(
        Command::from_json(&json!({"type":"cycle_quota_pool","delta":-1})),
        Some(Command::CycleQuotaPool(-1))
    );
    assert_eq!(
        Command::from_json(&json!({"type":"cycle_quota_pool","delta":"-1"})),
        Some(Command::CycleQuotaPool(1))
    );
}
struct Present;
impl PresenceSource for Present {
    fn is_present(&mut self, _now: f64, _hook: Option<&Value>, _telemetry: Option<&Value>) -> bool {
        true
    }
}

#[test]
fn injected_presence_controls_visibility() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    let mut controller = make_controller(plugin.path(), dir.path(), &json!({}))?;
    controller.engine_mut().set_presence_source(Present);
    let initial = controller
        .tick(1_780_315_200_000.0)?
        .ok_or("missing snapshot")?;
    assert_eq!(initial.value["antigravityRunning"], true);
    assert_eq!(initial.value["characterVisible"], true);
    assert_eq!(
        send(
            &mut controller,
            &json!({"type":"set_visibility","mode":"hide"})
        )?["characterVisible"],
        false
    );
    controller.shutdown();
    Ok(())
}

#[test]
fn language_and_player_name_overrides_take_precedence() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    let mut controller = make_controller(
        plugin.path(),
        dir.path(),
        &json!({"language":"ja","playerName":"Nari"}),
    )?;
    let snapshot = controller
        .tick(1_780_315_200_000.0)?
        .ok_or("missing snapshot")?;
    assert_eq!(snapshot.value["config"]["language"], "ja");
    assert_eq!(snapshot.value["config"]["playerName"], "Nari");
    controller.shutdown();
    Ok(())
}

#[test]
fn config_visibility_localization_and_lifecycle() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("overlay-config.json"),
        r#"{"showCtx":false,"futureSetting":"preserved"}"#,
    )?;
    let mut controller = make_controller(
        plugin.path(),
        dir.path(),
        &json!({"size":160,"alwaysShow":true,"ctxPos":{"marginX":77,"marginY":88}}),
    )?;
    let first = controller
        .tick(1_780_315_200_000.0)?
        .ok_or("missing initial")?;
    assert!(first.changed);
    assert_eq!(first.value["overlayConfig"]["ctxRingDisplay"], "hidden");
    assert_eq!(first.value["characterVisible"], true);
    // 54 legacy labels, the 7 frame-quality ones, the 12 weekly-quota ones, 4 for the
    // API estimate, 3 for the character menu and 3 for the monitor menu.
    assert_eq!(first.value["labels"].as_object().ok_or("labels")?.len(), 83);
    let expected_logo = plugin.path().join("assets/logo.png");
    assert_eq!(first.value["logoPath"], json!(expected_logo));
    let next = controller
        .tick(1_780_315_200_000.0)?
        .ok_or("missing tick")?;
    assert!(!next.changed);
    let hide = send(
        &mut controller,
        &json!({"type":"set_visibility","mode":"hide"}),
    )?;
    assert_eq!(hide["characterVisible"], false);
    let show = send(
        &mut controller,
        &json!({"type":"set_visibility","mode":"show"}),
    )?;
    assert_eq!(show["characterVisible"], true);
    let pet = send(&mut controller, &json!({"type":"action","name":"pet"}))?;
    assert_eq!(pet["config"]["petCount"], 1.0);
    let patched = send(
        &mut controller,
        &json!({"type":"set_config","patch":{"size":80,"ctxRingDisplay":"click","marginY":-12,"shadow":"strong"}}),
    )?;
    assert_eq!(patched["overlayConfig"]["size"], 120.0);
    assert_eq!(patched["overlayConfig"]["ctxRingDisplay"], "click");
    let changed = send(
        &mut controller,
        &json!({"type":"set_config","patch":{"showCtx":true}}),
    )?;
    assert_eq!(changed["overlayConfig"]["ctxRingDisplay"], "click");
    let reset = send(&mut controller, &json!({"type":"reset_positions"}))?;
    assert_eq!(reset["overlayConfig"]["ctxPos"], Value::Null);
    assert_eq!(reset["overlayConfig"]["marginY"], 24);
    let saved: Value = serde_json::from_slice(&fs::read(dir.path().join("overlay-config.json"))?)?;
    assert_eq!(saved["futureSetting"], "preserved");
    for lang in ["ko", "en", "ja", "zh", "zh-TW"] {
        let snap = send(
            &mut controller,
            &json!({"type":"set_language","language":lang}),
        )?;
        assert_eq!(snap["config"]["language"], lang);
        assert_ne!(
            snap["labels"]["ringDisplay.click"],
            "overlay.ringDisplay.click"
        );
    }
    assert!(
        controller
            .handle(Command::Quit, 1_780_315_200_000.0)?
            .is_none()
    );
    controller.shutdown();
    assert!(controller.tick(1_780_315_200_000.0)?.is_none());
    Ok(())
}

#[test]
fn grab_drop_and_docking_commands_update_engine() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    let mut controller = make_controller(plugin.path(), dir.path(), &json!({"alwaysShow":true}))?;
    controller.tick(1_780_315_200_000.0)?;
    let grabbed = send(&mut controller, &json!({"type":"grab_start"}))?;
    assert_eq!(grabbed["pose"], "dangling");
    let dropped = send(&mut controller, &json!({"type":"grab_end"}))?;
    assert_eq!(dropped["pose"], "pout_turn");
    let snap = send(
        &mut controller,
        &json!({"type":"set_config", "patch":{"marginX":-30,"shadow":"strong"}}),
    )?;
    assert_eq!(snap["overlayConfig"]["marginX"], -30.0);
    assert_eq!(snap["overlayConfig"]["shadow"], "strong");
    send(
        &mut controller,
        &json!({"type":"set_edge_docked","docked":true}),
    )?;
    send(
        &mut controller,
        &json!({"type":"set_edge_docked","docked":false}),
    )?;
    assert!(Command::from_json(&json!({"type":"set_edge_docked","docked":"yes"})).is_none());
    controller.shutdown();
    Ok(())
}

/// Labels added with the frame-quality setting; the legacy bridge never had them.
const FRAME_QUALITY_LABELS: [&str; 7] = [
    "frameQuality",
    "frameQuality.standard",
    "frameQuality.hq",
    "frameQuality.extracting",
    "frameQuality.started",
    "frameQuality.completed",
    "frameQuality.failed",
];

/// Check the frame-quality additions of one live case: standard frames, an idle
/// extraction, every label, and the submenu with standard checked.
fn assert_frame_quality_defaults(snapshot: &Value, menus: [&Value; 2], index: usize) -> TestResult {
    assert_eq!(
        snapshot["overlayConfig"]["frameQuality"], "standard",
        "case {index}"
    );
    assert_eq!(
        snapshot["hqExtract"],
        json!({"status":"idle"}),
        "case {index}"
    );
    for key in FRAME_QUALITY_LABELS {
        assert!(
            snapshot["labels"][key]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
            "label {key} in case {index}"
        );
    }
    for menu in menus {
        let quality = menu
            .as_array()
            .and_then(|items| items.iter().find(|item| item["id"] == "frameQuality"))
            .ok_or_else(|| format!("frameQuality submenu in case {index}"))?;
        let checked: Vec<_> = quality["children"]
            .as_array()
            .ok_or("children")?
            .iter()
            .map(|child| (child["id"].clone(), child["checked"].clone()))
            .collect();
        assert_eq!(
            checked,
            [
                (json!("frameQuality.standard"), json!(true)),
                (json!("frameQuality.hq"), json!(false))
            ],
            "case {index}"
        );
    }
    Ok(())
}

/// Remove the frame-quality additions, leaving what the legacy bridge emitted.
fn strip_frame_quality(snapshot: &mut Value, saved: &mut Value, menus: [&mut Value; 2]) {
    for config in [&mut snapshot["overlayConfig"], saved] {
        if let Some(config) = config.as_object_mut() {
            config.remove("frameQuality");
        }
    }
    if let Some(snapshot) = snapshot.as_object_mut() {
        snapshot.remove("hqExtract");
    }
    if let Some(labels) = snapshot["labels"].as_object_mut() {
        for key in FRAME_QUALITY_LABELS {
            labels.remove(key);
        }
    }
    for menu in menus {
        if let Some(items) = menu.as_array_mut() {
            items.retain(|item| item["id"] != "frameQuality");
        }
    }
}

/// Labels added with the monitor setting; the legacy bridge never had them.
const MONITOR_LABELS: [&str; 3] = ["monitor", "monitorAuto", "monitorDisconnected"];

/// Check the monitor additions of one live case: automatic placement, no outputs, every
/// label, and a submenu holding only the checked automatic entry.
fn assert_monitor_defaults(snapshot: &Value, menus: [&Value; 2], index: usize) -> TestResult {
    assert_eq!(
        snapshot["overlayConfig"]["monitor"],
        Value::Null,
        "case {index}"
    );
    assert_eq!(snapshot["monitors"], json!([]), "case {index}");
    for key in MONITOR_LABELS {
        assert!(
            snapshot["labels"][key]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
            "label {key} in case {index}"
        );
    }
    for menu in menus {
        let monitor = menu
            .as_array()
            .and_then(|items| items.iter().find(|item| item["id"] == "monitor"))
            .ok_or_else(|| format!("monitor submenu in case {index}"))?;
        let checked: Vec<_> = monitor["children"]
            .as_array()
            .ok_or("children")?
            .iter()
            .map(|child| (child["id"].clone(), child["checked"].clone()))
            .collect();
        assert_eq!(
            checked,
            [(json!("monitor.auto"), json!(true))],
            "case {index}"
        );
    }
    Ok(())
}

/// Remove the monitor additions, leaving what the legacy bridge emitted.
fn strip_monitor(snapshot: &mut Value, saved: &mut Value, menus: [&mut Value; 2]) {
    for config in [&mut snapshot["overlayConfig"], saved] {
        if let Some(config) = config.as_object_mut() {
            config.remove("monitor");
        }
    }
    if let Some(snapshot) = snapshot.as_object_mut() {
        snapshot.remove("monitors");
    }
    if let Some(labels) = snapshot["labels"].as_object_mut() {
        for key in MONITOR_LABELS {
            labels.remove(key);
        }
    }
    for menu in menus {
        if let Some(items) = menu.as_array_mut() {
            items.retain(|item| item["id"] != "monitor");
        }
    }
}

const WEEKLY_CONFIG: [&str; 3] = [
    "weeklyQuotaSegmentMode",
    "weeklyQuotaDays",
    "weeklyQuotaSegments",
];

/// Assert the default weekly settings, then remove the additions the legacy bridge lacks.
fn strip_weekly_quota(snapshot: &mut Value, menus: [&mut Value; 2], index: usize) {
    if let Some(config) = snapshot["config"].as_object_mut() {
        let values: Vec<_> = WEEKLY_CONFIG
            .iter()
            .filter_map(|key| config.remove(*key))
            .collect();
        assert_eq!(
            values,
            [json!("schedule"), json!([1, 2, 3, 4, 5, 6, 0]), json!(7)],
            "case {index}"
        );
    }
    if let Some(labels) = snapshot["labels"].as_object_mut() {
        let before = labels.len();
        labels.retain(|key, _| !key.starts_with("weeklyQuota") && !key.starts_with("weekday."));
        assert_eq!(before - labels.len(), 12, "case {index}");
    }
    for menu in menus {
        if let Some(items) = menu.as_array_mut() {
            let before = items.len();
            items.retain(|item| item["id"] != "weeklyQuota");
            assert_eq!(before - items.len(), 1, "case {index}");
        }
    }
}

/// Assert the default API estimate, then remove the additions the legacy bridge lacks.
fn strip_api_value(snapshot: &mut Value, menus: [&mut Value; 2], index: usize) {
    let api = snapshot
        .as_object_mut()
        .and_then(|s| s.remove("apiValue"))
        .unwrap_or_default();
    assert_eq!(
        (&api["provider"], &api["period"]),
        (&json!("auto"), &json!("weekly")),
        "case {index}"
    );
    if let Some(labels) = snapshot["labels"].as_object_mut() {
        let before = labels.len();
        labels.retain(|key, _| !key.starts_with("api"));
        assert_eq!(before - labels.len(), 4, "case {index}");
    }
    for menu in menus {
        if let Some(items) = menu.as_array_mut() {
            let before = items.len();
            items.retain(|item| item["id"] != "apiValue");
            assert_eq!(before - items.len(), 1, "case {index}");
        }
    }
}

/// Assert the default character, then remove the additions the legacy bridge lacks.
fn strip_character(snapshot: &mut Value, menus: [&mut Value; 2], index: usize) {
    let character = snapshot.as_object_mut().and_then(|s| s.remove("character"));
    assert_eq!(
        character,
        Some(json!({"id":"gemini","mode":"auto","name":"Gemini-chan","duet":null})),
        "case {index}"
    );
    if let Some(labels) = snapshot["labels"].as_object_mut() {
        for key in ["characterSelect", "characterAuto", "hideClaude"] {
            assert!(labels.remove(key).is_some(), "label {key} in case {index}");
        }
    }
    for menu in menus {
        if let Some(items) = menu.as_array_mut() {
            let before = items.len();
            items.retain(|item| item["id"] != "characterSelect");
            assert_eq!(before - items.len(), 1, "case {index}");
        }
    }
}

#[test]
fn real_bridge_snapshot_and_menus_match() -> TestResult {
    let cases: Vec<Value> = serde_json::from_str(include_str!("vectors/real.json"))?;
    assert!(cases.len() >= 90);
    let plugin = FixturePlugin::new()?;
    for (index, case) in cases.iter().enumerate() {
        let dir = tempfile::tempdir()?;
        fs::write(
            dir.path().join("overlay-config.json"),
            r#"{"showCtx":false,"showQuota":true,"futureSetting":"preserved"}"#,
        )?;
        let mut controller = make_controller(
            plugin.path(),
            dir.path(),
            &json!({"size":160,"alwaysShow":true,"ctxPos":{"marginX":77,"marginY":88}}),
        )?;
        controller.tick(1_780_315_200_000.0)?;
        let mut snapshot = Value::Null;
        for command in case["commands"].as_array().ok_or("commands")? {
            snapshot = send(&mut controller, command)?;
        }
        let mut saved: Value =
            serde_json::from_slice(&fs::read(dir.path().join("overlay-config.json"))?)?;
        let tray = gc_overlay::menu::build_tray_menu_spec(&snapshot);
        assert!(
            tray.iter()
                .all(|entry| entry.children.iter().all(|child| child.children.is_empty()))
        );
        let mut menu = serde_json::to_value(gc_overlay::menu::build_menu_spec(&snapshot))?;
        let mut tray = serde_json::to_value(tray)?;
        assert_frame_quality_defaults(&snapshot, [&menu, &tray], index)?;
        // The legacy vectors stay untouched; compare only what the legacy bridge emitted.
        assert_monitor_defaults(&snapshot, [&menu, &tray], index)?;
        strip_frame_quality(&mut snapshot, &mut saved, [&mut menu, &mut tray]);
        strip_monitor(&mut snapshot, &mut saved, [&mut menu, &mut tray]);
        strip_weekly_quota(&mut snapshot, [&mut menu, &mut tray], index);
        strip_api_value(&mut snapshot, [&mut menu, &mut tray], index);
        strip_character(&mut snapshot, [&mut menu, &mut tray], index);
        assert_eq!(
            gc_core::json::to_js_string(&saved),
            gc_core::json::to_js_string(&case["saved"]),
            "saved case {index}"
        );
        let pools: Vec<Value> = snapshot["quota"]["pools"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| json!({"id":p["id"],"label":p["label"]}))
            .collect();
        let subset = json!({"labels":snapshot["labels"],"actions":snapshot["actions"],"availableSkins":snapshot["availableSkins"],"config":snapshot["config"],"overlayConfig":snapshot["overlayConfig"],"characterVisible":snapshot["characterVisible"],"toy":{"kind":snapshot["toy"]["kind"]},"quota":{"selection":snapshot["quota"]["selection"],"pools":pools},"logoPath":"$PLUGIN/assets/logo.png"});
        assert_eq!(
            gc_core::json::to_js_string(&subset),
            gc_core::json::to_js_string(&case["snapshotSubset"]),
            "snapshot case {index}"
        );
        assert_eq!(menu, case["menu"], "menu case {index}");
        assert_eq!(tray, case["tray"], "tray case {index}");
        controller.shutdown();
    }
    Ok(())
}

#[test]
fn pending_frames_come_from_the_engine_and_feed_the_prefetcher() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    // Loop-end transitions queue the next pose until the current clip ends.
    let mut controller = make_saved_controller(
        plugin.path(),
        dir.path(),
        &json!({}),
        json!({"transitionMode":"loop-end"}),
    )?;
    controller.engine_mut().set_presence_source(Present);
    assert_eq!(controller.pending_frame_paths().len(), 0);
    let mut now = 1_780_315_200_000.0;
    for _ in 0..20_000 {
        controller.tick(now)?;
        if !controller.pending_frame_paths().is_empty() {
            break;
        }
        now += 100.0;
    }
    let paths = controller.pending_frame_paths().to_vec();
    assert!(!paths.is_empty(), "no transition was queued");
    let snapshot = controller.snapshot().ok_or("missing snapshot")?;
    assert!(snapshot.get("pendingFramePaths").is_none());
    let mut cache = RenderCache::new();
    cache.prefetch(&paths, |path| Sprite::load(path).ok());
    assert_eq!(cache.prefetched(), paths.len().min(PREFETCH_LIMIT));
    Ok(())
}

#[test]
fn quota_cycling_persists_and_popping_clears_the_bubble() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    let output = dir.path().join("tui-config.json");
    let mut controller = make_persisting_controller(plugin.path(), dir.path(), &output)?;
    controller.tick(1_780_315_200_000.0)?;
    let saved = || -> Result<Value, Box<dyn Error>> {
        Ok(serde_json::from_slice::<Value>(&fs::read(&output)?)?["quotaSelection"].clone())
    };
    send(
        &mut controller,
        &json!({"type":"set_quota_pool","poolId":"gemini:weekly"}),
    )?;
    assert_eq!(saved()?, "gemini:weekly");
    let next = send(
        &mut controller,
        &json!({"type":"cycle_quota_pool","delta":1}),
    )?;
    assert_eq!(saved()?, "gemini:5h");
    assert_eq!(next["quota"]["selection"], "gemini:5h");
    send(
        &mut controller,
        &json!({"type":"cycle_quota_pool","delta":-1}),
    )?;
    assert_eq!(saved()?, "gemini:weekly");
    let petted = send(&mut controller, &json!({"type":"action","name":"pet"}))?;
    assert!(!petted["bubble"].is_null());
    let popped = send(&mut controller, &json!({"type":"pop_bubble"}))?;
    assert!(popped["bubble"].is_null(), "{}", popped["bubble"]);
    controller.shutdown();
    Ok(())
}

#[test]
fn in_place_ticks_match_copying_ticks() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let (first, second) = (tempfile::tempdir()?, tempfile::tempdir()?);
    let saved = json!({"transitionMode":"loop-end"});
    let mut copying =
        make_saved_controller(plugin.path(), first.path(), &json!({}), saved.clone())?;
    let mut in_place = make_saved_controller(plugin.path(), second.path(), &json!({}), saved)?;
    for controller in [&mut copying, &mut in_place] {
        controller.engine_mut().set_presence_source(Present);
    }
    let mut now = 1_780_315_200_000.0;
    let mut frames = 0;
    let mut previous = Value::Null;
    for step in 0..3000 {
        if step == 1000 {
            for controller in [&mut copying, &mut in_place] {
                send(
                    controller,
                    &json!({"type":"set_config","patch":{"shadow":"strong"}}),
                )?;
            }
        }
        let emission = copying.tick(now)?.ok_or("emission")?;
        let change = in_place.tick_in_place(now)?.ok_or("change")?;
        let value = in_place.snapshot().ok_or("snapshot")?;
        assert_eq!(&emission.value, value, "step {step}");
        assert_eq!(
            emission.changed,
            change != TickChange::Unchanged,
            "step {step}"
        );
        if change == TickChange::FrameOnly {
            frames += 1;
            let mut without = value.clone();
            without["framePath"] = previous["framePath"].clone();
            assert_eq!(without, previous, "step {step}");
        }
        previous = value.clone();
        now += 41.0;
    }
    assert!(frames > 100, "{frames} frame-only ticks");
    if let Some(value) = in_place.snapshot() {
        assert_eq!(value["overlayConfig"]["shadow"], "strong");
    }
    Ok(())
}

#[test]
fn frame_quality_comes_from_saved_settings_or_the_session() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    let controller = make_controller(plugin.path(), dir.path(), &json!({}))?;
    assert_eq!(controller.frame_quality(), ("standard".to_owned(), false));
    fs::write(
        dir.path().join("overlay-config.json"),
        r#"{"frameQuality":"hq"}"#,
    )?;
    let controller = make_controller(plugin.path(), dir.path(), &json!({}))?;
    assert_eq!(controller.frame_quality(), ("hq".to_owned(), false));
    let controller = make_controller(
        plugin.path(),
        dir.path(),
        &json!({"frameQuality":"standard"}),
    )?;
    assert_eq!(controller.frame_quality(), ("standard".to_owned(), true));
    Ok(())
}

#[test]
fn failed_extraction_reverts_saved_hq_but_never_writes_a_session_override() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("overlay-config.json");
    // `--quality hq` over a saved standard: the file stays as it was.
    fs::write(&config, r#"{"frameQuality":"standard","futureSetting":1}"#)?;
    let mut controller = make_controller(plugin.path(), dir.path(), &json!({"frameQuality":"hq"}))?;
    assert_eq!(controller.frame_quality(), ("hq".to_owned(), true));
    controller.revert_frame_quality()?;
    assert_eq!(controller.frame_quality().0, "standard");
    assert_eq!(
        fs::read_to_string(&config)?,
        r#"{"frameQuality":"standard","futureSetting":1}"#
    );
    // `--quality hq` over a saved hq: still untouched, yet standard for this session.
    fs::write(&config, r#"{"frameQuality":"hq"}"#)?;
    let mut controller = make_controller(plugin.path(), dir.path(), &json!({"frameQuality":"hq"}))?;
    controller.revert_frame_quality()?;
    assert_eq!(controller.frame_quality().0, "standard");
    assert_eq!(fs::read_to_string(&config)?, r#"{"frameQuality":"hq"}"#);
    let snap = controller
        .tick(1_780_315_200_000.0)?
        .ok_or("snapshot")?
        .value;
    assert_eq!(snap["overlayConfig"]["frameQuality"], "standard");
    // A saved hq is saved as standard, so the next launch does not retry.
    let mut controller = make_controller(plugin.path(), dir.path(), &json!({}))?;
    controller.revert_frame_quality()?;
    let saved: Value = serde_json::from_str(&fs::read_to_string(&config)?)?;
    assert_eq!(saved["frameQuality"], "standard");
    Ok(())
}

#[test]
fn extraction_progress_is_emitted_and_rebuilds_the_snapshot() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    let mut controller = make_controller(plugin.path(), dir.path(), &json!({}))?;
    let now = 1_780_315_200_000.0;
    let first = controller.tick(now)?.ok_or("snapshot")?.value;
    assert_eq!(first["hqExtract"], json!({"status":"idle"}));
    assert_eq!(controller.tick_in_place(now)?, Some(TickChange::Unchanged));
    controller.set_hq_extract(HqExtract::Extracting { done: 2, total: 37 });
    assert_eq!(controller.tick_in_place(now)?, Some(TickChange::Full));
    assert_eq!(
        controller.snapshot().ok_or("snapshot")?["hqExtract"],
        json!({"status":"extracting","done":2,"total":37})
    );
    assert_eq!(controller.tick_in_place(now)?, Some(TickChange::Unchanged));
    controller.set_hq_extract(HqExtract::Idle);
    assert_eq!(controller.tick_in_place(now)?, Some(TickChange::Full));
    assert_eq!(controller.hq_extract(), HqExtract::Idle);
    Ok(())
}

fn monitor_info(name: &str, size: Option<(i32, i32)>) -> MonitorInfo {
    MonitorInfo {
        name: name.to_owned(),
        description: None,
        make: None,
        model: None,
        logical_position: Some((0, 0)),
        logical_size: size,
        scale_factor: 1,
    }
}

#[test]
fn monitor_list_changes_rebuild_the_snapshot() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    let mut controller = make_controller(plugin.path(), dir.path(), &json!({}))?;
    let now = 1_780_315_200_000.0;
    let first = controller.tick(now)?.ok_or("snapshot")?.value;
    assert_eq!(first["monitors"], json!([]));
    assert_eq!(controller.tick_in_place(now)?, Some(TickChange::Unchanged));
    assert!(!controller.set_monitors(Vec::new()));
    assert_eq!(controller.tick_in_place(now)?, Some(TickChange::Unchanged));
    let outputs = vec![
        monitor_info("DP-1", Some((2560, 1440))),
        monitor_info("eDP-1", None),
    ];
    assert!(controller.set_monitors(outputs.clone()));
    assert!(!controller.set_monitors(outputs.clone()));
    assert_eq!(controller.monitors(), outputs.as_slice());
    assert_eq!(controller.tick_in_place(now)?, Some(TickChange::Full));
    let snapshot = controller.snapshot().ok_or("snapshot")?;
    assert_eq!(snapshot["monitors"][0]["name"], "DP-1");
    assert_eq!(snapshot["monitors"][0]["logicalSize"], json!([2560, 1440]));
    assert_eq!(snapshot["monitors"][1]["logicalSize"], Value::Null);
    assert_eq!(controller.tick_in_place(now)?, Some(TickChange::Unchanged));
    assert!(controller.set_monitors(vec![monitor_info("eDP-1", None)]));
    assert_eq!(controller.tick_in_place(now)?, Some(TickChange::Full));
    assert!(controller.set_monitors(Vec::new()));
    assert_eq!(controller.tick_in_place(now)?, Some(TickChange::Full));
    assert_eq!(
        controller.snapshot().ok_or("snapshot")?["monitors"],
        json!([])
    );
    Ok(())
}

#[test]
fn monitor_setting_is_normalized_persisted_and_survives_position_reset() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    let mut controller = make_controller(plugin.path(), dir.path(), &json!({}))?;
    controller.tick(1_780_315_200_000.0)?;
    let saved = || -> Result<Value, Box<dyn Error>> {
        Ok(serde_json::from_slice(&fs::read(
            dir.path().join("overlay-config.json"),
        )?)?)
    };
    let set = |controller: &mut Controller<Mulberry32>, monitor: Value| {
        send(
            controller,
            &json!({"type":"set_config","patch":{"monitor":monitor}}),
        )
    };
    let snapshot = set(&mut controller, json!("  DP-1 "))?;
    assert_eq!(snapshot["overlayConfig"]["monitor"], "DP-1");
    assert_eq!(saved()?["monitor"], "DP-1");
    let snapshot = send(&mut controller, &json!({"type":"reset_positions"}))?;
    assert_eq!(snapshot["overlayConfig"]["monitor"], "DP-1");
    assert_eq!(saved()?["monitor"], "DP-1");
    // Invalid values are ignored and keep the current choice.
    let snapshot = set(&mut controller, json!(7))?;
    assert_eq!(snapshot["overlayConfig"]["monitor"], "DP-1");
    let snapshot = set(&mut controller, json!("auto"))?;
    assert_eq!(snapshot["overlayConfig"]["monitor"], Value::Null);
    assert_eq!(saved()?["monitor"], Value::Null);
    Ok(())
}

#[test]
fn frame_cache_switch_and_status_bubble_reach_the_snapshot() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    let actions: Vec<Value> = serde_json::from_str(ACTIONS_JSON)?;
    let hq = dir.path().join("frames-hq");
    for id in actions.iter().filter_map(|action| action["id"].as_str()) {
        let action = hq.join(id);
        fs::create_dir_all(&action)?;
        fs::write(action.join("001.png"), tiny_png()?)?;
        fs::write(
            action.join(".manifest.json"),
            json!({"version":2,"fps":24,"width":560,"height":360,"frames":["001.png"]}).to_string(),
        )?;
    }
    let mut controller = make_controller(plugin.path(), dir.path(), &json!({"language":"en"}))?;
    let now = 1_780_315_200_000.0;
    let first = controller.tick(now)?.ok_or("snapshot")?.value;
    let frame = |snap: &Value| snap["framePath"].as_str().map(PathBuf::from);
    assert!(!frame(&first).ok_or("frame")?.starts_with(&hq));
    assert!(controller.set_frame_cache_dir(hq.clone()));
    assert!(!controller.set_frame_cache_dir(hq.clone()));
    let switched = controller.tick(now + 10.0)?.ok_or("snapshot")?.value;
    assert!(frame(&switched).ok_or("frame")?.starts_with(&hq));
    controller.show_status(
        "frameQuality.started",
        &json!({"done":0,"total":37}),
        now + 20.0,
        5000.0,
    )?;
    let bubble = controller.tick(now + 30.0)?.ok_or("snapshot")?.value;
    assert_eq!(
        bubble["bubble"]["text"],
        "Preparing high-quality frames (0/37)"
    );
    Ok(())
}

#[test]
fn weekly_quota_patches_are_validated_and_shared_through_the_engine() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    let mut controller = make_controller(plugin.path(), dir.path(), &json!({}))?;
    controller.tick(1_780_315_200_000.0)?;
    let patch = |patch: Value| json!({"type":"set_config","patch":patch});
    let snapshot = send(
        &mut controller,
        &patch(
            json!({"weeklyQuotaSegmentMode":"custom","weeklyQuotaSegments":25,
            "weeklyQuotaDays":[5,1,1]}),
        ),
    )?;
    assert_eq!(snapshot["config"]["weeklyQuotaSegmentMode"], "custom");
    assert_eq!(snapshot["config"]["weeklyQuotaSegments"], 20);
    assert_eq!(snapshot["config"]["weeklyQuotaDays"], json!([1, 5]));
    let rejected = send(
        &mut controller,
        &patch(
            json!({"weeklyQuotaSegmentMode":"bogus","weeklyQuotaSegments":"9",
            "weeklyQuotaDays":[]}),
        ),
    )?;
    assert_eq!(rejected["config"], snapshot["config"]);
    Ok(())
}

#[test]
fn api_estimate_settings_leave_the_pool_and_character_alone() -> TestResult {
    let plugin = FixturePlugin::new()?;
    let dir = tempfile::tempdir()?;
    let output = dir.path().join("tui-config.json");
    let mut controller = make_persisting_controller(plugin.path(), dir.path(), &output)?;
    let before = send(
        &mut controller,
        &json!({"type":"set_quota_pool","poolId":"gemini:weekly"}),
    )?;
    for patch in [
        json!({"apiProvider":"claude"}),
        json!({"apiPeriod":"5h"}),
        json!({"apiProvider":"gemini","apiPeriod":"weekly"}),
    ] {
        let after = send(
            &mut controller,
            &json!({"type":"set_api_value","patch":patch}),
        )?;
        for (key, value) in patch.as_object().ok_or("patch")? {
            let shown = if key == "apiProvider" {
                "provider"
            } else {
                "period"
            };
            assert_eq!(&after["apiValue"][shown], value, "{patch}");
        }
        assert_eq!(after["quota"]["selection"], before["quota"]["selection"]);
        assert_eq!(after["activeSkinId"], before["activeSkinId"]);
        assert_eq!(after["pose"], before["pose"]);
    }
    let saved: Value = serde_json::from_slice(&fs::read(&output)?)?;
    assert_eq!(saved["quotaSelection"], "gemini:weekly");
    assert_eq!(saved["apiProvider"], "gemini");
    assert_eq!(saved["apiPeriod"], "weekly");
    controller.shutdown();

    let mut session = make_controller(
        plugin.path(),
        dir.path(),
        &json!({"apiProvider":"claude","apiPeriod":"5h"}),
    )?;
    let value = send(&mut session, &json!({"type":"ping"}))?;
    assert_eq!(value["apiValue"]["provider"], "claude");
    assert_eq!(value["apiValue"]["period"], "5h");
    session.shutdown();
    Ok(())
}

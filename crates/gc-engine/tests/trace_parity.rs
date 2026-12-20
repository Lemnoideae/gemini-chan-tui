//! Byte-for-byte parity with every committed full-mode JS trace (recorded by the Node engine harness).
#![cfg(feature = "oracle")]
use gc_engine::{
    clock::LocalClock,
    engine::{
        companion::{Engine as ProductionEngine, EngineOptions},
        files::EngineFilePaths,
    },
    random::Mulberry32,
};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

type Error = Box<dyn std::error::Error>;

const SCENARIOS: [(&str, &str); 10] = [
    (
        "interactions.json",
        include_str!("scenarios/interactions.json"),
    ),
    (
        "p3-controls.json",
        include_str!("scenarios/p3-controls.json"),
    ),
    (
        "p3-routine-day.json",
        include_str!("scenarios/p3-routine-day.json"),
    ),
    (
        "p3-sleep-play.json",
        include_str!("scenarios/p3-sleep-play.json"),
    ),
    (
        "p3-sleep-taps.json",
        include_str!("scenarios/p3-sleep-taps.json"),
    ),
    (
        "p3-token-reward.json",
        include_str!("scenarios/p3-token-reward.json"),
    ),
    ("routine.json", include_str!("scenarios/routine.json")),
    (
        "transition-immediate.json",
        include_str!("scenarios/transition-immediate.json"),
    ),
    (
        "transition-loop.json",
        include_str!("scenarios/transition-loop.json"),
    ),
    ("work.json", include_str!("scenarios/work.json")),
];
const SEEDS: [u32; 3] = [1, 42, 0xDEAD_BEEF];

struct Roots {
    plugin: PathBuf,
    cache: PathBuf,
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

fn clip(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let frames: Vec<_> = (0..50).map(|i| format!("{i}.png")).collect();
    std::fs::write(
        dir.join(".manifest.json"),
        json!({"version":1,"fps":10,"frames":frames}).to_string(),
    )?;
    for frame in frames {
        std::fs::write(dir.join(frame), [])?;
    }
    Ok(())
}

/// Same write-then-rename sequence as the JS harness used.
fn put(runtime: &Path, name: &str, value: &Value) -> std::io::Result<()> {
    let temporary = runtime.join(format!("{name}.new"));
    std::fs::write(&temporary, value.to_string())?;
    std::fs::rename(temporary, runtime.join(name))
}

fn spread(base: Value, extra: &Value) -> Value {
    let mut base = base;
    if let (Some(target), Some(source)) = (base.as_object_mut(), extra.as_object()) {
        target.extend(source.clone());
    }
    base
}

fn frame_path(value: &Value, roots: &Roots) -> Result<Value, Error> {
    let path = Path::new(value.as_str().ok_or("frame path")?);
    for (name, root) in [("plugin", &roots.plugin), ("cache", &roots.cache)] {
        if let Ok(relative) = path.strip_prefix(root) {
            return Ok(json!(format!("{name}/{}", relative.display())));
        }
    }
    Err(format!("unexpected frame path {}", path.display()).into())
}

fn frame_list(value: &Value, roots: &Roots) -> Result<Value, Error> {
    value
        .as_array()
        .ok_or("frame list")?
        .iter()
        .map(|path| frame_path(path, roots))
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}

/// JavaScript prints integer-valued numbers without a fraction.
fn js_numbers(value: &mut Value) {
    match value {
        Value::Number(number) if number.is_f64() => {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "guarded integral values within the safe integer range"
            )]
            if let Some(float) = number.as_f64()
                && float.fract() == 0.0
                && float.abs() <= 9_007_199_254_740_991.0
            {
                *value = json!(float as i64);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(js_numbers),
        Value::Object(fields) => fields.values_mut().for_each(js_numbers),
        _ => {}
    }
}

/// Keys of an object literal: an absent source property stays absent.
fn strip_presentation(pool: &mut Value) {
    if let Some(pool) = pool.as_object_mut() {
        pool.shift_remove("provider");
        pool.shift_remove("meter");
    }
}

fn pick(source: &Value, keys: &[&str]) -> Value {
    let mut out = Map::new();
    for key in keys {
        if let Some(value) = source.get(*key) {
            out.insert((*key).to_owned(), value.clone());
        }
    }
    Value::Object(out)
}

/// The JS harness's full-snapshot normalization, in its key order.
fn normalize_full(full: &Value, roots: &Roots) -> Result<Map<String, Value>, Error> {
    let frame = match full["framePath"].as_str() {
        Some(_) => frame_path(&full["framePath"], roots)?,
        None => Value::Null,
    };
    let bubble = if full["bubble"].is_null() {
        Value::Null
    } else {
        pick(&full["bubble"], &["id", "text", "style"])
    };
    let context = if full["context"].is_null() {
        Value::Null
    } else {
        pick(
            &full["context"],
            &[
                "used",
                "limit",
                "percent",
                "usedText",
                "limitText",
                "cacheHitPct",
            ],
        )
    };
    let source = &full["quota"];
    let mut quota = pick(source, &["available", "selected", "pools", "lowQuota"]);
    // `provider` and `meter` are presentation fields that the recorded TUI traces predate.
    strip_presentation(&mut quota["selected"]);
    quota["pools"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .for_each(strip_presentation);
    quota["tier"] = source["tier"].clone();
    quota["source"] = source["source"].clone();
    for key in ["resetTriggered", "stale"] {
        quota[key] = source.get(key).cloned().unwrap_or(json!(false));
    }
    let mut out = Map::new();
    for key in ["pose", "frameIndex", "frameCount"] {
        out.insert(key.into(), full[key].clone());
    }
    out.insert("frame".into(), frame.clone());
    out.insert("pendingPose".into(), full["pendingPose"].clone());
    out.insert("bubble".into(), bubble);
    out.insert("context".into(), context);
    out.insert("quota".into(), quota);
    out.insert("mode".into(), full["config"]["transitionMode"].clone());
    out.insert("skin".into(), full["activeSkinId"].clone());
    out.insert("working".into(), full["isAgentWorking"].clone());
    for key in [
        "activeSkinId",
        "availableSkins",
        "antigravityRunning",
        "visibilityOverride",
        "characterVisible",
        "backgroundTasksActive",
        "activeWorkCategory",
        "isAgentWorking",
    ] {
        out.insert(key.into(), full[key].clone());
    }
    out.insert(
        "pendingFramePaths".into(),
        frame_list(&full["pendingFramePaths"], roots)?,
    );
    for key in ["poseLayout", "action", "poseLabel"] {
        out.insert(key.into(), full[key].clone());
    }
    out.insert("framePath".into(), frame);
    out.insert("framePaths".into(), frame_list(&full["framePaths"], roots)?);
    out.insert("bubbleFull".into(), full["bubble"].clone());
    out.insert("contextFull".into(), full["context"].clone());
    let mut quota_full = full["quota"].clone();
    strip_presentation(&mut quota_full["selected"]);
    quota_full["pools"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .for_each(strip_presentation);
    out.insert("quotaFull".into(), quota_full);
    for key in ["toy", "modelName", "tool", "config", "showHelp"] {
        out.insert(key.into(), full[key].clone());
    }
    Ok(out)
}

fn call(
    engine: &mut ProductionEngine<Mulberry32>,
    method: &str,
    args: &Value,
    now: f64,
    roots: &Roots,
) -> Result<Value, Error> {
    let first = args[0].as_str();
    Ok(match method {
        "beginGrab" => engine.begin_grab(now)?,
        "endGrab" => engine.end_grab(now),
        "refreshGrabBubble" => json!(engine.refresh_grab_bubble(now)),
        "showNotice" => {
            engine.show_notice(first.unwrap_or(""), args[1].as_str(), now, args[2].as_f64());
            Value::Null
        }
        "setPlayerName" => engine.set_player_name(first.unwrap_or(""), now),
        "setLanguage" => engine.set_language(first.unwrap_or(""), now),
        "setSkin" => engine.set_skin(first.unwrap_or(""), now),
        "setQuotaSelection" => engine.set_quota_selection(first, now)?,
        "cycleQuotaPool" => {
            let delta = args[0].as_i64().map_or(Ok(1), i32::try_from)?;
            engine.cycle_quota_pool(delta, now)?
        }
        "setToy" => engine.set_toy(first, now),
        "setAlwaysShow" => engine.set_always_show(args[0] == true),
        "setEdgeDocked" => engine.set_edge_docked(args[0] == true, now),
        "popBubble" => engine.pop_bubble(now),
        "getFirstFramePaths" => {
            let paths = serde_json::to_value(engine.get_first_frame_paths())?;
            frame_list(&paths, roots)?
        }
        "selectPose" => engine.select_pose(first, args[1]["mode"] == "once", now),
        "flushPersist" => {
            engine.flush_persist();
            Value::Null
        }
        "dispose" => {
            engine.dispose();
            Value::Null
        }
        other => return Err(format!("unknown method {other}").into()),
    })
}

/// Panic on the first line that differs, naming the field and both draw counts.
fn compare(label: &str, row: usize, rows: &[&str], line: &Map<String, Value>, drawn: u64) {
    let expected = rows.get(row).copied().unwrap_or("");
    let actual = Value::Object(line.clone()).to_string();
    if actual == expected {
        return;
    }
    let wanted: Value = serde_json::from_str(expected).unwrap_or(Value::Null);
    let empty = Map::new();
    let wanted = wanted.as_object().unwrap_or(&empty);
    let field = wanted
        .keys()
        .chain(line.keys())
        .find(|key| wanted.get(*key).map(Value::to_string) != line.get(*key).map(Value::to_string))
        .map_or("<key order>", String::as_str);
    let expected_draws: u64 = wanted
        .get("randomCalls")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let expected_total: u64 = rows
        .iter()
        .take(row + 1)
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|line| line["randomCalls"].as_u64())
        .sum();
    let show = |value: Option<&Value>| value.map_or("<absent>".into(), Value::to_string);
    panic!(
        "{label} row {row} at {} first divergent field `{field}`\n expected: {}\n actual:   {}\n randomCalls expected {expected_draws} actual {}; cumulative draws expected {expected_total} actual {drawn}",
        show(line.get("at")),
        show(wanted.get(field)),
        show(line.get(field)),
        show(line.get("randomCalls")),
    );
}

#[expect(clippy::cast_precision_loss, reason = "epoch milliseconds")]
fn millis(at: i64) -> f64 {
    at as f64
}

/// Synthetic clips and a fresh engine under `root`, configured as the JS harness did.
fn setup(
    root: &Path,
    scenario: &Value,
    seed: u32,
    now: f64,
) -> Result<(ProductionEngine<Mulberry32>, Roots), Error> {
    let plugin = plugin_path().ok_or("set GEMINI_CHAN_PLUGIN_DIR")?;
    let roots = Roots {
        plugin: plugin.clone(),
        cache: root.join("cache"),
    };
    let runtime = root.join("runtime");
    std::fs::create_dir_all(&runtime)?;
    for action in gc_engine::frames::actions::load_actions(&plugin)? {
        clip(&roots.cache.join(action.id))?;
    }
    for id in ["idle", "sleeping"] {
        clip(&roots.cache.join("_skins/pajamas").join(id))?;
    }
    let mut options = json!({"language":"ko","skin":"default","renderer":"halfblock"});
    if let Some(mode) = scenario.get("transitionMode") {
        options["transitionMode"] = mode.clone();
    }
    let engine = ProductionEngine::new(
        EngineOptions {
            plugin,
            cache: roots.cache.clone(),
            files: EngineFilePaths {
                hook: runtime.join("state.json"),
                active_conversation: runtime.join("active-conversation.json"),
                telemetry: runtime.join("cli-telemetry.json"),
                quota_snapshot: Some(runtime.join("quota-snapshot.json")),
                hint: runtime.join("tui-hook-hint.json"),
            },
            custom_quotes: None,
            config_output: Some(runtime.join("tui-config.json")),
            saved: json!({}),
            options,
            environment: json!({}),
            now,
            clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        },
        Mulberry32::new(seed),
    )?;
    Ok((engine, roots))
}

/// File events, written the way the JS harness wrote them.
fn write_input(runtime: &Path, kind: &str, at: i64, value: &Value) -> Result<(), Error> {
    let (name, document) = match kind {
        "hook" => {
            let hook = spread(
                json!({"conversationId":"conv","bubbleEvents":[],"updatedAt":at}),
                value,
            );
            let state = json!({"latestConversationId":"conv","sessions":{"conv":hook}});
            ("state.json", state)
        }
        "quota" => (
            "quota-snapshot.json",
            json!({"quotaUpdatedAt":at,"quota":value}),
        ),
        "telemetry" => ("cli-telemetry.json", spread(json!({"updatedAt":at}), value)),
        other => return Err(format!("unknown event {other}").into()),
    };
    put(runtime, name, &document)?;
    Ok(())
}

fn run(name: &str, scenario: &Value, seed: u32, expected: &str) -> Result<usize, Error> {
    let label = format!("{name} seed {seed}");
    let root = std::env::temp_dir().join(format!("gc-parity-{}-{name}-{seed}", std::process::id()));
    let events = scenario["events"].as_array().ok_or("events")?;
    let start = events
        .first()
        .and_then(|e| e["at"].as_i64())
        .ok_or("start")?;
    let (mut engine, roots) = setup(&root, scenario, seed, millis(start))?;
    let runtime = root.join("runtime");
    let rows: Vec<&str> = expected.lines().collect();
    let mut actual = String::new();
    let mut row = 0;
    let mut push = |line: Map<String, Value>, drawn: u64| {
        let mut value = Value::Object(line);
        js_numbers(&mut value);
        let line = value.as_object().cloned().unwrap_or_default();
        compare(&label, row, &rows, &line, drawn);
        actual.push_str(&value.to_string());
        actual.push('\n');
        row += 1;
    };
    let mut init = Map::new();
    init.insert("at".into(), json!(start));
    init.insert("call".into(), json!("createCompanionEngine"));
    init.insert("randomCalls".into(), json!(engine.rng.calls()));
    push(init, engine.rng.calls());
    for event in events {
        let at = event["at"].as_i64().ok_or("at")?;
        let now = millis(at);
        let before = engine.rng.calls();
        let value = &event["value"];
        let mut line = Map::new();
        line.insert("at".into(), json!(at));
        match event["type"].as_str().ok_or("type")? {
            "tick" => {
                let tick = engine.tick_with_presence(now, true, &mut |_, _| false)?;
                let full = serde_json::to_value(&tick.snapshot)?;
                line.insert("randomCalls".into(), json!(engine.rng.calls() - before));
                line.extend(normalize_full(&full, &roots)?);
            }
            kind @ ("call" | "action") => {
                let (method, result) = if kind == "call" {
                    let method = event["method"].as_str().ok_or("method")?;
                    let result = call(&mut engine, method, &event["args"], now, &roots)?;
                    (method, result)
                } else {
                    let action = value.as_str().ok_or("action")?;
                    ("handleAction", engine.handle_action(action, now))
                };
                line.insert("call".into(), json!(method));
                line.insert("result".into(), result);
                line.insert("randomCalls".into(), json!(engine.rng.calls() - before));
            }
            input => {
                write_input(&runtime, input, at, value)?;
                continue;
            }
        }
        push(line, engine.rng.calls());
    }
    engine.flush_persist();
    engine.dispose();
    assert_eq!(row, rows.len(), "{label} row count");
    assert!(actual == expected, "{label} bytes differ");
    std::fs::remove_dir_all(root)?;
    Ok(row)
}

#[test]
fn all_committed_full_traces_match_byte_for_byte() -> Result<(), Error> {
    let vectors: Value = serde_json::from_str(include_str!("vectors/trace.json"))?;
    let traces = vectors["traces"].as_array().ok_or("traces")?;
    assert_eq!(traces.len(), SCENARIOS.len() * SEEDS.len());
    let mut ran = 0;
    for (name, data) in SCENARIOS {
        let scenario: Value = serde_json::from_str(data)?;
        for seed in SEEDS {
            let trace = traces
                .iter()
                .find(|t| t["scenario"] == name && t["seed"] == seed)
                .ok_or("missing trace")?;
            run(
                name,
                &scenario,
                seed,
                trace["ndjson"].as_str().ok_or("ndjson")?,
            )?;
            ran += 1;
        }
    }
    assert_eq!(ran, 30);
    Ok(())
}

/// Which public methods the committed scenarios drive; see `coverage-map.md`.
#[test]
fn committed_scenarios_cover_the_recorded_methods() -> Result<(), Error> {
    let mut seen = BTreeSet::new();
    for (_, data) in SCENARIOS {
        let scenario: Value = serde_json::from_str(data)?;
        for event in scenario["events"].as_array().ok_or("events")? {
            match event["type"].as_str() {
                Some("call") => {
                    seen.insert(event["method"].as_str().ok_or("method")?.to_owned());
                }
                Some("action") => {
                    seen.insert("handleAction".into());
                }
                Some("tick") => {
                    seen.insert("tick".into());
                }
                _ => {}
            }
        }
    }
    let expected: BTreeSet<String> = [
        "beginGrab",
        "endGrab",
        "flushPersist",
        "getFirstFramePaths",
        "handleAction",
        "popBubble",
        "refreshGrabBubble",
        "selectPose",
        "setAlwaysShow",
        "setEdgeDocked",
        "setLanguage",
        "setPlayerName",
        "setSkin",
        "setToy",
        "showNotice",
        "tick",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(seen, expected);
    Ok(())
}

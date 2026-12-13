//! P3 gate probe: idle tick latency and resident heap per live engine. Prints JSON.
//!
//! Needs `GEMINI_CHAN_PLUGIN_DIR`; everything else lives in a temporary directory.
use gc_engine::{
    clock::LocalClock,
    engine::{
        companion::{Engine, EngineOptions},
        files::EngineFilePaths,
    },
    frames::actions::load_actions,
    random::Mulberry32,
};
use serde_json::{Map, Value, json};
use std::{
    error::Error,
    hint::black_box,
    io::Write,
    path::{Path, PathBuf},
    time::Instant,
};

const START: f64 = 1_780_315_200_000.0;
const WARMUP: u32 = 500;
const SAMPLES: u32 = 10_000;
const ENGINES: usize = 32;

fn engine(plugin: &Path, root: &Path, pinned: bool) -> Result<Engine<Mulberry32>, Box<dyn Error>> {
    let runtime = root.join("runtime");
    Engine::new(
        EngineOptions {
            plugin: plugin.to_owned(),
            cache: root.join("cache"),
            files: EngineFilePaths {
                hook: runtime.join("state.json"),
                active_conversation: runtime.join("active-conversation.json"),
                telemetry: runtime.join("cli-telemetry.json"),
                quota_snapshot: None,
                hint: runtime.join("tui-hook-hint.json"),
            },
            custom_quotes: None,
            config_output: None,
            saved: if pinned {
                json!({"configVersion":2,"autoMode":false,"pinned":"idle"})
            } else {
                json!({})
            },
            options: json!({"language":"ko","skin":"default","renderer":"halfblock"}),
            environment: json!({}),
            now: START,
            clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        },
        Mulberry32::new(1),
    )
}

/// One visible-bubble idle tick; fails if the workload drifted away from it.
fn tick(engine: &mut Engine<Mulberry32>, now: f64) -> Result<f64, Box<dyn Error>> {
    let started = Instant::now();
    let tick = engine.tick_with_presence(black_box(now), true, &mut |_, _| false)?;
    let micros = started.elapsed().as_secs_f64() * 1e6;
    let snapshot = black_box(&tick.snapshot);
    if snapshot.pose != "idle" || snapshot.bubble.is_none() {
        return Err(format!("workload drifted at {now}: pose {}", snapshot.pose).into());
    }
    Ok(micros)
}

/// `step` is the simulated time between ticks in milliseconds.
fn latency(plugin: &Path, root: &Path, pinned: bool, step: f64) -> Result<Value, Box<dyn Error>> {
    let mut engine = engine(plugin, root, pinned)?;
    let mut now = START;
    for _ in 0..WARMUP {
        now += step;
        tick(&mut engine, now)?;
    }
    let mut samples = Vec::new();
    for _ in 0..SAMPLES {
        now += step;
        samples.push(tick(&mut engine, now)?);
    }
    samples.sort_by(f64::total_cmp);
    let at = |percent: usize| samples[(samples.len() - 1) * percent / 100];
    let mean = samples.iter().sum::<f64>() / f64::from(SAMPLES);
    Ok(json!({
        "pinnedIdle": pinned, "stepMs": step, "warmupTicks": WARMUP, "sampleTicks": SAMPLES,
        "unit": "us", "min": at(0), "median": at(50), "p95": at(95), "p99": at(99),
        "max": at(100), "mean": mean,
    }))
}

/// Selected `Key:   value kB` lines of this process's own memory accounting, in bytes.
fn memory() -> Result<Map<String, Value>, Box<dyn Error>> {
    let mut out = Map::new();
    for (file, keys) in [
        (
            "/proc/self/smaps_rollup",
            &["Rss", "Pss", "Private_Dirty", "Anonymous"][..],
        ),
        ("/proc/self/status", &["VmRSS", "VmHWM"][..]),
    ] {
        let text = std::fs::read_to_string(file)?;
        for key in keys {
            let kib: u64 = text
                .lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))
                .and_then(|rest| rest.split_whitespace().next())
                .ok_or(*key)?
                .parse()?;
            out.insert((*key).to_owned(), json!(kib * 1024));
        }
    }
    Ok(out)
}

fn heap(plugin: &Path, root: &Path) -> Result<Value, Box<dyn Error>> {
    let mut engines = Vec::with_capacity(ENGINES);
    let baseline = memory()?;
    let mut one = Map::new();
    for index in 0..ENGINES {
        let mut live = engine(plugin, root, false)?;
        tick(&mut live, START + 1.0)?;
        engines.push(live);
        if index == 0 {
            one = memory()?;
        }
    }
    black_box(&engines);
    let many = memory()?;
    let per_engine = |key: &str| {
        let after = many[key].as_u64().unwrap_or(0);
        after.saturating_sub(one[key].as_u64().unwrap_or(0)) / (ENGINES as u64 - 1)
    };
    Ok(json!({
        "unit": "bytes", "engines": ENGINES,
        "processBaseline": baseline, "processAfter1": one, "processAfter32": many,
        "perEngine": {"Anonymous": per_engine("Anonymous"), "Private_Dirty": per_engine("Private_Dirty")},
    }))
}

fn main() -> Result<(), Box<dyn Error>> {
    let plugin = PathBuf::from(
        std::env::var_os("GEMINI_CHAN_PLUGIN_DIR").ok_or("set GEMINI_CHAN_PLUGIN_DIR")?,
    );
    let root = std::env::temp_dir().join(format!("gc-p3-perf-{}", std::process::id()));
    std::fs::create_dir_all(root.join("runtime"))?;
    for action in load_actions(&plugin)? {
        let dir = root.join("cache").join(action.id);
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
    // Heap first: latency runs would leave freed pages in the allocator.
    let heap = heap(&plugin, &root)?;
    // Auto mode stays idle only until the first ambient pose (>= 6 s), hence the short step.
    let auto = latency(&plugin, &root, false, 0.5)?;
    // Real frame cadence, with idle pinned (auto mode off) so no other pose replaces it.
    let cadence = latency(&plugin, &root, true, 100.0)?;
    std::fs::remove_dir_all(root)?;
    let report = json!({"heap": heap, "tickLatency": [auto, cadence]});
    writeln!(
        std::io::stdout(),
        "{}",
        serde_json::to_string_pretty(&report)?
    )?;
    Ok(())
}

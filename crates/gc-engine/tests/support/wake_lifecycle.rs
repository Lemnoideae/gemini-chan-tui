//! Wake minima, getter and lifecycle contracts on synthetic runtime sources.
use super::{
    EngineOptions, LocalClock, Mulberry32, ProductionEngine, Value, file_paths, json, make_cache,
    plugin_path,
};
use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant},
};
type Error = Box<dyn std::error::Error>;
const NOW: f64 = 1_780_315_200_000.0;
fn setup(
    name: &str,
    single: bool,
    language: &str,
    bubble: bool,
    persist: bool,
) -> Result<(PathBuf, ProductionEngine<Mulberry32>), Error> {
    setup_at(
        name,
        single,
        language,
        bubble,
        persist,
        NOW,
        LocalClock::new(jiff::tz::TimeZone::UTC),
    )
}
fn setup_at(
    name: &str,
    single: bool,
    language: &str,
    bubble: bool,
    persist: bool,
    now: f64,
    clock: LocalClock,
) -> Result<(PathBuf, ProductionEngine<Mulberry32>), Error> {
    let root = std::env::temp_dir().join(format!("gc-wake-{name}-{}", std::process::id()));
    let cache = root.join("cache");
    let plugin = plugin_path().ok_or("plugin")?;
    let actions = gc_engine::frames::actions::load_actions(&plugin)?;
    make_cache(&cache, &actions)?;
    if single {
        for action in &actions {
            std::fs::write(
                cache.join(&action.id).join(".manifest.json"),
                json!({"version":1,"fps":10,"frames":["0.png"]}).to_string(),
            )?;
        }
    }
    let engine = ProductionEngine::new(
        EngineOptions {
            plugin,
            cache,
            files: file_paths(&root),
            custom_quotes: None,
            config_output: persist.then(|| root.join("config.json")),
            saved: json!({"configVersion":2,"showBubble":bubble}),
            options: json!({"transitionMode":"immediate","language":language,"skin":"default","renderer":"halfblock"}),
            environment: json!({}),
            now,
            clock,
        },
        Mulberry32::new(1),
    )?;
    Ok((root, engine))
}
#[test]
fn frame_and_static_deadlines_are_distinct() -> Result<(), Error> {
    let (root, mut engine) = setup("frame", false, "en", false, false)?;
    engine.tick(NOW, &mut |_, _| false)?;
    assert_eq!(engine.next_wake_at(NOW), Some(NOW + 100.0));
    assert_eq!(engine.next_wake_at(NOW + 150.0), Some(NOW + 150.0));
    let a = engine.tick(NOW + 100.0, &mut |_, _| false)?.snapshot;
    let b = engine.tick(NOW + 200.0, &mut |_, _| false)?.snapshot;
    assert!(std::sync::Arc::ptr_eq(&a.frame_paths, &b.frame_paths));
    std::fs::remove_dir_all(root)?;
    let (root, mut engine) = setup("static", true, "en", false, false)?;
    engine.tick(NOW, &mut |_, _| false)?;
    let idle_wake = engine.next_wake_at(NOW).ok_or("idle wake")?;
    assert!(idle_wake > NOW + 100.0 && idle_wake < NOW + 12_000.0);
    assert_eq!(
        engine.next_wake_at(idle_wake + 10.0),
        Some(idle_wake + 10.0)
    );
    let next = engine.tick(idle_wake.ceil(), &mut |_, _| false)?;
    assert_ne!(next.pose, "idle");
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn bubble_and_pose_refresh_deadlines_wake_static_pose() -> Result<(), Error> {
    let (root, mut engine) = setup("bubble", true, "en", true, false)?;
    engine.tick(NOW, &mut |_, _| false)?;
    engine.show_notice("notice", None, NOW, Some(1250.0));
    assert_eq!(engine.next_wake_at(NOW), Some(NOW + 1250.0));
    std::fs::remove_dir_all(root)?;
    let (root, mut engine) = setup("pose-refresh", true, "ko", true, false)?;
    engine.set_toy(Some("yarn"), NOW);
    let snapshot = engine.tick(NOW + 4000.0, &mut |_, _| false)?.snapshot;
    let refresh = snapshot
        .bubble
        .as_ref()
        .and_then(|b| b["nextRefreshAt"].as_f64())
        .ok_or("refresh")?;
    assert_eq!(engine.next_wake_at(NOW + 4000.0), Some(refresh));
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn persistence_deadline_can_be_flushed_and_is_not_past() -> Result<(), Error> {
    let (root, mut engine) = setup("persist", true, "en", false, true)?;
    engine.tick(NOW, &mut |_, _| false)?;
    engine.handle_action("scale_up", NOW);
    assert_eq!(engine.next_wake_at(NOW), Some(NOW + 500.0));
    assert_eq!(engine.next_wake_at(NOW + 600.0), Some(NOW + 600.0));
    engine.flush_persist();
    assert_eq!(engine.persist_deadline(), None);
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(root.join("config.json"))?)?["scale"],
        "1x"
    );
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn manual_oneshot_deadline_wakes_static_animation() -> Result<(), Error> {
    let (root, mut engine) = setup("shot", true, "en", false, false)?;
    engine.tick(NOW, &mut |_, _| false)?;
    engine.select_pose(Some("wave"), true, NOW);
    engine.tick(NOW, &mut |_, _| false)?;
    assert_eq!(engine.next_wake_at(NOW), Some(NOW + 5500.0));
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn work_rotation_and_error_expiry_set_wakes() -> Result<(), Error> {
    let (root, mut engine) = setup("work", true, "en", false, false)?;
    super::put_hook(
        &root,
        &root.join("state.json"),
        &json!({"value":{"event":"PreToolUse","state":"coding","turnId":"turn"}}),
        NOW,
    )?;
    engine.tick(NOW, &mut |_, _| false)?;
    assert_eq!(engine.next_wake_at(NOW), Some(NOW + 5000.0));
    std::fs::remove_dir_all(root)?;
    let (root, mut engine) = setup("error", true, "en", false, false)?;
    super::put_hook(
        &root,
        &root.join("state.json"),
        &json!({"value":{"event":"PostToolUseFailure","state":"error","errorUntil":NOW+1200.0}}),
        NOW,
    )?;
    engine.tick(NOW, &mut |_, _| false)?;
    assert_eq!(engine.next_wake_at(NOW), Some(NOW + 1200.0));
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn routine_boundary_wakes_static_engine_across_dst() -> Result<(), Error> {
    let clock = LocalClock::new(jiff::tz::TimeZone::get("America/New_York")?);
    let before = 1_772_953_170_000.0; // 01:59:30 before the spring-forward jump
    assert_eq!(clock.next_routine_boundary(before), Some(before + 30_000.0));
    assert_eq!(
        clock.next_routine_boundary(before + 30_000.0),
        Some(1_772_956_800_000.0)
    ); // 04:00 EDT
    let fall = 1_793_512_770_000.0; // 01:59:30 EDT before clocks repeat 01:00
    assert_eq!(clock.next_routine_boundary(fall), Some(fall + 30_000.0));
    let before_morning = 1_772_963_970_000.0; // 05:59:30 EDT
    let (root, mut engine) = setup_at("calendar", true, "en", false, false, before_morning, clock)?;
    engine.set_toy(Some("yarn"), before_morning);
    engine.tick(before_morning, &mut |_, _| false)?;
    assert_eq!(
        engine.next_wake_at(before_morning),
        Some(before_morning + 30_000.0)
    );
    std::fs::remove_dir_all(root)?;
    Ok(())
}
struct DisposeSpy(Rc<RefCell<usize>>);
impl gc_engine::engine::companion::QuotaSource for DisposeSpy {
    fn current(&mut self, _: f64) -> gc_engine::sources::quota_poller::CurrentQuota {
        gc_engine::sources::quota_poller::CurrentQuota {
            quota: None,
            quota_updated_at: None,
            stale: false,
        }
    }
    fn refresh(&mut self) {}
    fn dispose(&mut self) {
        *self.0.borrow_mut() += 1;
    }
}
#[test]
fn disposal_is_idempotent_and_getters_reflect_construction() -> Result<(), Error> {
    let (root, mut engine) = setup("dispose", true, "en", false, false)?;
    let calls = Rc::new(RefCell::new(0));
    engine.set_quota_source(DisposeSpy(Rc::clone(&calls)));
    assert_eq!(engine.actions()[0]["id"], "idle");
    assert_eq!(engine.config()["language"], "en");
    assert_eq!(engine.paths().hook_state_path, root.join("state.json"));
    engine.dispose();
    engine.dispose();
    assert_eq!(*calls.borrow(), 1);
    engine.tick(NOW, &mut |_, _| false)?;
    std::fs::remove_dir_all(root)?;
    Ok(())
}
struct Blocked(mpsc::Sender<()>, mpsc::Receiver<()>);
impl gc_engine::sources::QuotaFetcher for Blocked {
    fn fetch(&mut self) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        self.0.send(())?;
        self.1.recv()?;
        Ok(json!({"available":false}))
    }
}
#[test]
fn dispose_does_not_join_blocked_quota_fetch() -> Result<(), Error> {
    let (root, engine) = setup("blocked", true, "en", false, false)?;
    let (start_tx, start_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let sources = gc_engine::engine::live_sources::EngineSources::host(
        gc_engine::engine::live_sources::HostSourceOptions {
            files: file_paths(&root),
            home: root.clone(),
            data_dir: Some(root.clone()),
            environment: std::collections::BTreeMap::new(),
            quota_executable: None,
            zone: jiff::tz::TimeZone::UTC,
            enable_quota_polling: true,
            quota_interval: None,
            fetcher: Some(Box::new(Blocked(start_tx, release_rx))),
            clock: Box::new(|| NOW),
            quota_waker: None,
        },
    )?;
    start_rx.recv_timeout(Duration::from_secs(5))?;
    let mut engine = engine.with_sources(sources);
    let start = Instant::now();
    engine.dispose();
    engine.dispose();
    assert!(start.elapsed() < Duration::from_millis(500));
    release_tx.send(())?;
    drop(engine);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

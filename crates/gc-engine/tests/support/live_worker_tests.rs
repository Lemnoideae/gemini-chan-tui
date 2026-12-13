//! Host wiring and quota-worker integration, with controlled fake host inputs.
use super::{Value, json, put_hook, setup_mode};
use gc_engine::{
    engine::live_sources::{EngineSources, HostSourceOptions},
    sources::QuotaFetcher,
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};
type Error = Box<dyn std::error::Error>;
struct NoPresence;
impl gc_engine::sources::PresenceSource for NoPresence {
    fn is_present(&mut self, _: f64, _: Option<&Value>, _: Option<&Value>) -> bool {
        false
    }
}
struct NoBackground;
impl gc_engine::sources::BackgroundTaskSource for NoBackground {
    fn is_active(&mut self, _: Option<&Value>, _: bool, _: f64) -> bool {
        false
    }
}
struct Fetcher {
    started: Sender<()>,
    answers: Receiver<Value>,
}
impl QuotaFetcher for Fetcher {
    fn fetch(&mut self) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        self.started.send(())?;
        let answer = self.answers.recv()?;
        if answer.is_null() {
            return Err(std::io::Error::other("synthetic fetch failure").into());
        }
        Ok(answer)
    }
}
struct OldQuota(Rc<RefCell<usize>>);
impl gc_engine::engine::companion::QuotaSource for OldQuota {
    fn current(&mut self, _: f64) -> gc_engine::sources::quota_poller::CurrentQuota {
        *self.0.borrow_mut() += 1;
        gc_engine::sources::quota_poller::CurrentQuota {
            quota: None,
            quota_updated_at: None,
            stale: false,
        }
    }
    fn refresh(&mut self) {
        *self.0.borrow_mut() += 1;
    }
}
struct Never(Arc<AtomicUsize>);
impl QuotaFetcher for Never {
    fn fetch(&mut self) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(json!({"available":false}))
    }
}
#[test]
fn disabled_without_fetcher_replaces_prior_quota_source() -> Result<(), Error> {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_mode("disabled-quota", now, false, "immediate")?;
    let old_calls = Rc::new(RefCell::new(0));
    engine.set_quota_source(OldQuota(Rc::clone(&old_calls)));
    let sources = EngineSources::host(HostSourceOptions {
        files: paths,
        home: root.clone(),
        data_dir: None,
        environment: BTreeMap::new(),
        quota_executable: None,
        zone: jiff::tz::TimeZone::UTC,
        enable_quota_polling: false,
        quota_interval: None,
        fetcher: None,
        clock: Box::new(move || now),
        quota_waker: None,
    })?;
    let mut engine = engine.0.with_sources(sources);
    engine.handle_action("refresh_quota", now);
    let tick = engine.tick(now, &mut |_, _| false)?;
    assert_eq!(tick.quota["available"], false);
    assert_eq!(*old_calls.borrow(), 0);
    drop(engine);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn host_constructor_uses_explicit_context_scope_and_disabled_poller() -> Result<(), Error> {
    let now = 1_780_315_200_000.0;
    let (root, paths, engine) = setup_mode("host-sources", now, false, "immediate")?;
    let app = root.join("antigravity");
    let log = app.join("brain/conv/.system_generated/logs");
    std::fs::create_dir_all(&log)?;
    std::fs::write(
        log.join("transcript.jsonl"),
        "{\"type\":\"USER_INPUT\",\"content\":\"synthetic host transcript\"}\n",
    )?;
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"PreToolUse","state":"coding","turnId":"turn"}}),
        now,
    )?;
    let called = Arc::new(AtomicUsize::new(0));
    let sources = EngineSources::host(HostSourceOptions {
        files: paths,
        home: root.join("home"),
        data_dir: Some(app.join("sidecar_data")),
        environment: BTreeMap::new(),
        quota_executable: None,
        zone: jiff::tz::TimeZone::UTC,
        enable_quota_polling: false,
        quota_interval: None,
        fetcher: Some(Box::new(Never(Arc::clone(&called)))),
        clock: Box::new(move || now),
        quota_waker: None,
    })?;
    let mut engine = engine.0.with_sources(sources);
    engine.set_presence_source(NoPresence);
    engine.set_background_source(NoBackground);
    let tick = engine.tick_sources(now)?;
    assert_eq!(
        tick.context
            .as_ref()
            .and_then(|v| v["conversationId"].as_str()),
        Some("conv")
    );
    assert!(
        tick.context
            .as_ref()
            .and_then(|v| v["used"].as_f64())
            .is_some_and(|v| v > 0.0)
    );
    assert_eq!(called.load(Ordering::SeqCst), 0);
    engine.handle_action("refresh_quota", now + 1.0);
    let deadline = Instant::now() + Duration::from_secs(5);
    while called.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(called.load(Ordering::SeqCst), 1);
    drop(engine);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn quota_worker_delivers_on_tick_coalesces_and_drops_without_joining() -> Result<(), Error> {
    let now = 1_780_315_200_000.0;
    let (root, paths, engine) = setup_mode("worker-sources", now, false, "immediate")?;
    let (started_tx, started_rx) = mpsc::channel();
    let (answer_tx, answer_rx) = mpsc::channel();
    let sources = EngineSources::host(HostSourceOptions {
        files: paths.clone(),
        home: root.join("home"),
        data_dir: Some(root.join("antigravity")),
        environment: BTreeMap::new(),
        quota_executable: None,
        zone: jiff::tz::TimeZone::UTC,
        enable_quota_polling: true,
        quota_interval: Some(Duration::from_mins(15)),
        fetcher: Some(Box::new(Fetcher {
            started: started_tx,
            answers: answer_rx,
        })),
        clock: Box::new(move || now),
        quota_waker: None,
    })?;
    started_rx.recv_timeout(Duration::from_secs(5))?;
    let mut engine = engine.0.with_sources(sources);
    let updates = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&updates);
    engine.set_quota_update_callback(move || seen.borrow_mut().push(std::thread::current().id()));
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"Stop","state":"done","eventId":"s1","until":now+10000.0}}),
        now,
    )?;
    assert_eq!(
        engine.tick(now, &mut |_, _| false)?.quota["available"],
        false
    );
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"Stop","state":"done","eventId":"s2","until":now+10000.0}}),
        now + 1.0,
    )?;
    engine.tick(now + 1.0, &mut |_, _| false)?;
    assert!(started_rx.try_recv().is_err());
    answer_tx.send(json!({"available":true,"windows":{"gemini5h":{"fraction":0.5}}}))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let tick = loop {
        let t = engine.tick(now + 2.0, &mut |_, _| false)?;
        if !updates.borrow().is_empty() {
            break t;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(tick.quota["available"], true);
    assert_eq!(updates.borrow()[0], std::thread::current().id());
    assert!(started_rx.try_recv().is_err());
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"Stop","state":"done","eventId":"s3","until":now+10000.0}}),
        now + 3.0,
    )?;
    engine.tick(now + 3.0, &mut |_, _| false)?;
    started_rx.recv_timeout(Duration::from_secs(5))?;
    answer_tx.send(Value::Null)?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let tick = loop {
        let t = engine.tick(now + 4.0, &mut |_, _| false)?;
        if updates.borrow().len() >= 2 {
            break t;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(tick.quota["available"], true);
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"Stop","state":"done","eventId":"s4","until":now+10000.0}}),
        now + 5.0,
    )?;
    engine.tick(now + 5.0, &mut |_, _| false)?;
    started_rx.recv_timeout(Duration::from_secs(5))?;
    let started = Instant::now();
    drop(engine);
    assert!(started.elapsed() < Duration::from_millis(500));
    drop(answer_tx);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn host_sources_should_forward_the_quota_waker_to_the_worker() -> Result<(), Error> {
    let now = 1_780_315_200_000.0;
    let (root, paths, engine) = setup_mode("waker-sources", now, false, "immediate")?;
    let (started_tx, started_rx) = mpsc::channel();
    let (answer_tx, answer_rx) = mpsc::channel();
    let (woken_tx, woken_rx) = mpsc::channel();
    let sources = EngineSources::host(HostSourceOptions {
        files: paths,
        home: root.join("home"),
        data_dir: Some(root.join("antigravity")),
        environment: BTreeMap::new(),
        quota_executable: None,
        zone: jiff::tz::TimeZone::UTC,
        enable_quota_polling: true,
        quota_interval: Some(Duration::from_mins(15)),
        fetcher: Some(Box::new(Fetcher {
            started: started_tx,
            answers: answer_rx,
        })),
        clock: Box::new(move || now),
        quota_waker: Some(Arc::new(move || {
            let _ = woken_tx.send(());
        })),
    })?;
    started_rx.recv_timeout(Duration::from_secs(5))?;
    let mut engine = engine.0.with_sources(sources);
    answer_tx.send(json!({"available":true,"windows":{"gemini5h":{"fraction":0.5}}}))?;
    woken_rx.recv_timeout(Duration::from_secs(5))?;
    assert_eq!(
        engine.tick(now, &mut |_, _| false)?.quota["available"],
        true
    );
    drop(engine);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

//! Headless tests for the runtime directory watcher.
use std::{
    error::Error,
    fs,
    sync::{Arc, mpsc},
    time::Duration,
};

use gc_overlay::watch::RuntimeWatcher;

fn watcher(dir: &std::path::Path) -> (RuntimeWatcher, mpsc::Receiver<()>) {
    let (sender, receiver) = mpsc::channel();
    let watcher = RuntimeWatcher::new(
        dir,
        Arc::new(move || {
            // The test may have dropped the receiver already.
            let _ = sender.send(());
        }),
    );
    (watcher, receiver)
}

#[test]
fn wakes_for_watched_writes_only() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    fs::write(dir.path().join("state.json"), "{}")?;
    let (watcher, woken) = watcher(dir.path());
    assert!(!watcher.is_fallback());
    fs::write(dir.path().join("unrelated.json"), "{}")?;
    fs::read(dir.path().join("state.json"))?;
    assert!(woken.recv_timeout(Duration::from_millis(100)).is_err());
    fs::write(dir.path().join("state.json"), r#"{"a":1}"#)?;
    woken.recv_timeout(Duration::from_secs(2))?;
    Ok(())
}

#[test]
fn backend_error_switches_to_stat_polling() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let (mut watcher, woken) = watcher(dir.path());
    watcher.simulate_watch_error();
    woken.recv_timeout(Duration::from_secs(1))?;
    assert!(watcher.is_fallback());
    assert_eq!(watcher.fallback_error_count(), 1);
    assert!(!watcher.poll_fallback_changes());
    fs::write(dir.path().join("cli-telemetry.json"), "{}")?;
    assert!(watcher.poll_fallback_changes());
    assert!(!watcher.poll_fallback_changes());
    Ok(())
}

#[test]
fn a_missing_directory_starts_in_fallback() {
    let (watcher, _woken) = watcher(std::path::Path::new("/nonexistent/gemini-chan"));
    assert!(watcher.is_fallback());
}

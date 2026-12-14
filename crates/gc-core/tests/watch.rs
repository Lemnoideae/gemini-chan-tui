//! Notification wakeups and the polling fallback of [`RuntimeWatcher`], in temporary directories.

use std::{
    error::Error,
    fs,
    path::Path,
    sync::{Arc, mpsc},
    time::Duration,
};

use gc_core::watch::{RuntimeWatcher, WatchWaker};

type Result = std::result::Result<(), Box<dyn Error>>;

fn watcher(dir: &Path) -> (RuntimeWatcher, mpsc::Receiver<()>) {
    let (sender, receiver) = mpsc::channel();
    let wake: WatchWaker = Arc::new(move || {
        // The test may have dropped the receiver already.
        let _ = sender.send(());
    });
    (RuntimeWatcher::new(dir, wake), receiver)
}

#[test]
fn watched_files_wake_and_others_do_not() -> Result {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state.json");
    fs::write(&state, "{}")?;
    let (watcher, woken) = watcher(dir.path());
    assert!(!watcher.is_fallback());
    fs::write(dir.path().join("unrelated.json"), "{}")?;
    fs::read(&state)?;
    assert!(woken.recv_timeout(Duration::from_millis(200)).is_err());
    fs::write(&state, "{}")?;
    woken.recv_timeout(Duration::from_secs(5))?;
    // A burst is reported far fewer times than it has events.
    std::thread::sleep(Duration::from_millis(50));
    while woken.try_recv().is_ok() {}
    for _ in 0..50 {
        fs::write(&state, "{}")?;
    }
    std::thread::sleep(Duration::from_millis(200));
    let reports = woken.try_iter().count();
    assert!((1..100).contains(&reports), "{reports}");
    // Reading raises no wakeup.
    fs::read(&state)?;
    assert!(woken.recv_timeout(Duration::from_millis(200)).is_err());
    Ok(())
}

#[test]
fn a_missing_directory_starts_in_fallback() -> Result {
    let dir = tempfile::tempdir()?;
    let (mut watcher, _woken) = watcher(&dir.path().join("absent"));
    assert!(watcher.is_fallback());
    assert_eq!(watcher.fallback_error_count(), 1);
    assert!(!watcher.poll_fallback_changes());
    Ok(())
}

#[test]
fn backend_error_switches_to_stat_polling() -> Result {
    let dir = tempfile::tempdir()?;
    let telemetry = dir.path().join("cli-telemetry.json");
    let (mut watcher, woken) = watcher(dir.path());
    watcher.simulate_watch_error();
    woken.recv_timeout(Duration::from_secs(1))?;
    assert!(watcher.is_fallback());
    assert_eq!(watcher.fallback_error_count(), 1);
    assert!(!watcher.poll_fallback_changes());
    fs::write(&telemetry, "{}")?;
    assert!(watcher.poll_fallback_changes());
    assert!(!watcher.poll_fallback_changes());
    fs::remove_file(&telemetry)?;
    assert!(watcher.poll_fallback_changes());
    assert!(!watcher.poll_fallback_changes());
    Ok(())
}

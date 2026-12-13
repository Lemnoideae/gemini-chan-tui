//! C2: notification wakeups and the polling fallback, in a temporary directory.

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, mpsc},
    time::Duration,
};

use gc_tui::watch::{RuntimeWatcher, WatchWaker};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

fn temp(name: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("gc-tui-watch-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn waker() -> (WatchWaker, mpsc::Receiver<()>) {
    let (sender, receiver) = mpsc::channel();
    let wake: WatchWaker = Arc::new(move || {
        let _ = sender.send(());
    });
    (wake, receiver)
}

#[test]
fn watched_files_wake_and_others_do_not() -> Result {
    let dir = temp("notify")?;
    let (wake, woken) = waker();
    let watcher = RuntimeWatcher::new(&dir, wake);
    assert!(!watcher.is_fallback());
    fs::write(dir.join("unrelated.json"), "{}")?;
    assert!(woken.recv_timeout(Duration::from_millis(200)).is_err());
    fs::write(dir.join("state.json"), "{}")?;
    woken.recv_timeout(Duration::from_secs(5))?;
    // A burst is reported far fewer times than it has events.
    std::thread::sleep(Duration::from_millis(50));
    while woken.try_recv().is_ok() {}
    for _ in 0..50 {
        fs::write(dir.join("state.json"), "{}")?;
    }
    std::thread::sleep(Duration::from_millis(200));
    let reports = woken.try_iter().count();
    assert!((1..100).contains(&reports), "{reports}");
    // Reading raises no wakeup.
    fs::read(dir.join("state.json"))?;
    assert!(woken.recv_timeout(Duration::from_millis(200)).is_err());
    fs::remove_dir_all(&dir)?;
    Ok(())
}

#[test]
fn failures_fall_back_to_polling() -> Result {
    let dir = temp("fallback")?;
    let (wake, woken) = waker();
    let mut broken = RuntimeWatcher::new(&dir.join("absent"), Arc::clone(&wake));
    assert!(broken.is_fallback());
    assert_eq!(broken.fallback_error_count(), 1);
    assert!(!broken.poll_fallback_changes());

    let mut failing = RuntimeWatcher::new(&dir, wake);
    failing.simulate_watch_error();
    assert!(failing.is_fallback());
    assert_eq!(failing.fallback_error_count(), 1);
    woken.recv_timeout(Duration::from_secs(1))?;
    assert!(!failing.poll_fallback_changes());
    fs::write(dir.join("cli-telemetry.json"), "{}")?;
    assert!(failing.poll_fallback_changes());
    assert!(!failing.poll_fallback_changes());
    fs::remove_file(dir.join("cli-telemetry.json"))?;
    assert!(failing.poll_fallback_changes());
    fs::remove_dir_all(&dir)?;
    Ok(())
}

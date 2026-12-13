//! Signal watcher delivery, using signals raised at this process.
//!
//! One test only: every live watcher receives every signal of the process.
use std::{
    sync::{
        Arc,
        mpsc::{self, TryRecvError},
    },
    time::Duration,
};

use gc_tui::signals::{SignalEvent, SignalWatcher};
use signal_hook::{
    consts::{SIGHUP, SIGINT, SIGTERM, SIGWINCH},
    low_level::raise,
};

#[test]
fn watcher_should_deliver_wake_and_join_on_drop() -> anyhow::Result<()> {
    let (woken_tx, woken_rx) = mpsc::channel();
    let (watcher, events) = SignalWatcher::spawn(Some(Arc::new(move || {
        let _ = woken_tx.send(());
    })))?;
    for (signal, expected) in [
        (SIGWINCH, SignalEvent::Resize),
        (SIGINT, SignalEvent::Terminate(SIGINT)),
        (SIGTERM, SignalEvent::Terminate(SIGTERM)),
        (SIGHUP, SignalEvent::Terminate(SIGHUP)),
    ] {
        raise(signal)?;
        woken_rx.recv_timeout(Duration::from_secs(5))?;
        // The event is queued before the wake call.
        assert_eq!(events.try_recv(), Ok(expected));
    }
    drop(watcher);
    // The thread owns both senders, so a joined thread has closed both channels.
    assert_eq!(events.try_recv(), Err(TryRecvError::Disconnected));
    assert_eq!(woken_rx.try_recv(), Err(TryRecvError::Disconnected));
    Ok(())
}

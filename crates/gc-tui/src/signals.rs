//! Delivery of termination and resize signals to the event loop.

use std::{
    sync::{
        Arc,
        mpsc::{self, Receiver},
    },
    thread::{self, JoinHandle},
};

use signal_hook::{
    consts::{SIGHUP, SIGINT, SIGTERM, SIGWINCH},
    iterator::{Handle, Signals},
};

/// A signal the event loop reacts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalEvent {
    /// `SIGINT`, `SIGTERM` or `SIGHUP`, with the signal number.
    Terminate(i32),
    /// `SIGWINCH`.
    Resize,
}

/// Called on the watcher thread after an event is queued.
pub type SignalWaker = Arc<dyn Fn() + Send + Sync>;

/// A thread forwarding signals to a channel until dropped.
///
/// Dropping stops delivery but does not bring back the default signal actions: the
/// process ignores these signals afterwards. Keep the watcher until shutdown is done.
#[derive(Debug)]
pub struct SignalWatcher {
    handle: Handle,
    thread: Option<JoinHandle<()>>,
}

impl SignalWatcher {
    /// Register the handlers and start the watcher thread.
    ///
    /// # Errors
    /// Returns an error if a handler cannot be registered or the thread cannot be spawned.
    pub fn spawn(wake: Option<SignalWaker>) -> anyhow::Result<(Self, Receiver<SignalEvent>)> {
        let mut signals = Signals::new([SIGINT, SIGTERM, SIGHUP, SIGWINCH])?;
        let handle = signals.handle();
        let (sender, receiver) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("signal-watcher".into())
            .spawn(move || {
                for signal in signals.forever() {
                    let event = if signal == SIGWINCH {
                        SignalEvent::Resize
                    } else {
                        SignalEvent::Terminate(signal)
                    };
                    if sender.send(event).is_ok()
                        && let Some(wake) = &wake
                    {
                        wake();
                    }
                }
            })?;
        Ok((
            Self {
                handle,
                thread: Some(thread),
            },
            receiver,
        ))
    }
}

impl Drop for SignalWatcher {
    fn drop(&mut self) {
        self.handle.close();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

//! Nonblocking quota polling worker.
use super::{
    QuotaFetcher,
    quota_poller::{CurrentQuota, QuotaPollState},
};
use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

enum Message {
    Refresh,
    StartTimer(Instant),
    Stop,
}
/// Cross-thread notification that a quota update is ready for [`QuotaWorker::take_updates`].
///
/// It runs on the worker thread, so it should only wake the owner and return promptly.
pub type QuotaWaker = Arc<dyn Fn() + Send + Sync>;

struct Shared {
    state: Mutex<QuotaPollState>,
    updates: AtomicUsize,
    waker: Option<QuotaWaker>,
}
fn lock_state(shared: &Shared) -> MutexGuard<'_, QuotaPollState> {
    shared
        .state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
/// A quota poller whose fetches and periodic scheduling run off the caller's thread.
///
/// `take_updates` delivers notifications on the caller's thread; the engine must drain it
/// and invoke its update callback there. Dropping or disposing never joins a blocked fetch.
pub struct QuotaWorker {
    shared: Arc<Shared>,
    tx: Sender<Message>,
    interval: Duration,
}
impl QuotaWorker {
    /// Start a worker with an injected fetcher and clock. The fetcher may be absent.
    ///
    /// # Errors
    /// Returns an error if the interval is zero/invalid or the worker thread cannot be spawned.
    pub fn new(
        fetcher: Option<Box<dyn QuotaFetcher>>,
        enabled: bool,
        interval: Duration,
        clock: impl Fn() -> f64 + Send + 'static,
    ) -> io::Result<Self> {
        Self::new_with_waker(fetcher, enabled, interval, clock, None)
    }
    /// Like [`Self::new`], also calling `waker` after each published update.
    ///
    /// # Errors
    /// Returns an error if the interval is zero/invalid or the worker thread cannot be spawned.
    pub fn new_with_waker(
        fetcher: Option<Box<dyn QuotaFetcher>>,
        enabled: bool,
        interval: Duration,
        clock: impl Fn() -> f64 + Send + 'static,
        waker: Option<QuotaWaker>,
    ) -> io::Result<Self> {
        if interval.is_zero() || Instant::now().checked_add(interval).is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "quota interval must be positive",
            ));
        }
        let shared = Arc::new(Shared {
            state: Mutex::new(QuotaPollState::new(
                enabled,
                fetcher.is_some(),
                interval.as_secs_f64() * 1000.0,
            )),
            updates: AtomicUsize::new(0),
            waker,
        });
        let (tx, rx) = mpsc::channel();
        let worker = Arc::clone(&shared);
        thread::Builder::new()
            .name("quota-poller".into())
            .spawn(move || run(&worker, &rx, fetcher, interval, clock))?;
        Ok(Self {
            shared,
            tx,
            interval,
        })
    }
    /// Begin interval polling and an initial refresh, when enabled.
    pub fn start(&self) {
        let mut state = lock_state(&self.shared);
        let was_started = state.is_started();
        let fetch = state.start();
        let started = state.is_started();
        if started && !was_started {
            let _ = self
                .tx
                .send(Message::StartTimer(Instant::now() + self.interval));
        }
        if fetch {
            let _ = self.tx.send(Message::Refresh);
        }
    }
    /// Request a refresh; returns false if one is already in flight or no fetch is possible.
    #[must_use]
    pub fn refresh(&self) -> bool {
        let mut state = lock_state(&self.shared);
        if !state.begin_refresh() {
            return false;
        }
        if self.tx.send(Message::Refresh).is_err() {
            state.complete(None, 0.0);
            return false;
        }
        true
    }
    /// Read the current quota without waiting for an in-flight fetch.
    #[must_use]
    pub fn current(&self, now: f64) -> CurrentQuota {
        lock_state(&self.shared).current(now)
    }
    /// Whether a refresh is in flight.
    #[must_use]
    pub fn is_refreshing(&self) -> bool {
        lock_state(&self.shared).is_refreshing()
    }
    /// Drain update notifications. The engine invokes its callback once per returned notification.
    #[must_use]
    pub fn take_updates(&self) -> usize {
        self.shared.updates.swap(0, Ordering::AcqRel)
    }
    /// Prevent further refreshes and stop the timer. An in-flight fetch may finish in background.
    pub fn dispose(&self) {
        let mut state = lock_state(&self.shared);
        state.dispose();
        self.shared.updates.store(0, Ordering::Release);
        let _ = self.tx.send(Message::Stop);
    }
}
impl Drop for QuotaWorker {
    fn drop(&mut self) {
        self.dispose();
    }
}
fn run(
    shared: &Shared,
    rx: &Receiver<Message>,
    mut fetcher: Option<Box<dyn QuotaFetcher>>,
    interval: Duration,
    clock: impl Fn() -> f64,
) {
    let mut next: Option<Instant> = None;
    loop {
        let message = if let Some(deadline) = next {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(message) => Some(message),
                Err(_) => break,
            }
        };
        match message {
            Some(Message::Stop) => break,
            Some(Message::StartTimer(deadline)) => {
                next = Some(deadline);
                skip_elapsed_ticks(&mut next, interval);
            }
            Some(Message::Refresh) => {
                fetch_once(shared, fetcher.as_deref_mut(), &clock);
                skip_elapsed_ticks(&mut next, interval);
            }
            None => {
                skip_elapsed_ticks(&mut next, interval);
                let fetch = { lock_state(shared).begin_refresh() };
                if fetch {
                    fetch_once(shared, fetcher.as_deref_mut(), &clock);
                    skip_elapsed_ticks(&mut next, interval);
                }
            }
        }
    }
}
// Preserve the timer phase without replaying ticks coalesced into an in-flight fetch.
fn skip_elapsed_ticks(next: &mut Option<Instant>, interval: Duration) {
    skip_elapsed_ticks_at(next, interval, Instant::now());
}
fn skip_elapsed_ticks_at(next: &mut Option<Instant>, interval: Duration, now: Instant) {
    let Some(deadline) = *next else { return };
    if deadline > now {
        return;
    }
    let remainder = now.duration_since(deadline).as_nanos() % interval.as_nanos();
    let wait_ns = interval.as_nanos() - remainder;
    let (Ok(seconds), Ok(nanos)) = (
        u64::try_from(wait_ns / 1_000_000_000),
        u32::try_from(wait_ns % 1_000_000_000),
    ) else {
        *next = None;
        return;
    };
    *next = now.checked_add(Duration::new(seconds, nanos));
}
fn fetch_once(
    shared: &Shared,
    fetcher: Option<&mut (dyn QuotaFetcher + '_)>,
    clock: &impl Fn() -> f64,
) {
    let result = catch_unwind(AssertUnwindSafe(|| {
        fetcher.and_then(|fetcher| fetcher.fetch().ok())
    }))
    .ok()
    .flatten();
    let mut state = lock_state(shared);
    let published = state.complete(result, clock());
    if published {
        shared.updates.fetch_add(1, Ordering::Release);
    }
    // Unlock first so that the waker may read the worker without deadlocking.
    drop(state);
    if published && let Some(waker) = &shared.waker {
        let _ = catch_unwind(AssertUnwindSafe(|| waker()));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missed_ticks_keep_timer_phase() {
        let base = Instant::now();
        let mut next = Some(base + Duration::from_millis(100));
        skip_elapsed_ticks_at(
            &mut next,
            Duration::from_millis(100),
            base + Duration::from_millis(450),
        );
        assert_eq!(next, Some(base + Duration::from_millis(500)));
        skip_elapsed_ticks_at(
            &mut next,
            Duration::from_millis(100),
            base + Duration::from_millis(500),
        );
        assert_eq!(next, Some(base + Duration::from_millis(600)));
    }
}

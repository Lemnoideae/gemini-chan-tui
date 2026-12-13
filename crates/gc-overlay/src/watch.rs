//! Wakes the event loop when the runtime files change, falling back to `stat` polling when the
//! notification backend fails. Mirrors the TUI watcher, whose crate is frozen.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// Files whose changes matter.
pub const WATCHED_NAMES: [&str; 5] = [
    "state.json",
    "quota-snapshot.json",
    "cli-telemetry.json",
    "active-conversation.json",
    "custom-quotes.json",
];
/// Events closer together than this are reported once. The receiver must act no sooner than
/// this long after the report, so that it also sees the dropped ones.
pub const DEBOUNCE: Duration = Duration::from_millis(5);
/// How often to poll after the backend has failed.
pub const FALLBACK_POLL: Duration = Duration::from_millis(500);

/// Called on the watcher thread.
pub type WatchWaker = Arc<dyn Fn() + Send + Sync>;

type Stamp = (Option<SystemTime>, u64);

struct Shared {
    wake: WatchWaker,
    fallback: AtomicBool,
    errors: AtomicUsize,
    last_emit: Mutex<Option<Instant>>,
}

impl Shared {
    fn fail(&self) {
        self.errors.fetch_add(1, Ordering::SeqCst);
        self.fallback.store(true, Ordering::SeqCst);
        (self.wake)();
    }

    fn handle(&self, result: notify::Result<Event>) {
        let Ok(event) = result else {
            self.fail();
            return;
        };
        // Reading a file raises access events; reacting to them would loop.
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        let relevant = event.paths.is_empty()
            || event.paths.iter().any(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| WATCHED_NAMES.contains(&name))
            });
        if !relevant {
            return;
        }
        let mut last = self
            .last_emit
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if last.is_none_or(|at| at.elapsed() >= DEBOUNCE) {
            *last = Some(Instant::now());
            drop(last);
            (self.wake)();
        }
    }
}

/// A non-recursive watch of the runtime directory.
pub struct RuntimeWatcher {
    dir: PathBuf,
    shared: Arc<Shared>,
    stamps: [Stamp; 5],
    _watcher: Option<RecommendedWatcher>,
}

impl std::fmt::Debug for RuntimeWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuntimeWatcher")
            .field("dir", &self.dir)
            .field("fallback", &self.is_fallback())
            .finish_non_exhaustive()
    }
}

fn stamp(path: &Path) -> Stamp {
    fs::metadata(path).map_or((None, 0), |m| (m.modified().ok(), m.len()))
}

fn stamps(dir: &Path) -> [Stamp; 5] {
    WATCHED_NAMES.map(|name| stamp(&dir.join(name)))
}

impl RuntimeWatcher {
    /// Watch `dir`. A backend that cannot start leaves the watcher in fallback mode.
    #[must_use]
    pub fn new(dir: &Path, wake: WatchWaker) -> Self {
        let shared = Arc::new(Shared {
            wake,
            fallback: AtomicBool::new(false),
            errors: AtomicUsize::new(0),
            last_emit: Mutex::new(None),
        });
        let initial = stamps(dir);
        let handler = Arc::clone(&shared);
        let watcher = notify::recommended_watcher(move |result| handler.handle(result)).and_then(
            |mut watcher| {
                watcher.watch(dir, RecursiveMode::NonRecursive)?;
                Ok(watcher)
            },
        );
        let watcher = watcher.ok();
        if watcher.is_none() {
            // Nobody to wake yet: the caller reads `is_fallback` next.
            shared.errors.fetch_add(1, Ordering::SeqCst);
            shared.fallback.store(true, Ordering::SeqCst);
        }
        Self {
            dir: dir.to_path_buf(),
            shared,
            stamps: initial,
            _watcher: watcher,
        }
    }

    /// Whether the caller must poll.
    #[must_use]
    pub fn is_fallback(&self) -> bool {
        self.shared.fallback.load(Ordering::SeqCst)
    }

    /// How many times the backend has failed.
    #[must_use]
    pub fn fallback_error_count(&self) -> usize {
        self.shared.errors.load(Ordering::SeqCst)
    }

    /// Behave as if the backend had reported an error.
    pub fn simulate_watch_error(&self) {
        self.shared.fail();
    }

    /// Whether a watched file changed since the last call or construction.
    pub fn poll_fallback_changes(&mut self) -> bool {
        let current = stamps(&self.dir);
        let changed = current != self.stamps;
        self.stamps = current;
        changed
    }
}

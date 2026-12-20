//! Explicit construction of host-backed companion sources.
use super::{
    companion::{CONTEXT_POLL_MS, QuotaSource},
    context::ContextResolver,
    files::EngineFilePaths,
};
pub use crate::sources::quota_worker::QuotaWaker;
use crate::sources::{
    BackgroundTaskSource, GreetingClaim, PresenceSource, QuotaFetcher,
    api_value::BrainRoots,
    background::{BackgroundMonitor, host_probe},
    context::{reader::NoDatabase, source::HostContextSource},
    greeting::FileGreetingClaim,
    presence::{AntigravityDetector, scan_processes},
    quota_poller::CurrentQuota,
    quota_worker::QuotaWorker,
};
use std::{collections::BTreeMap, io, path::PathBuf, time::Duration};

/// The upstream quota polling interval, in milliseconds.
pub const DEFAULT_QUOTA_INTERVAL_MS: u64 = 15 * 60_000;

impl QuotaSource for QuotaWorker {
    fn current(&mut self, now: f64) -> CurrentQuota {
        QuotaWorker::current(self, now)
    }
    fn refresh(&mut self) {
        let _ = QuotaWorker::refresh(self);
    }
    fn take_updates(&mut self) -> usize {
        QuotaWorker::take_updates(self)
    }
    fn dispose(&mut self) {
        QuotaWorker::dispose(self);
    }
}

/// Host inputs are explicit: constructing a source never discovers HOME or environment implicitly.
pub struct HostSourceOptions {
    /// Companion runtime file paths.
    pub files: EngineFilePaths,
    /// Host home directory for context and executable discovery.
    pub home: PathBuf,
    /// Optional Antigravity executable-data directory.
    pub data_dir: Option<PathBuf>,
    /// Environment passed to the quota client, when enabled.
    pub environment: BTreeMap<String, String>,
    /// Optional absolute quota executable override.
    pub quota_executable: Option<PathBuf>,
    /// Time zone used to parse quota output.
    pub zone: jiff::tz::TimeZone,
    /// Enable the background quota worker and startup refresh.
    pub enable_quota_polling: bool,
    /// Polling interval; defaults to [`DEFAULT_QUOTA_INTERVAL_MS`] when absent.
    pub quota_interval: Option<Duration>,
    /// Optional injected fetcher, usable for manual refresh even when polling is disabled.
    /// If absent and polling is enabled, use the host quota client.
    pub fetcher: Option<Box<dyn QuotaFetcher>>,
    /// Explicit epoch-millisecond clock for worker completions.
    pub clock: Box<dyn Fn() -> f64 + Send>,
    /// Optional wakeup called on the worker thread after each published quota update.
    pub quota_waker: Option<QuotaWaker>,
}

/// Ready-to-install, replaceable host sources. Dropping a worker never joins an in-flight fetch.
pub struct EngineSources {
    pub(crate) presence: Box<dyn PresenceSource>,
    pub(crate) background: Box<dyn BackgroundTaskSource>,
    pub(crate) context: Box<dyn ContextResolver>,
    pub(crate) brains: BrainRoots,
    pub(crate) greeting: Box<dyn GreetingClaim>,
    pub(crate) quota: Option<Box<dyn QuotaSource>>,
}
impl EngineSources {
    /// Construct real host sources from explicit inputs. No quota command runs unless enabled.
    ///
    /// # Errors
    /// Returns an error for an invalid polling interval or worker-spawn failure.
    pub fn host(mut options: HostSourceOptions) -> io::Result<Self> {
        let quota = if options.enable_quota_polling || options.fetcher.is_some() {
            let fetcher = match options.fetcher.take() {
                Some(fetcher) => fetcher,
                #[cfg(unix)]
                None => host_fetcher(&options),
                #[cfg(not(unix))]
                None => {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "host quota client requires Unix",
                    ));
                }
            };
            let worker = QuotaWorker::new_with_waker(
                Some(fetcher),
                options.enable_quota_polling,
                options
                    .quota_interval
                    .unwrap_or(Duration::from_millis(DEFAULT_QUOTA_INTERVAL_MS)),
                options.clock,
                options.quota_waker,
            )?;
            if options.enable_quota_polling {
                worker.start();
            }
            Some(Box::new(worker) as Box<dyn QuotaSource>)
        } else {
            None
        };
        let greeting_path = options
            .files
            .hook
            .parent()
            .unwrap_or_else(|| std::path::Path::new(""))
            .join("routine-greetings.json");
        let brains = BrainRoots::Host {
            data_dir: options.data_dir.clone(),
            home: options.home.clone(),
        };
        let context = HostContextSource::<NoDatabase>::production(
            options.files.active_conversation.clone(),
            None,
            options.data_dir,
            options.home,
            CONTEXT_POLL_MS,
        );
        Ok(Self {
            presence: Box::new(AntigravityDetector::new(scan_processes, &[])),
            background: Box::new(BackgroundMonitor::new(host_probe)),
            context: Box::new(context),
            brains,
            greeting: Box::new(FileGreetingClaim::new(greeting_path, "desktop")),
            quota,
        })
    }
}
#[cfg(unix)]
fn host_fetcher(options: &HostSourceOptions) -> Box<dyn QuotaFetcher> {
    Box::new(crate::sources::quota_client::AgyQuotaFetcher::new(
        options.environment.clone(),
        &options.home,
        options.quota_executable.clone(),
        options.zone.clone(),
        None,
    ))
}

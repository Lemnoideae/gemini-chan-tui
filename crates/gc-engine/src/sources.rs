//! Host-dependent input boundaries and their standalone source implementations.

pub mod api_value;
pub mod background;
pub mod context;
pub mod context_dirs;
pub(crate) mod file_time;
pub mod greeting;
pub mod presence;
#[cfg(unix)]
pub mod quota_client;
pub mod quota_command;
#[cfg(unix)]
pub mod quota_exec;
pub mod quota_poller;
pub mod quota_worker;
pub mod runtime;

use serde_json::Value;

/// Detects whether the Antigravity process is running at the given epoch millisecond.
pub trait PresenceSource {
    /// Reads current presence, optionally considering hook and telemetry data.
    fn is_present(&mut self, now: f64, hook: Option<&Value>, telemetry: Option<&Value>) -> bool;
}

/// Detects background work using the current hook hint and presence state.
pub trait BackgroundTaskSource {
    /// Reads whether background tasks are active at the supplied time.
    fn is_active(&mut self, hint: Option<&Value>, present: bool, now: f64) -> bool;
}

/// Fetches quota data; the engine will run this source off the tick thread.
pub trait QuotaFetcher: Send {
    /// Performs one quota request.
    ///
    /// # Errors
    /// Returns a source-specific error if the request fails.
    fn fetch(&mut self) -> Result<Value, Box<dyn std::error::Error + Send + Sync>>;
}

/// Pull-based access to context summaries.
pub trait ContextSource {
    /// Selects and reads the current synthetic or host-backed context at `now`.
    fn read(&mut self, now: f64) -> Option<Value>;
}

/// Claims a daily routine greeting, with interprocess locking in the host implementation.
pub trait GreetingClaim {
    /// Returns true only when this caller successfully claims `scene` on `day`.
    fn claim(&mut self, day: &str, scene: &str) -> bool;
}

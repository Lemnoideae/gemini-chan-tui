//! Deterministic state machine for the asynchronous quota poller.
use crate::upstream::quota::fresh_quota;
use serde_json::Value;

/// Current visible quota and polling metadata.
#[derive(Clone, Debug, PartialEq)]
pub struct CurrentQuota {
    /// Last available quota while still fresh.
    pub quota: Option<Value>,
    /// Completion time of the last available refresh.
    pub quota_updated_at: Option<f64>,
    /// Whether the refresh interval has elapsed since the update.
    pub stale: bool,
}
#[derive(Debug, PartialEq, Eq)]
enum Lifecycle {
    Stopped,
    Started,
    Disposed,
}

/// State portion of the poller, independent of its background worker.
#[derive(Debug)]
pub struct QuotaPollState {
    last_quota: Option<Value>,
    last_updated_at: Option<f64>,
    refreshing: bool,
    lifecycle: Lifecycle,
    enabled: bool,
    has_fetcher: bool,
    interval: f64,
}
impl QuotaPollState {
    /// Create a poller state with optional automatic polling and fetcher availability.
    #[must_use]
    pub const fn new(enabled: bool, has_fetcher: bool, interval: f64) -> Self {
        Self {
            last_quota: None,
            last_updated_at: None,
            refreshing: false,
            lifecycle: Lifecycle::Stopped,
            enabled,
            has_fetcher,
            interval,
        }
    }
    /// Return a fresh snapshot without initiating work.
    #[must_use]
    pub fn current(&self, now: f64) -> CurrentQuota {
        if let (Some(quota), Some(updated)) = (&self.last_quota, self.last_updated_at) {
            let quota = fresh_quota(quota, updated, now);
            if quota.get("available") == Some(&Value::Bool(true)) {
                return CurrentQuota {
                    quota: Some(quota),
                    quota_updated_at: Some(updated),
                    stale: now - updated >= self.interval,
                };
            }
        }
        CurrentQuota {
            quota: None,
            quota_updated_at: None,
            stale: false,
        }
    }
    /// Request a refresh; returns true only when a new asynchronous fetch should start.
    pub fn begin_refresh(&mut self) -> bool {
        if !self.has_fetcher || self.lifecycle == Lifecycle::Disposed || self.refreshing {
            return false;
        }
        self.refreshing = true;
        true
    }
    /// Start interval polling once; returns true when an initial fetch should start.
    pub fn start(&mut self) -> bool {
        if !self.enabled || self.lifecycle != Lifecycle::Stopped || !self.has_fetcher {
            return false;
        }
        self.lifecycle = Lifecycle::Started;
        self.begin_refresh()
    }
    /// Settle an in-flight fetch; returns whether the update callback should be invoked.
    pub fn complete(&mut self, result: Option<Value>, done_at: f64) -> bool {
        if !self.refreshing {
            return false;
        }
        if let Some(result) = result
            && result.get("available").is_some_and(gc_core::js::truthy)
        {
            self.last_quota = Some(result);
            self.last_updated_at = Some(done_at);
        }
        self.refreshing = false;
        self.lifecycle != Lifecycle::Disposed
    }
    /// Stop future fetches; in-flight results may still settle without a callback.
    pub const fn dispose(&mut self) {
        self.lifecycle = Lifecycle::Disposed;
    }
    /// Whether interval polling has started.
    #[must_use]
    pub fn is_started(&self) -> bool {
        self.lifecycle == Lifecycle::Started
    }
    /// Whether a fetch is still in flight.
    #[must_use]
    pub const fn is_refreshing(&self) -> bool {
        self.refreshing
    }
}

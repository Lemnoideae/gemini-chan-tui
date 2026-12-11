//! Background-task monitoring with an injectable filesystem probe.
use super::BackgroundTaskSource;
use serde_json::Value;
use std::{fs, path::Path, time::UNIX_EPOCH};

/// Probe task log mtimes, then Linux open file descriptors, as the TUI does.
#[must_use]
pub fn probe_background_tasks(hint: Option<&str>, now: f64) -> bool {
    if let Some(directory) = hint.filter(|s| !s.is_empty())
        && let Ok(entries) = fs::read_dir(directory)
    {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !is_task_log(Path::new(name.as_ref())) {
                continue;
            }
            let age = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|time| now - time.as_secs_f64() * 1_000.0);
            if age.is_some_and(|age| (0.0..60_000.0).contains(&age)) {
                return true;
            }
        }
    }
    if cfg!(target_os = "linux")
        && let Ok(entries) = fs::read_dir("/proc")
    {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let pid = name.to_string_lossy();
            if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let Ok(fds) = fs::read_dir(entry.path().join("fd")) else {
                continue;
            };
            for fd in fds.flatten() {
                let Ok(path) = fs::read_link(fd.path()) else {
                    continue;
                };
                let path = path.to_string_lossy();
                let Some((parent, name)) = path.rsplit_once('/') else {
                    continue;
                };
                if parent.ends_with("/.system_generated/tasks")
                    && is_task_log(Path::new(name))
                    && hint.is_none_or(|h| h.is_empty() || path.starts_with(&format!("{h}/")))
                {
                    return true;
                }
            }
        }
    }
    false
}
/// Stateful background monitor; `probe` can be supplied by the embedding engine or tests.
pub struct BackgroundMonitor<P> {
    probe: P,
    check_interval: f64,
    idle_timeout: f64,
    grace: f64,
    started: f64,
    checked: f64,
    alive: bool,
    completed_start: f64,
}
impl<P: FnMut(Option<&str>, f64, f64) -> bool> BackgroundMonitor<P> {
    /// Create a monitor with the upstream intervals in milliseconds.
    pub const fn new(probe: P) -> Self {
        Self {
            probe,
            check_interval: 2_000.0,
            idle_timeout: 600_000.0,
            grace: 30_000.0,
            started: 0.0,
            checked: f64::NEG_INFINITY,
            alive: false,
            completed_start: -1.0,
        }
    }
    /// Override polling, timeout and stale-grace intervals.
    #[must_use]
    pub const fn with_intervals(mut self, check: f64, idle: f64, grace: f64) -> Self {
        self.check_interval = check;
        self.idle_timeout = idle;
        self.grace = grace;
        self
    }
}
impl<P: FnMut(Option<&str>, f64, f64) -> bool> BackgroundTaskSource for BackgroundMonitor<P> {
    fn is_active(&mut self, hint: Option<&Value>, present: bool, now: f64) -> bool {
        let event = hint.and_then(|v| v.get("event")).and_then(Value::as_str);
        let active = hint.and_then(|v| v.get("backgroundTasksActive"));
        let fully_idle = hint.and_then(|v| v.get("fullyIdle"));
        if !present
            || active == Some(&Value::Bool(false))
            || event == Some("SessionStart")
            || (event == Some("Stop") && fully_idle != Some(&Value::Bool(false)))
        {
            self.alive = false;
            if self.started != 0.0 {
                self.completed_start = self.started;
            }
            return false;
        }
        let start = hint
            .and_then(|v| v.get("backgroundStartedAt"))
            .and_then(Value::as_f64);
        if active.is_some_and(gc_core::js::truthy)
            && let Some(start) = start
            && start.partial_cmp(&self.completed_start) != Some(std::cmp::Ordering::Equal)
            && start.partial_cmp(&self.started) != Some(std::cmp::Ordering::Equal)
        {
            self.started = start;
            self.alive = true;
            self.checked = f64::NEG_INFINITY;
        }
        if !self.alive {
            return false;
        }
        if now - self.started >= self.idle_timeout {
            self.alive = false;
            self.completed_start = self.started;
            return false;
        }
        if now - self.checked >= self.check_interval {
            self.checked = now;
            let path = hint
                .and_then(|v| v.get("tasksDirHint"))
                .and_then(Value::as_str);
            if !(self.probe)(path, self.started, now) && now - self.started >= self.grace {
                self.alive = false;
                self.completed_start = self.started;
            }
        }
        self.alive
    }
}
/// Production probe callback suitable for [`BackgroundMonitor`].
#[must_use]
pub fn host_probe(hint: Option<&str>, _started: f64, now: f64) -> bool {
    probe_background_tasks(hint, now)
}
/// Whether a path has the expected task-log basename (useful for callers inspecting hints).
#[must_use]
pub fn is_task_log(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with("task-") && path.extension().is_some_and(|ext| ext == "log"))
}

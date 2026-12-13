//! Fingerprint-driven companion runtime file refresh.
use crate::sources::runtime::{ConversationSelection, read_active_conversation, read_hook_state};
use serde_json::Value;
use std::path::{Path, PathBuf};
/// File paths read by the companion engine.
#[derive(Debug, Clone)]
pub struct EngineFilePaths {
    /// Hook session state file.
    pub hook: PathBuf,
    /// Foreground conversation file.
    pub active_conversation: PathBuf,
    /// Telemetry file.
    pub telemetry: PathBuf,
    /// Optional quota snapshot file.
    pub quota_snapshot: Option<PathBuf>,
    /// Local hook hint file.
    pub hint: PathBuf,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Fingerprint {
    inode: u64,
    mtime: u64,
    size: u64,
}
#[cfg(unix)]
fn inode(metadata: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    metadata.ino()
}
#[cfg(not(unix))]
fn inode(_metadata: &std::fs::Metadata) -> u64 {
    0
}
fn fingerprint(path: &Path) -> Option<Fingerprint> {
    let meta = std::fs::metadata(path).ok()?;
    let millis = crate::sources::file_time::node_mtime_ms(meta.modified().ok()?);
    Some(Fingerprint {
        inode: inode(&meta),
        mtime: millis.to_bits(),
        size: meta.len(),
    })
}
#[derive(Debug, Default)]
pub(super) enum FingerprintCache {
    #[default]
    Unread,
    Read(Option<Fingerprint>),
}
pub(super) fn differs(stored: &mut FingerprintCache, path: Option<&Path>) -> bool {
    let current = path.and_then(fingerprint);
    let changed = !matches!(stored, FingerprintCache::Read(previous) if *previous == current);
    *stored = FingerprintCache::Read(current);
    changed
}
pub(super) fn read(path: Option<&Path>) -> Option<Value> {
    path.and_then(gc_core::json::read_json)
        .filter(|value| !value.is_null())
}
fn telemetry_id(value: Option<&Value>) -> Option<&str> {
    let tel = value?;
    tel.get("conversation_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            tel.get("session_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
        })
}
fn mismatched_idle(hook: Option<&Value>, telemetry: Option<&Value>) -> bool {
    let Some(tel) = telemetry else {
        return false;
    };
    let Some(state) = tel.get("agent_state").and_then(Value::as_str) else {
        return false;
    };
    if !matches!(
        gc_core::js::to_lower_case(gc_core::js::trim(state)).as_str(),
        "idle" | "waiting" | "ready"
    ) {
        return false;
    }
    hook.and_then(|h| h.get("conversationId"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .zip(telemetry_id(Some(tel)))
        .is_some_and(|(h, t)| h != t)
}
/// Mutable read-only view of hook, telemetry, quota snapshot and hint files.
#[derive(Debug)]
pub struct EngineFiles {
    paths: EngineFilePaths,
    hook_fp: FingerprintCache,
    snapshot_fp: FingerprintCache,
    telemetry_fp: FingerprintCache,
    hint_fp: FingerprintCache,
    /// Selected hook session.
    pub hook: Option<Value>,
    /// Last parsed telemetry payload.
    pub telemetry: Option<Value>,
    /// Last parsed quota snapshot.
    pub quota_snapshot: Option<Value>,
    /// Last parsed hook-hint document.
    pub hint_file: Option<Value>,
    /// Current conversation hint, refreshed separately on each tick.
    pub active_hint: Option<Value>,
    /// Most recent activity time tracked by file changes.
    pub last_activity: f64,
    last_hook_event: Option<String>,
    last_stop_event: Option<String>,
}
impl EngineFiles {
    /// Explicit configured runtime file paths.
    #[must_use]
    pub fn paths(&self) -> &EngineFilePaths {
        &self.paths
    }
    /// Start with no loaded files and an initial activity timestamp.
    #[must_use]
    pub fn new(paths: EngineFilePaths, now: f64) -> Self {
        Self {
            paths,
            hook_fp: FingerprintCache::Unread,
            snapshot_fp: FingerprintCache::Unread,
            telemetry_fp: FingerprintCache::Unread,
            hint_fp: FingerprintCache::Unread,
            hook: None,
            telemetry: None,
            quota_snapshot: None,
            hint_file: None,
            active_hint: None,
            last_activity: now,
            last_hook_event: None,
            last_stop_event: None,
        }
    }
    fn hook_for(&self, id: Option<&str>, now: f64) -> Option<Value> {
        let selected = id.map_or_else(
            || read_active_conversation(&self.paths.active_conversation, None, now),
            |id| ConversationSelection::Id(id.to_owned()),
        );
        read_hook_state(&self.paths.hook, &selected, now)
    }
    fn request_stop_refresh(&mut self) -> bool {
        let Some(hook) = self
            .hook
            .as_ref()
            .filter(|h| h.get("event").and_then(Value::as_str) == Some("Stop"))
        else {
            return false;
        };
        let key = hook
            .get("eventId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                hook.get("updatedAt")
                    .and_then(Value::as_f64)
                    .map(|n| format!("stop:{}", gc_core::js::number_to_string(n)))
            });
        if key.is_none() || key == self.last_stop_event {
            return false;
        }
        self.last_stop_event = key;
        true
    }
    /// Refresh changed files and return the number of new Stop-triggered quota requests.
    #[must_use]
    pub fn refresh(&mut self, now: f64) -> usize {
        let mut refresh = 0;
        if differs(&mut self.hook_fp, Some(&self.paths.hook)) {
            let id = if mismatched_idle(self.hook.as_ref(), self.telemetry.as_ref()) {
                self.hook
                    .as_ref()
                    .and_then(|h| h.get("conversationId"))
                    .and_then(Value::as_str)
            } else {
                telemetry_id(self.telemetry.as_ref())
            };
            self.hook = self.hook_for(id, now);
            if let Some(event) = self
                .hook
                .as_ref()
                .and_then(|h| h.get("eventId"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                && self.last_hook_event.as_deref() != Some(event)
            {
                self.last_hook_event = Some(event.to_owned());
                let at = self
                    .hook
                    .as_ref()
                    .and_then(|h| h.get("updatedAt"))
                    .and_then(Value::as_f64)
                    .filter(|n| *n != 0.0)
                    .unwrap_or(now);
                self.last_activity = self.last_activity.max(at);
            }
            refresh += usize::from(self.request_stop_refresh());
        }
        if differs(&mut self.snapshot_fp, self.paths.quota_snapshot.as_deref()) {
            self.quota_snapshot = read(self.paths.quota_snapshot.as_deref());
        }
        if differs(&mut self.telemetry_fp, Some(&self.paths.telemetry)) {
            self.telemetry = read(Some(&self.paths.telemetry));
            if let Some(at) = self
                .telemetry
                .as_ref()
                .and_then(|v| v.get("updatedAt"))
                .and_then(Value::as_f64)
                .filter(|n| *n != 0.0)
            {
                self.last_activity = self.last_activity.max(at);
            }
            let id = telemetry_id(self.telemetry.as_ref());
            if id.is_some() && !mismatched_idle(self.hook.as_ref(), self.telemetry.as_ref()) {
                self.hook = self.hook_for(id, now);
                refresh += usize::from(self.request_stop_refresh());
            }
        }
        refresh
    }
    /// Reload hints when needed and select the active conversation hint for this tick.
    pub fn refresh_hint(&mut self, now: f64) {
        if differs(&mut self.hint_fp, Some(&self.paths.hint)) {
            self.hint_file = read(Some(&self.paths.hint));
        }
        let id = self
            .hook
            .as_ref()
            .and_then(|h| h.get("conversationId"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.hint_file
                    .as_ref()
                    .and_then(|h| h.get("activeConversationId"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
            });
        self.active_hint = id
            .and_then(|id| self.hint_file.as_ref()?.get("conversations")?.get(id))
            .filter(|hint| {
                hint.get("updatedAt")
                    .and_then(Value::as_f64)
                    .is_some_and(|at| at.is_finite() && at <= now + 2000.0)
            })
            .cloned();
    }
}

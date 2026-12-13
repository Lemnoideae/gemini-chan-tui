//! Compose active-conversation selection with the cached host context reader.
use super::{
    reader::{ContextReader, DatabaseReader, NoDatabase},
    selection::{ContextSelector, ContextTarget},
};
use crate::sources::{
    ContextSource,
    runtime::{ConversationSelection, read_active_conversation, read_conversation_app_data},
};
use serde_json::Value;
use std::path::{Path, PathBuf};
/// Inputs supplied by the companion before reading context.
#[derive(Debug, Clone)]
pub struct ContextRequest {
    /// `Unspecified` reads the active-conversation file; `Empty` is explicitly empty.
    pub conversation: ConversationSelection,
    /// Current selected hook, used for foreground fallback and activity invalidation.
    pub hook: Option<Value>,
    /// Optional authoritative host app-data scope.
    pub app_data: Option<PathBuf>,
}
impl Default for ContextRequest {
    fn default() -> Self {
        Self {
            conversation: ConversationSelection::Unspecified,
            hook: None,
            app_data: None,
        }
    }
}
fn activity(hook: Option<&Value>) -> Option<&Value> {
    hook.and_then(|value| {
        value
            .get("eventId")
            .filter(|v| !v.is_null())
            .or_else(|| value.get("updatedAt"))
    })
}
/// Host-backed context source with injected database access and independent reader caches.
pub struct HostContextSource<D> {
    active_path: PathBuf,
    selector: ContextSelector,
    reader: ContextReader<D>,
    request: ContextRequest,
    last_target: Option<ContextTarget>,
}
impl<D: DatabaseReader> HostContextSource<D> {
    /// Create a context source with the same poll interval for selection and reading.
    #[must_use]
    pub fn new(
        active_path: PathBuf,
        directory: Option<PathBuf>,
        data_dir: Option<PathBuf>,
        home: PathBuf,
        poll_ms: f64,
        database: D,
    ) -> Self {
        Self {
            active_path,
            selector: ContextSelector::new(directory, data_dir, home.clone(), poll_ms),
            reader: ContextReader::new(home, poll_ms, database),
            request: ContextRequest::default(),
            last_target: None,
        }
    }
    /// Replace the inputs to be used for subsequent `ContextSource::read` calls.
    pub fn set_request(&mut self, request: ContextRequest) {
        self.request = request;
    }
    /// Most recently selected context target, if a read has occurred.
    #[must_use]
    pub fn last_target(&self) -> Option<&ContextTarget> {
        self.last_target.as_ref()
    }
    /// Select using the current request; an unspecified conversation consults the foreground lease.
    #[must_use]
    pub fn select(&mut self, now: f64) -> ContextTarget {
        let selection = match &self.request.conversation {
            ConversationSelection::Unspecified => {
                read_active_conversation(&self.active_path, self.request.hook.as_ref(), now)
            }
            explicit => explicit.clone(),
        };
        let reported = if self.request.app_data.is_none() {
            read_conversation_app_data(&self.active_path)
        } else {
            None
        };
        let scope = self.request.app_data.as_deref().or(reported.as_deref());
        self.selector
            .select(&selection, scope, activity(self.request.hook.as_ref()), now)
    }
    /// Read an already selected target with current activity and optional cache bypass.
    #[must_use]
    pub fn read_target(&mut self, target: &ContextTarget, now: f64, force: bool) -> Value {
        self.reader
            .read(target, activity(self.request.hook.as_ref()), now, force)
    }
    /// Path of the foreground-conversation file.
    #[must_use]
    pub fn active_path(&self) -> &Path {
        &self.active_path
    }
}
impl HostContextSource<NoDatabase> {
    /// Create the production source. SQLite metadata is intentionally unavailable in P3.
    #[must_use]
    pub fn production(
        active_path: PathBuf,
        directory: Option<PathBuf>,
        data_dir: Option<PathBuf>,
        home: PathBuf,
        poll_ms: f64,
    ) -> Self {
        Self::new(active_path, directory, data_dir, home, poll_ms, NoDatabase)
    }
}
impl<D: DatabaseReader> ContextSource for HostContextSource<D> {
    fn read(&mut self, now: f64) -> Option<Value> {
        let target = self.select(now);
        let result = self.read_target(&target, now, false);
        self.last_target = Some(target);
        Some(result)
    }
}

//! Select the context transcript scope and conversation.
use crate::sources::{
    context_dirs::{find_app_data_dirs, find_host_app_data},
    runtime::{ConversationSelection, is_conversation_id},
};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

/// The selected conversation and app-data scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextTarget {
    /// Unspecified, explicitly empty, or selected ID.
    pub conversation: ConversationSelection,
    /// Brain directory, if a candidate scope exists.
    pub brain: Option<PathBuf>,
    /// Host app-data directory, if a candidate scope exists.
    pub app_data_dir: Option<PathBuf>,
}
fn transcript_mtime(brain: &Path, id: &str) -> Option<SystemTime> {
    let logs = brain.join(id).join(".system_generated/logs");
    ["transcript_full.jsonl", "transcript.jsonl"]
        .iter()
        .filter_map(|name| {
            let meta = std::fs::metadata(logs.join(name)).ok()?;
            if !meta.is_file() {
                return None;
            }
            meta.modified().ok()
        })
        .max()
}
fn resolved_scope(app_data: Option<&Path>, data_dir: Option<&Path>) -> Option<PathBuf> {
    app_data
        .filter(|path| !path.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .or_else(|| find_host_app_data(data_dir))
}
struct LastScan {
    scope: Option<PathBuf>,
    activity: Option<Value>,
    at: f64,
    target: ContextTarget,
}
/// Selector with the upstream polling cache for implicit conversation scans.
pub struct ContextSelector {
    directory: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    home: PathBuf,
    poll_ms: f64,
    last: Option<LastScan>,
}
impl ContextSelector {
    /// Construct a selector with optional explicit brain and host executable-data paths.
    #[must_use]
    pub fn new(
        directory: Option<PathBuf>,
        data_dir: Option<PathBuf>,
        home: PathBuf,
        poll_ms: f64,
    ) -> Self {
        Self {
            directory,
            data_dir,
            home,
            poll_ms,
            last: None,
        }
    }
    /// Select a target. Activity is the producer's primitive event ID or timestamp.
    #[must_use]
    pub fn select(
        &mut self,
        selection: &ConversationSelection,
        app_data: Option<&Path>,
        activity: Option<&Value>,
        now: f64,
    ) -> ContextTarget {
        if !matches!(selection, ConversationSelection::Unspecified) {
            return select_context(
                selection,
                self.directory.as_deref(),
                app_data,
                self.data_dir.as_deref(),
                &self.home,
            );
        }
        let scope = resolved_scope(app_data, self.data_dir.as_deref());
        if let Some(last) = &self.last
            && last.scope == scope
            && last.activity.as_ref() == activity
            && now >= last.at
            && now - last.at < self.poll_ms
        {
            return last.target.clone();
        }
        let target = select_context(
            selection,
            self.directory.as_deref(),
            scope.as_deref(),
            self.data_dir.as_deref(),
            &self.home,
        );
        self.last = Some(LastScan {
            scope,
            activity: activity.cloned(),
            at: now,
            target: target.clone(),
        });
        target
    }
}
/// Select an explicit or newest transcript without applying the upstream polling cache.
///
/// `directory` overrides discovery with an explicit brain directory; `app_data` is
/// an authoritative host scope when present. Inputs are expected to be host paths.
#[must_use]
pub fn select_context(
    selection: &ConversationSelection,
    directory: Option<&Path>,
    app_data: Option<&Path>,
    data_dir: Option<&Path>,
    home: &Path,
) -> ContextTarget {
    if matches!(selection, ConversationSelection::Empty)
        || matches!(selection,ConversationSelection::Id(id) if !is_conversation_id(id))
    {
        return ContextTarget {
            conversation: ConversationSelection::Empty,
            brain: None,
            app_data_dir: None,
        };
    }
    let scope = resolved_scope(app_data, data_dir);
    let brains: Vec<(PathBuf, Option<PathBuf>)> = if let Some(brain) = directory {
        vec![(brain.to_path_buf(), brain.parent().map(Path::to_path_buf))]
    } else {
        let dirs = scope
            .as_ref()
            .map_or_else(|| find_app_data_dirs(data_dir, home), |s| vec![s.clone()]);
        dirs.into_iter()
            .map(|dir| (dir.join("brain"), Some(dir)))
            .collect()
    };
    if let ConversationSelection::Id(id) = selection {
        let source = brains
            .iter()
            .find(|(brain, _)| brain.join(id).is_dir())
            .or_else(|| brains.first());
        return ContextTarget {
            conversation: selection.clone(),
            brain: source.map(|(b, _)| b.clone()),
            app_data_dir: source.and_then(|(_, a)| a.clone()),
        };
    }
    let mut newest: Option<(SystemTime, String, PathBuf, Option<PathBuf>)> = None;
    for (brain, app_data) in brains {
        for entry in std::fs::read_dir(&brain)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let Some(id) = entry
                .file_name()
                .to_str()
                .filter(|id| is_conversation_id(id))
                .map(str::to_owned)
            else {
                continue;
            };
            let Some(mtime) = transcript_mtime(&brain, &id) else {
                continue;
            };
            if newest.as_ref().is_none_or(|(time, ..)| mtime > *time) {
                newest = Some((mtime, id, brain.clone(), app_data.clone()));
            }
        }
    }
    newest.map_or(
        ContextTarget {
            conversation: ConversationSelection::Unspecified,
            brain: None,
            app_data_dir: scope,
        },
        |(_, id, brain, app_data_dir)| ContextTarget {
            conversation: ConversationSelection::Id(id),
            brain: Some(brain),
            app_data_dir,
        },
    )
}

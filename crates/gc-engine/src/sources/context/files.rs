//! Read and merge the selected host transcript files.
use super::{
    selection::ContextTarget,
    transcript::{merge_steps, parse_steps},
};
use crate::sources::runtime::{ConversationSelection, is_conversation_id};
use serde_json::Value;
use std::{
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Transcript rows and source file modification time.
#[derive(Debug)]
pub struct TranscriptFiles {
    /// Merged full and compact transcript rows.
    pub steps: Vec<Value>,
    /// Maximum transcript modification time in epoch milliseconds, or zero.
    pub updated_at: f64,
}
struct File {
    path: PathBuf,
    mtime: f64,
}
fn millis(time: SystemTime) -> f64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_secs_f64() * 1000.0,
        Err(error) => -error.duration().as_secs_f64() * 1000.0,
    }
}
fn transcript(path: PathBuf) -> Option<File> {
    let metadata = std::fs::metadata(&path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    Some(File {
        path,
        mtime: millis(metadata.modified().ok()?),
    })
}
fn steps(file: Option<&File>) -> io::Result<Vec<Value>> {
    file.map_or_else(
        || Ok(Vec::new()),
        |file| std::fs::read(&file.path).map(|bytes| parse_steps(&String::from_utf8_lossy(&bytes))),
    )
}
/// Read valid transcript rows from a selected target.
///
/// # Errors
/// Returns a read error if a file disappears or becomes unreadable after metadata lookup;
/// the caller should retain the previous summary and retry as upstream does.
pub fn read_transcripts(target: &ContextTarget) -> io::Result<TranscriptFiles> {
    let (full, compact) = match (&target.conversation, target.brain.as_deref()) {
        (ConversationSelection::Id(id), Some(brain)) if is_conversation_id(id) => {
            let logs = brain.join(id).join(".system_generated/logs");
            (
                transcript(logs.join("transcript_full.jsonl")),
                transcript(logs.join("transcript.jsonl")),
            )
        }
        _ => (None, None),
    };
    let older = matches!((&full,&compact),(Some(full),Some(compact)) if compact.mtime<full.mtime);
    let updated_at = full
        .as_ref()
        .map_or(0.0, |file| file.mtime)
        .max(compact.as_ref().map_or(0.0, |file| file.mtime))
        .max(0.0);
    let full = steps(full.as_ref())?;
    let compact = steps(compact.as_ref())?;
    Ok(TranscriptFiles {
        steps: merge_steps(&full, &compact, older),
        updated_at,
    })
}
/// Read model text when the host state file exists.
///
/// # Errors
/// Returns a read error if the selected file disappears or is unreadable.
pub fn read_selected_model(app_data: &Path) -> io::Result<Option<String>> {
    let path = app_data.join("antigravity_state.pbtxt");
    if !path.is_file() {
        return Ok(None);
    }
    let content = std::fs::read(path)?;
    Ok(Some(super::model::selected_model(
        &String::from_utf8_lossy(&content),
    )))
}

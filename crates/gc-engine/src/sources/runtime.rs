//! Read-only upstream hook and foreground-conversation files.
use crate::upstream::pose_scheduler::leased_work;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Foreground selection has distinct absent and explicitly-empty states.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConversationSelection {
    /// No fresh selection or fallback was found.
    Unspecified,
    /// The foreground client explicitly selected no conversation.
    Empty,
    /// A validated foreground conversation ID.
    Id(String),
}
/// Upstream conversation ID syntax.
#[must_use]
pub fn is_conversation_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}
fn valid_id(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|id| is_conversation_id(id))
}
/// Read foreground selection, falling back to the hook's conversation when the lease is stale.
#[must_use]
pub fn read_active_conversation(
    path: &Path,
    hook: Option<&Value>,
    now: f64,
) -> ConversationSelection {
    let active = gc_core::json::read_json(path);
    if let Some(active) = active.as_ref() {
        let activated = active.get("activatedAt").and_then(Value::as_f64);
        let updated = active.get("updatedAt").and_then(Value::as_f64);
        if activated.is_some_and(f64::is_finite)
            && updated.is_some_and(|at| (0.0..5_000.0).contains(&(now - at)))
        {
            if let Some(id) = valid_id(active.get("conversationId")) {
                return ConversationSelection::Id(id.to_owned());
            }
            if active.get("conversationId") == Some(&Value::Null)
                && active.get("explicitEmpty") == Some(&Value::Bool(true))
            {
                return ConversationSelection::Empty;
            }
        }
    }
    valid_id(hook.and_then(|h| h.get("conversationId")))
        .map_or(ConversationSelection::Unspecified, |id| {
            ConversationSelection::Id(id.to_owned())
        })
}
/// Read an absolute app-data directory from a foreground report, regardless of lease age.
#[must_use]
pub fn read_conversation_app_data(path: &Path) -> Option<PathBuf> {
    let value = gc_core::json::read_json(path)?;
    let path = PathBuf::from(value.get("appDataDir")?.as_str()?);
    path.is_absolute().then_some(path)
}
fn active_sessions(stored: &Value, now: f64) -> Vec<(&str, &Value)> {
    let mut entries: Vec<(&str, &Value)> =
        if let Some(sessions) = stored.get("sessions").and_then(Value::as_object) {
            gc_core::json::js_entries(sessions)
                .into_iter()
                .map(|(id, state)| (id.as_str(), state))
                .collect()
        } else if stored.is_object() {
            vec![(valid_id(stored.get("conversationId")).unwrap_or(""), stored)]
        } else {
            Vec::new()
        };
    entries.retain(|(id, state)| {
        (id.is_empty() || is_conversation_id(id))
            && state
                .get("updatedAt")
                .and_then(Value::as_f64)
                .is_some_and(|at| at.is_finite() && now - at < 1_800_000.0)
    });
    entries.sort_by(|a, b| {
        let av =
            a.1.get("updatedAt")
                .and_then(Value::as_f64)
                .unwrap_or_default();
        let bv =
            b.1.get("updatedAt")
                .and_then(Value::as_f64)
                .unwrap_or_default();
        bv.total_cmp(&av)
    });
    entries
}
/// Count live work leases; malformed non-producer values safely count as inactive.
#[must_use]
pub fn count_running_hook_sessions(stored: &Value, now: f64) -> usize {
    active_sessions(stored, now)
        .into_iter()
        .filter(|(_, state)| {
            state
                .get("updatedAt")
                .and_then(Value::as_f64)
                .is_some_and(|at| at <= now)
                && leased_work(state, now).ok().flatten().is_some()
        })
        .count()
}
/// Select a hook session. `Unspecified` follows latest, `Empty` disables selection.
#[must_use]
pub fn select_hook_state(
    stored: &Value,
    selection: &ConversationSelection,
    now: f64,
) -> Option<Value> {
    if *selection == ConversationSelection::Empty {
        return None;
    }
    let entries = active_sessions(stored, now);
    if let ConversationSelection::Id(id) = selection {
        return entries
            .into_iter()
            .find(|(key, _)| *key == id)
            .map(|(_, v)| v.clone());
    }
    let latest = stored
        .get("latestConversationId")
        .filter(|v| !v.is_null())
        .or_else(|| stored.get("conversationId"))
        .and_then(Value::as_str)
        .unwrap_or("");
    entries
        .iter()
        .find(|(id, _)| *id == latest)
        .or_else(|| entries.first())
        .map(|(_, state)| (*state).clone())
}
/// Read hook state using a supplied foreground selection.
#[must_use]
pub fn read_hook_state(path: &Path, selection: &ConversationSelection, now: f64) -> Option<Value> {
    select_hook_state(&gc_core::json::read_json(path)?, selection, now)
}

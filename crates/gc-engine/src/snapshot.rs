//! Typed snapshot boundary. Metadata types are provisional until the corresponding port WPs.

use serde::Serialize;
use serde_json::Value;
use std::{path::PathBuf, sync::Arc};

/// Snapshot produced by an engine tick; JS's translation function is intentionally excluded.
#[derive(Clone, Debug, Serialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent observable flags mirror the JS snapshot contract"
)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Current skin identifier.
    pub active_skin_id: String,
    /// Available skin summaries.
    pub available_skins: Vec<Value>,
    /// Presence detector output.
    pub antigravity_running: bool,
    /// Explicit character visibility override.
    pub visibility_override: String,
    /// Whether the character is visible.
    pub character_visible: bool,
    /// Background task activity.
    pub background_tasks_active: bool,
    /// Active work category, if any.
    pub active_work_category: Option<String>,
    /// Whether a work event is active.
    pub is_agent_working: bool,
    /// Active pose identifier.
    pub pose: String,
    /// Scheduled next pose, if any.
    pub pending_pose: Option<String>,
    /// Scheduled frame paths, shared between ticks.
    pub pending_frame_paths: Arc<[PathBuf]>,
    /// Renderer-facing pose layout.
    pub pose_layout: Value,
    /// Current catalog action.
    pub action: Option<Value>,
    /// Localized pose label.
    pub pose_label: String,
    /// Currently displayed frame.
    pub frame_path: Option<PathBuf>,
    /// Active frame paths, shared between ticks.
    pub frame_paths: Arc<[PathBuf]>,
    /// Current frame index.
    pub frame_index: usize,
    /// Number of frames in the current pose.
    pub frame_count: usize,
    /// Current speech bubble.
    pub bubble: Option<Value>,
    /// Displayed context summary.
    pub context: Option<Value>,
    /// Displayed quota summary.
    pub quota: Value,
    /// API-equivalent cost estimate: provider, period, conversation and cycle.
    pub api_value: Value,
    /// Toy selection and playback state.
    pub toy: Value,
    /// Current model label.
    pub model_name: String,
    /// Current tool identifier.
    pub tool: Option<String>,
    /// Displayed character: `id`, effective `mode`, `name` and the playing `duet`.
    pub character: Value,
    /// Current engine configuration.
    pub config: Value,
    /// Whether the help panel is enabled.
    pub show_help: bool,
}

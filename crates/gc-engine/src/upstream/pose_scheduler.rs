//! Stateful pose scheduling for work-phase transitions.
use gc_frames::characters::CharacterId;
use serde_json::Value;
use std::collections::HashMap;

/// Minimum time to keep a displayed work pose.
pub const MIN_POSE_DWELL_MS: f64 = 5000.0;
/// Grace period before leaving work.
pub const WORK_TO_IDLE_HOLD_MS: f64 = 2200.0;
/// Duration of an ordinary work lease.
pub const WORK_LEASE_MS: f64 = 90_000.0;
/// Rotation duration for a work animation.
pub const WORK_POSE_MS: f64 = 5000.0;
fn pool(id: &str) -> Option<&'static [&'static str]> {
    match id {
        "thinking" => Some(&["thinking", "brainstorm", "notes", "holo_panels"]),
        "coding" => Some(&["coding", "holo_desk", "holo_panels", "thinking"]),
        "wrench" => Some(&["wrench", "holo_panels", "coding", "notes"]),
        "reading" => Some(&["reading", "notes", "thinking", "holo_panels"]),
        "searching" => Some(&["searching", "reading", "notes", "holo_panels"]),
        "holo_desk" => Some(&["holo_desk"]),
        "holo_panels" => Some(&["holo_panels"]),
        _ => None,
    }
}
/// The Gemini pools used when a rotation is supplied.
fn gemini_pool(phase: &str) -> &'static [&'static str] {
    match phase {
        "thinking" => &["thinking", "brainstorm", "thinking_chin", "notes"],
        "coding" | "holo_desk" => &["coding", "holo_desk", "coding_laptop", "holo_panels"],
        "wrench" => &["wrench", "running_console", "holo_desk", "running"],
        "reading" => &["reading", "reading_scroll", "holo_panels", "notes"],
        "searching" | "holo_panels" => &["searching", "reading", "holo_panels", "notes"],
        _ => &[],
    }
}
/// Claude-chan's pools; her holographic phases share the coding and searching clips.
fn claude_pool(phase: &str) -> &'static [&'static str] {
    match phase {
        "thinking" => &["thinking", "thinking_chin", "thinking_pace"],
        "coding" | "holo_desk" => &["coding", "coding_laptop", "coding_glasses"],
        "wrench" => &["running_progress", "running_console"],
        "reading" => &["reading", "reading_scroll", "reading_notes"],
        "searching" | "holo_panels" => &["searching", "reading_scroll", "reading_notes"],
        _ => &[],
    }
}
/// The older clip whose look a variation shares.
fn similar_source(id: &str) -> &str {
    match id {
        "thinking_chin" => "head_tilt_wait",
        "coding_laptop" => "coding",
        "running_console" => "running",
        "reading_scroll" => "notes",
        _ => id,
    }
}
/// The media behind each playable action, used to avoid showing the same clip twice in a row.
#[derive(Debug, Default, Clone)]
pub struct WorkRotation {
    character: CharacterId,
    media: HashMap<String, String>,
}
impl WorkRotation {
    /// Build from `(action id, media identity)` pairs; actions without media are omitted.
    #[must_use]
    pub fn new(media: impl IntoIterator<Item = (String, String)>) -> Self {
        Self::for_character(CharacterId::Gemini, media)
    }
    /// [`Self::new`] for a character's pools and clips.
    #[must_use]
    pub fn for_character(
        character: CharacterId,
        media: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        Self {
            character,
            media: media.into_iter().collect(),
        }
    }
    fn media(&self, id: &str) -> Option<&str> {
        self.media.get(id).map(String::as_str)
    }
    fn source(&self, id: &str) -> Option<&str> {
        let similar = match self.character {
            CharacterId::Gemini => similar_source(id),
            CharacterId::Claude => id,
        };
        self.media(similar).or_else(|| self.media(id))
    }
    fn pool<'a>(&self, phase: &'a str) -> Vec<&'a str> {
        let mut seen = Vec::new();
        let mut unique = Vec::new();
        let ids = match self.character {
            CharacterId::Gemini => gemini_pool(phase),
            CharacterId::Claude => claude_pool(phase),
        };
        for id in ids {
            if let Some(media) = self.media(id)
                && !seen.contains(&media)
            {
                seen.push(media);
                unique.push(*id);
            }
        }
        if unique.is_empty() {
            unique.push(phase);
        }
        unique
    }
}
/// Position in each pool and the last chosen work clip.
#[derive(Debug, Default, Clone)]
pub struct RotationCursor {
    cursor: HashMap<String, String>,
    last_media: Option<String>,
    last_source: Option<String>,
}
impl RotationCursor {
    /// The next clip for `phase` without moving the cursor. `previous` is the clip on screen;
    /// without it the last chosen clip is avoided.
    #[must_use]
    pub fn peek(&self, phase: &str, rotation: &WorkRotation, previous: Option<&str>) -> String {
        let pool = rotation.pool(phase);
        let start = self
            .cursor
            .get(phase)
            .and_then(|last| pool.iter().position(|id| *id == last))
            .map_or(0, |index| (index + 1) % pool.len());
        let (media, source) = previous.map_or(
            (self.last_media.as_deref(), self.last_source.as_deref()),
            |id| (rotation.media(id), rotation.source(id)),
        );
        let ordered = pool[start..].iter().chain(&pool[..start]);
        let mut different = ordered.filter(|id| rotation.media(id) != media);
        let first = different.clone().next();
        different
            .find(|id| rotation.source(id) != source)
            .or(first)
            .copied()
            .unwrap_or(pool[start])
            .to_owned()
    }
    /// Choose the next clip for `phase` and remember it.
    pub fn choose(
        &mut self,
        phase: &str,
        rotation: &WorkRotation,
        previous: Option<&str>,
    ) -> String {
        let next = self.peek(phase, rotation, previous);
        self.cursor.insert(phase.to_owned(), next.clone());
        self.last_media = rotation.media(&next).map(str::to_owned);
        self.last_source = rotation.source(&next).map(str::to_owned);
        next
    }
}
/// Whether a pose is a work phase.
#[must_use]
pub fn is_work_phase(id: &str) -> bool {
    pool(id).is_some()
}
/// Map a hook tool name to its work phase.
#[must_use]
pub fn tool_work_phase(tool: &str) -> &'static str {
    if ["write", "edit", "patch"].iter().any(|s| tool.contains(s))
        || matches!(
            tool,
            "replace_file_content"
                | "multi_replace_file_content"
                | "create_file"
                | "delete_file"
                | "delete_files"
        )
    {
        "coding"
    } else if ["exec", "run_", "command_", "shell", "terminal"]
        .iter()
        .any(|s| tool.starts_with(s))
        || tool == "send_command_input"
    {
        "wrench"
    } else if matches!(
        tool,
        "view_file" | "view_code_item" | "lookup_skills" | "get_skill_resources" | "quick_outline"
    ) || ["read_", "list_", "open_url", "open_page"]
        .iter()
        .any(|s| tool.starts_with(s))
        || tool.contains("browse")
        || tool.contains("webfetch")
    {
        "reading"
    } else if ["search", "grep", "find", "glob", "query"]
        .iter()
        .any(|s| tool.contains(s))
        || tool == "call_mcp_tool"
    {
        "searching"
    } else {
        "thinking"
    }
}
/// Resolve a persisted hook's work phase.
///
/// # Errors
/// Propagates JavaScript string conversion errors for malformed tool values.
pub fn hook_work_phase(hook: &Value) -> Result<Option<Value>, gc_core::js::TypeError> {
    let Some(phase) = hook
        .get("resumeState")
        .filter(|v| !v.is_null())
        .or_else(|| hook.get("state"))
    else {
        return Ok(None);
    };
    if phase.as_str() == Some("running") {
        Ok(Some(Value::String("wrench".into())))
    } else if phase.as_str() == Some("sweat") {
        let tool = match hook
            .get("tool")
            .filter(|v| !v.is_null())
            .or_else(|| hook.get("errorTool").filter(|v| !v.is_null()))
        {
            Some(value) => gc_core::js::to_string(value)?,
            None => String::new(),
        };
        Ok(Some(Value::String(tool_work_phase(&tool).into())))
    } else if is_work_phase(&gc_core::js::to_string(phase)?) {
        Ok(Some(phase.clone()))
    } else {
        Ok(None)
    }
}
/// Determine whether a hook's work lease is still active.
///
/// # Errors
/// Propagates JavaScript numeric conversion errors.
pub fn leased_work(hook: &Value, now: f64) -> Result<Option<Value>, gc_core::js::TypeError> {
    let Some(phase) = hook_work_phase(hook)? else {
        return Ok(None);
    };
    if hook.get("event").and_then(Value::as_str) == Some("Stop")
        || hook.get("turnId") == Some(&Value::Null)
    {
        return Ok(None);
    }
    let updated = match hook.get("updatedAt") {
        Some(v) => gc_core::js::to_number(v)?,
        None => f64::NAN,
    };
    Ok((now - updated
        < if phase.as_str() == Some("wrench") {
            180_000.0
        } else {
            WORK_LEASE_MS
        })
    .then_some(phase))
}
/// Whether a hook is in its recovery window.
///
/// # Errors
/// Propagates JavaScript numeric conversion errors.
pub fn is_work_recovering(hook: &Value, now: f64) -> Result<bool, gc_core::js::TypeError> {
    let n = |key| match hook.get(key) {
        Some(v) => gc_core::js::to_number(v),
        None => Ok(f64::NAN),
    };
    Ok(n("recoveryUntil")? > now
        && n("errorUntil")?.partial_cmp(&now) != Some(std::cmp::Ordering::Greater))
}
/// Mutable work pose scheduler.
#[derive(Debug)]
pub struct PoseScheduler {
    pose: String,
    phase: Option<String>,
    shown_at: f64,
    rotate_at: f64,
    idle_at: Option<f64>,
    cursor: RotationCursor,
}
impl Default for PoseScheduler {
    fn default() -> Self {
        Self {
            pose: "idle".into(),
            phase: None,
            shown_at: f64::NEG_INFINITY,
            rotate_at: f64::NAN,
            idle_at: None,
            cursor: RotationCursor::default(),
        }
    }
}
impl PoseScheduler {
    fn show(&mut self, next: &str, now: f64) {
        if self.pose != next {
            self.shown_at = now;
        }
        self.pose = next.into();
    }
    fn enter(&mut self, next: &str, now: f64, rotation: Option<&WorkRotation>) {
        self.phase = Some(next.into());
        self.rotate_at = now + WORK_POSE_MS;
        self.shown_at = now;
        match rotation {
            Some(rotation) => {
                let pose = self.cursor.choose(next, rotation, None);
                self.show(&pose, now);
            }
            None => self.show(next, now),
        }
    }
    /// Advance the scheduler. `work` overrides the default phase inferred from `next`.
    pub fn advance(
        &mut self,
        next: &str,
        now: f64,
        work: Option<&str>,
        immediate: bool,
        recovering: bool,
    ) -> &str {
        self.advance_rotating(next, now, work, immediate, recovering, None)
    }
    /// Restart the work cycle after a foreground clip covered the work pose.
    pub fn cover(&mut self) {
        self.phase = None;
        self.idle_at = None;
    }
    /// [`Self::advance`] with the character's media rotation.
    pub fn advance_rotating(
        &mut self,
        next: &str,
        now: f64,
        work: Option<&str>,
        immediate: bool,
        recovering: bool,
        rotation: Option<&WorkRotation>,
    ) -> &str {
        if immediate
            || (work.is_none()
                && matches!(
                    next,
                    "error" | "done" | "proud" | "spin" | "wave" | "reset_hype"
                ))
        {
            self.phase = None;
            self.idle_at = None;
            self.show(next, now);
            return &self.pose;
        }
        let Some(work) = work else {
            if self.phase.is_some() {
                let idle_at = *self.idle_at.get_or_insert(now);
                if now - idle_at < WORK_TO_IDLE_HOLD_MS || now - self.shown_at < MIN_POSE_DWELL_MS {
                    return &self.pose;
                }
                self.phase = None;
                self.idle_at = None;
            }
            self.show(next, now);
            return &self.pose;
        };
        self.idle_at = None;
        if recovering {
            self.phase = None;
            self.show("sweat", now);
            return &self.pose;
        }
        if self.phase.is_none() {
            self.enter(work, now, rotation);
            return &self.pose;
        }
        if self.phase.as_deref() != Some(work) {
            if now - self.shown_at >= MIN_POSE_DWELL_MS {
                self.enter(work, now, rotation);
            }
            return &self.pose;
        }
        if now >= self.rotate_at
            && now - self.shown_at >= MIN_POSE_DWELL_MS
            && let Some(rotation) = rotation
        {
            self.rotate_at = now + WORK_POSE_MS;
            let pose = self.cursor.choose(work, rotation, Some(&self.pose));
            self.show(&pose, now);
            return &self.pose;
        }
        if now >= self.rotate_at
            && now - self.shown_at >= MIN_POSE_DWELL_MS
            && let Some(pool) = pool(work)
        {
            let index = pool
                .iter()
                .position(|id| *id == self.pose)
                .map_or(0, |i| (i + 1) % pool.len());
            self.rotate_at = now + WORK_POSE_MS;
            self.show(pool[index], now);
        }
        &self.pose
    }
}

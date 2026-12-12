//! Stateful pose scheduling for work-phase transitions.
use serde_json::Value;

/// Minimum time to keep a displayed work pose.
pub const MIN_POSE_DWELL_MS: f64 = 2800.0;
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
}
impl Default for PoseScheduler {
    fn default() -> Self {
        Self {
            pose: "idle".into(),
            phase: None,
            shown_at: f64::NEG_INFINITY,
            rotate_at: f64::NAN,
            idle_at: None,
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
    fn enter(&mut self, next: &str, now: f64) {
        self.phase = Some(next.into());
        self.rotate_at = now + WORK_POSE_MS;
        self.show(next, now);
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
                if now - idle_at < WORK_TO_IDLE_HOLD_MS {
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
            self.enter(work, now);
            return &self.pose;
        }
        if self.phase.as_deref() != Some(work) {
            if now - self.shown_at >= MIN_POSE_DWELL_MS {
                self.enter(work, now);
            }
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

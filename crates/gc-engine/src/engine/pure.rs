//! Independent pure helpers from `state.mjs`.
use serde_json::{Value, json};

/// Resolve a positive finite bubble duration, defaulting to 6,200 ms.
#[must_use]
pub fn bubble_duration(value: Option<&Value>) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|duration| duration.is_finite() && *duration > 0.0)
        .unwrap_or(6_200.0)
}

/// A missing bubble or a non-finite expiration is expired; the boundary is inclusive.
#[must_use]
pub fn bubble_expired(bubble: Option<&Value>, now: f64) -> bool {
    bubble
        .and_then(|value| value.get("expiresAt"))
        .and_then(Value::as_f64)
        .is_none_or(|expires| !expires.is_finite() || expires <= now)
}

/// Filter ambient actions that are not work-group actions.
#[must_use]
pub fn filter_idle_ambient_actions(actions: &[Value]) -> Vec<Value> {
    actions
        .iter()
        .filter(|a| {
            a.get("idleAmbient") == Some(&Value::Bool(true))
                && a.get("group").and_then(Value::as_str) != Some("work")
        })
        .cloned()
        .collect()
}
fn js_strict_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(_) | Value::Object(_), _) | (_, Value::Array(_) | Value::Object(_)) => false,
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => a == b,
    }
}
/// Whether explicit idle telemetry supersedes older hook work.
#[must_use]
pub fn is_telemetry_cancelling_hook_work(hook: &Value, telemetry: &Value) -> bool {
    if !gc_core::js::truthy(hook) || !gc_core::js::truthy(telemetry) {
        return false;
    }
    let Some(state) = telemetry.get("agent_state").and_then(Value::as_str) else {
        return false;
    };
    if !matches!(
        gc_core::js::to_lower_case(gc_core::js::trim(state)).as_str(),
        "idle" | "waiting" | "ready"
    ) {
        return false;
    }
    let (Some(h), Some(t)) = (
        hook.get("updatedAt").and_then(Value::as_f64),
        telemetry.get("updatedAt").and_then(Value::as_f64),
    ) else {
        return false;
    };
    if !h.is_finite() || !t.is_finite() || t <= h {
        return false;
    }
    let tel = telemetry
        .get("conversation_id")
        .filter(|v| gc_core::js::truthy(v))
        .or_else(|| {
            telemetry
                .get("session_id")
                .filter(|v| gc_core::js::truthy(v))
        });
    let hook = hook
        .get("conversationId")
        .filter(|v| gc_core::js::truthy(v));
    match (tel, hook) {
        (Some(a), Some(b)) => js_strict_equal(a, b),
        _ => true,
    }
}
/// Frame alignment and clipping metadata.
#[must_use]
pub fn pose_layout(pose: &str, frame_meta: Option<&Value>) -> Value {
    let default = json!({"width":256,"height":256,"cropKind":"square"});
    let meta = frame_meta.unwrap_or(&default);
    let edge = pose == "edge_peek";
    let mut out = serde_json::Map::new();
    out.insert("align".into(), json!(if edge { "right" } else { "center" }));
    let ratio = if edge {
        if meta.get("cropKind").and_then(Value::as_str) == Some("wide") {
            json!(0.25)
        } else {
            json!(0.2)
        }
    } else {
        json!(0)
    };
    out.insert("clipRightRatio".into(), ratio);
    if let Some(w) = meta.get("width") {
        out.insert("srcWidth".into(), w.clone());
    }
    if let Some(h) = meta.get("height") {
        out.insert("srcHeight".into(), h.clone());
    }
    Value::Object(out)
}
/// Tracks the active turn's token baseline for completion rewards.
#[derive(Debug, Default)]
pub struct TokenReward {
    baseline: Option<(Value, Value, f64)>,
}
impl TokenReward {
    /// Consume a hook/context observation; returns true once when the token delta reaches 15,000.
    pub fn update(&mut self, input: &Value) -> bool {
        let conversation = input.get("conversationId").unwrap_or(&Value::Null);
        if self
            .baseline
            .as_ref()
            .is_some_and(|(_, id, _)| !js_strict_equal(id, conversation))
        {
            self.baseline = None;
        }
        let context = input.get("context").unwrap_or(&Value::Null);
        let Some(context_conversation) = context.get("conversationId") else {
            return false;
        };
        let Some(tokens) = context
            .get("usedTokens")
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite())
        else {
            return false;
        };
        if !gc_core::js::truthy(conversation)
            || !js_strict_equal(context_conversation, conversation)
        {
            return false;
        }
        if let Some(turn) = input.get("turnId").filter(|v| gc_core::js::truthy(v))
            && self
                .baseline
                .as_ref()
                .is_none_or(|(old, _, _)| !js_strict_equal(old, turn))
        {
            self.baseline = Some((turn.clone(), conversation.clone(), tokens));
        }
        let Some(completed) = input
            .get("completedTurnId")
            .filter(|v| gc_core::js::truthy(v))
        else {
            return false;
        };
        if input.get("state").and_then(Value::as_str) == Some("error") {
            return false;
        }
        let Some((turn, _, baseline)) = &self.baseline else {
            return false;
        };
        if !js_strict_equal(turn, completed) || tokens - baseline < 15_000.0 {
            return false;
        }
        self.baseline = None;
        true
    }
}
/// Select the terminal renderer from environment values.
#[must_use]
pub fn default_renderer(env: &Value) -> &'static str {
    if env.get("HERDR_ENV").and_then(Value::as_str) == Some("1")
        || env.get("KITTY_WINDOW_ID").is_some_and(gc_core::js::truthy)
    {
        return "kitty";
    }
    let term = env
        .get("TERM_PROGRAM")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    if ["ghostty", "herdr", "kitty", "wezterm"]
        .iter()
        .any(|item| term.contains(item))
    {
        "kitty"
    } else {
        "halfblock"
    }
}

//! Small companion-engine source arbitration helpers.
use super::{fast_scheduler, pure::is_telemetry_cancelling_hook_work, telemetry::compact_tokens};
use serde_json::{Value, json};
/// Convert an available context-source summary to the companion's fallback context view.
///
/// Source summaries are expected to contain producer-shaped numeric token fields.
#[must_use]
pub fn fallback_context(context: Option<&Value>, selected_id: Option<&Value>) -> Option<Value> {
    let ctx = context.filter(|v| v.get("available").is_some_and(gc_core::js::truthy))?;
    let get = |key| ctx.get(key).filter(|v| gc_core::js::truthy(v));
    let used = get("usedTokens").cloned().unwrap_or(json!(0));
    let limit = get("limit").cloned().unwrap_or(json!(0));
    let percent = get("percent").and_then(Value::as_f64).unwrap_or(0.0);
    let conversation = get("conversationId")
        .or_else(|| selected_id.filter(|v| gc_core::js::truthy(v)))
        .cloned();
    let used_text = get("usedLabel")
        .cloned()
        .unwrap_or_else(|| json!(compact_tokens(used.as_f64().unwrap_or(0.0))));
    let limit_text = get("limitLabel").cloned().unwrap_or_else(|| {
        if gc_core::js::truthy(&limit) {
            json!(compact_tokens(limit.as_f64().unwrap_or(0.0)))
        } else {
            json!("?")
        }
    });
    let hit = ctx
        .get("cacheHitPercent")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map(gc_core::js::math_round);
    Some(
        json!({"available":true,"conversationId":conversation,"used":used,"limit":limit,
        "percent":gc_core::js::math_round(percent),"usedText":used_text,"limitText":limit_text,
        "cacheHitPct":hit,"modelName":get("modelLabel").cloned()}),
    )
}
/// Telemetry work pose while its update remains within the 15-second window.
#[must_use]
pub fn active_telemetry_state(telemetry: Option<&Value>, now: f64) -> Option<&'static str> {
    let telemetry = telemetry?;
    let state = match telemetry.get("agent_state").and_then(Value::as_str) {
        Some("tool_use" | "working") => "thinking",
        Some("error") => "error",
        Some("reviewing") => "reading",
        _ => return None,
    };
    let updated = telemetry
        .get("updatedAt")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())?;
    (now - updated < 15_000.0).then_some(state)
}
/// Resolve a leased hook work phase against background activity, telemetry and the active hint.
///
/// `leased_work` is obtained from the pinned plugin adapter before calling this helper.
#[must_use]
pub fn active_hook_work(
    leased_work: Option<&Value>,
    hook: Option<&Value>,
    telemetry: Option<&Value>,
    hint: Option<&Value>,
    background_active: bool,
) -> Option<Value> {
    if background_active {
        return Some(json!("running"));
    }
    let work = leased_work.filter(|v| gc_core::js::truthy(v))?;
    if is_telemetry_cancelling_hook_work(
        hook.unwrap_or(&Value::Null),
        telemetry.unwrap_or(&Value::Null),
    ) {
        return None;
    }
    let hook_at = hook
        .and_then(|h| h.get("updatedAt"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    if let Some(hint) = hint
        && hint
            .get("updatedAt")
            .and_then(Value::as_f64)
            .is_some_and(|at| at >= hook_at - 2000.0)
        && let Some(phase) = hint
            .get("phase")
            .and_then(Value::as_str)
            .filter(|s| fast_scheduler::pool(s).is_some())
    {
        return Some(json!(phase));
    }
    Some(work.clone())
}
/// Whether automatic task poses should override a pinned sleeping pose.
#[must_use]
pub fn should_follow_task(
    auto_mode: bool,
    pinned: Option<&str>,
    work: Option<&Value>,
    telemetry_state: Option<&str>,
) -> bool {
    auto_mode
        || (pinned == Some("sleeping")
            && (work.is_some_and(gc_core::js::truthy)
                || telemetry_state.is_some_and(|s| !s.is_empty() && s != "error")))
}

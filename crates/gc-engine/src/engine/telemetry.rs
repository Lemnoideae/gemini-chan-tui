//! Context telemetry normalization from the companion engine.
use serde_json::{Value, json};
fn finite(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite())
}
fn token(value: Option<&Value>) -> f64 {
    finite(value).unwrap_or(0.0)
}
pub(crate) fn compact_tokens(n: f64) -> String {
    if !n.is_finite() || n < 0.0 {
        return "0".into();
    }
    if n >= 1_000_000.0 {
        return format!("{}M", gc_core::js::to_fixed(n / 1_000_000.0, 1));
    }
    if n >= 1_000.0 {
        return format!(
            "{}k",
            gc_core::js::to_fixed(n / 1_000.0, usize::from(n < 100_000.0))
        );
    }
    gc_core::js::number_to_string(gc_core::js::math_round(n))
}
/// Map a producer-shaped statusline telemetry context to the companion's context view.
///
/// Token fields are expected to be finite JSON numbers. Invalid optional fields are
/// treated as zero rather than applying JavaScript string concatenation.
#[must_use]
pub fn parse_context(telemetry: &Value) -> Option<Value> {
    let cw = telemetry.get("context_window")?;
    if !cw.is_object() && !cw.is_array() {
        return None;
    }
    let limit = finite(cw.get("context_window_size"))
        .filter(|n| *n > 0.0)
        .unwrap_or(0.0);
    let usage = cw.get("current_usage");
    let used = if let Some(input) = finite(usage.and_then(|v| v.get("input_tokens"))) {
        input
            + token(usage.and_then(|v| v.get("cache_read_input_tokens")))
            + token(usage.and_then(|v| v.get("cache_creation_input_tokens")))
            + token(usage.and_then(|v| v.get("output_tokens")))
    } else if let Some(total) = finite(cw.get("total_input_tokens")) {
        total + token(cw.get("total_output_tokens"))
    } else if let Some(percent) = finite(cw.get("used_percentage")).filter(|_| limit > 0.0) {
        gc_core::js::math_round((percent / 100.0) * limit)
    } else {
        0.0
    };
    let reported = finite(cw.get("used_percentage"));
    let percentage = reported
        .map(|v| v.clamp(0.0, 100.0))
        .or_else(|| (limit > 0.0).then_some(((used / limit) * 100.0).clamp(0.0, 100.0)));
    let cached = finite(usage.and_then(|v| v.get("cache_read_input_tokens"))).and_then(|read| {
        let total = token(usage.and_then(|v| v.get("input_tokens"))) + read;
        (total > 0.0).then(|| gc_core::js::math_round(read / total * 100.0))
    });
    let conversation = telemetry
        .get("conversation_id")
        .filter(|v| gc_core::js::truthy(v))
        .or_else(|| {
            telemetry
                .get("session_id")
                .filter(|v| gc_core::js::truthy(v))
        })
        .cloned();
    Some(
        json!({"available":percentage.is_some()||used>0.0,"used":used,"limit":limit,
        "percent":percentage.map_or(0.0,gc_core::js::math_round),"usedText":compact_tokens(used),
        "limitText":if limit>0.0 {compact_tokens(limit)}else{"?".to_owned()},"cacheHitPct":cached,"conversationId":conversation}),
    )
}

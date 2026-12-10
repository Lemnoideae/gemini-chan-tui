//! Formatting helpers for quota display.
use super::i18n;
use serde_json::json;

/// Format a fraction with JavaScript rounding and number rendering.
#[must_use]
pub fn format_percent(fraction: f64) -> String {
    format!(
        "{}%",
        gc_core::js::number_to_string(gc_core::js::math_round((fraction + f64::EPSILON) * 100.0))
    )
}
/// Format a countdown from an already parsed timestamp.
///
/// Returns `None` for an unsupported language. Parsing JS date strings is a separate pending adapter.
///
/// # Errors
/// Propagates interpolation conversion errors.
pub fn format_countdown_ms(
    target: f64,
    now: f64,
    language: &str,
) -> Result<Option<String>, gc_core::js::TypeError> {
    if !target.is_finite() {
        return Ok(None);
    }
    let remaining = target - now;
    if remaining <= 0.0 {
        return i18n::t(language, "Reset due", &serde_json::Value::Null).map(Some);
    }
    let minutes = (remaining / 60_000.0).floor();
    let hours = (minutes / 60.0).floor();
    let days = (hours / 24.0).floor();
    let (units, short) = match language {
        "en" => (["d", "h", "m"], "<1m"),
        "zh" => ([" 天", " 小时", " 分钟"], "不到 1 分钟"),
        "zh-TW" => ([" 天", " 小時", " 分鐘"], "不到 1 分鐘"),
        "ja" => (["日", "時間", "分"], "1分未満"),
        _ => return Ok(None),
    };
    let n = gc_core::js::number_to_string;
    let parts = if days > 0.0 {
        vec![
            format!("{}{}", n(days), units[0]),
            format!("{}{}", n(hours % 24.0), units[1]),
        ]
    } else {
        let mut p = Vec::new();
        if hours > 0.0 {
            p.push(format!("{}{}", n(hours), units[1]));
        }
        p.push(format!("{}{}", n(minutes % 60.0), units[2]));
        p
    };
    let time = if minutes > 0.0 {
        parts.join(if language == "ja" { "" } else { " " })
    } else {
        short.to_owned()
    };
    i18n::t(language, "Resets in {time}", &json!({"time":time})).map(Some)
}

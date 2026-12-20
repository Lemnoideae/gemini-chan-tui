//! Formatting helpers for quota display.
use super::i18n;
use serde_json::json;

/// Format a JSON input using JavaScript addition, numeric conversion and rounding.
///
/// # Errors
/// Propagates JavaScript primitive conversion errors.
pub fn format_percent_value(value: &serde_json::Value) -> Result<String, gc_core::js::TypeError> {
    let sum = match value {
        serde_json::Value::String(_)
        | serde_json::Value::Array(_)
        | serde_json::Value::Object(_) => {
            let text =
                gc_core::js::to_string(value)? + &gc_core::js::number_to_string(f64::EPSILON);
            gc_core::js::string_to_number(&text)
        }
        _ => gc_core::js::to_number(value)? + f64::EPSILON,
    };
    Ok(format!(
        "{}%",
        gc_core::js::number_to_string(gc_core::js::math_round(sum * 100.0))
    ))
}
/// Format a fraction with JavaScript rounding and number rendering.
#[must_use]
pub fn format_percent(fraction: f64) -> String {
    format!(
        "{}%",
        gc_core::js::number_to_string(gc_core::js::math_round((fraction + f64::EPSILON) * 100.0))
    )
}
/// Format a countdown using the Node-compatible date-string adapter.
///
/// The caller supplies the local time zone used for date-times without an offset.
/// Unusual time-zone histories or environments may still differ from Node.
///
/// # Errors
/// Propagates coercion errors and unsupported language errors.
pub fn format_countdown_in_zone(
    reset_time: &serde_json::Value,
    now: f64,
    language: &str,
    zone: &jiff::tz::TimeZone,
) -> Result<Option<String>, gc_core::js::TypeError> {
    let clock = crate::clock::LocalClock::new(zone.clone());
    format_countdown_with(reset_time, now, language, &|s| {
        let value = super::date_parse::parse_iso_date_with_clock(s, &clock);
        value.is_finite().then_some(value)
    })
}

/// Format a countdown using an injected JavaScript-compatible date-string parser.
///
/// # Errors
/// Propagates coercion errors and unsupported language errors.
pub fn format_countdown_with(
    reset_time: &serde_json::Value,
    now: f64,
    language: &str,
    parse_date: &impl Fn(&str) -> Option<f64>,
) -> Result<Option<String>, gc_core::js::TypeError> {
    let text = gc_core::js::to_string(reset_time)?;
    let Some(target) = parse_date(&text) else {
        return Ok(None);
    };
    format_countdown_ms(target, now, language)
}
/// Format a countdown from an already parsed timestamp.
///
/// Returns `None` for a non-finite target. Parsing JS date strings is a separate adapter.
///
/// # Errors
/// Reports an unsupported language for a future reset or interpolation conversion errors.
pub fn format_countdown_ms(
    target: f64,
    now: f64,
    language: &str,
) -> Result<Option<String>, gc_core::js::TypeError> {
    if !target.is_finite() {
        return Ok(None);
    }
    let language = i18n::normalize_language(language);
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
        _ => return Err(gc_core::js::TypeError),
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

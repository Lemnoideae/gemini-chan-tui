//! Companion quota presentation from telemetry and plugin snapshots.
use crate::{
    clock::{InvalidTimeValue, LocalClock, to_iso_string},
    l10n,
    upstream::quota::{ENTRIES, quota_pool},
};
use serde_json::{Value, json};
/// Inputs shared by plugin and telemetry quota parsers.
pub struct QuotaOptions<'a> {
    /// Current epoch time in milliseconds.
    pub now: f64,
    /// TUI language tag.
    pub language: &'a str,
    /// Local timezone for reset strings without offsets.
    pub clock: &'a LocalClock,
    /// Selected quota ID, if any.
    pub selection: Option<&'a str>,
    /// Source update time.
    pub updated_at: Option<f64>,
}
/// A quota parser error corresponding to a JavaScript exception.
#[derive(Debug)]
pub enum QuotaError {
    /// A generated reset timestamp is outside ECMAScript `TimeClip`.
    InvalidTime(InvalidTimeValue),
    /// Countdown localization failed.
    Localization(gc_core::js::TypeError),
}
impl std::fmt::Display for QuotaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidTime(e) => e.fmt(f),
            Self::Localization(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for QuotaError {}
fn pool(
    id: &str,
    fraction: f64,
    reset: Option<&str>,
    options: &QuotaOptions<'_>,
) -> Result<Value, QuotaError> {
    let countdown = reset
        .filter(|s| !s.is_empty())
        .map(|s| l10n::format_countdown(s, options.now, options.language, options.clock))
        .transpose()
        .map_err(QuotaError::Localization)?
        .flatten();
    Ok(
        json!({"id":id,"fraction":fraction,"percent":gc_core::js::math_round(fraction*100.0),"resetTime":reset,"countdown":countdown}),
    )
}
fn result(mut pools: Vec<Value>, source: &str, options: &QuotaOptions<'_>, stale: bool) -> Value {
    if pools.is_empty() {
        return json!({"available":false,"selected":null,"pools":[],"lowQuota":false,"resetTriggered":false,"source":null,"updatedAt":null,"stale":false,"selection":options.selection});
    }
    pools.sort_by(|a, b| {
        a["fraction"]
            .as_f64()
            .unwrap_or(0.0)
            .partial_cmp(&b["fraction"].as_f64().unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let selected = options
        .selection
        .filter(|s| !s.is_empty())
        .and_then(|selection| {
            pools
                .iter()
                .find(|pool| pool["id"].as_str() == Some(selection))
        })
        .unwrap_or(&pools[0])
        .clone();
    let low = selected["fraction"].as_f64().is_some_and(|n| n < 0.25);
    json!({"available":true,"selected":selected,"pools":pools,"lowQuota":low,"resetTriggered":false,"source":source,"updatedAt":options.updated_at,"stale":stale,"selection":options.selection})
}
/// Parse telemetry quota pools in their producer order.
///
/// # Errors
/// Returns a time error for an out-of-range `reset_in_seconds` timestamp or a countdown localization error.
pub fn parse_telemetry(
    quota: Option<&Value>,
    options: &QuotaOptions<'_>,
) -> Result<Value, QuotaError> {
    let mut pools = Vec::new();
    if let Some(entries) = quota.and_then(Value::as_object) {
        for (raw_id, entry) in entries {
            if entry.is_null() || entry.get("disabled").is_some_and(gc_core::js::truthy) {
                continue;
            }
            let Some(fraction) = entry
                .get("remaining_fraction")
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite())
            else {
                continue;
            };
            let id = match raw_id.as_str() {
                "gemini-weekly" => "gemini:weekly",
                "gemini-5h" => "gemini:5h",
                "3p-weekly" => "claude:weekly",
                "3p-5h" => "claude:5h",
                other => other,
            };
            let reset = if let Some(s) = entry
                .get("reset_time")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                Some(s.to_owned())
            } else {
                entry
                    .get("reset_in_seconds")
                    .and_then(Value::as_f64)
                    .filter(|n| n.is_finite())
                    .map(|seconds| to_iso_string(options.now + seconds * 1000.0))
                    .transpose()
                    .map_err(QuotaError::InvalidTime)?
            };
            pools.push(pool(
                id,
                fraction.clamp(0.0, 1.0),
                reset.as_deref(),
                options,
            )?);
        }
    }
    Ok(result(pools, "telemetry", options, false))
}
/// Parse plugin quota windows; returns `None` when no usable pool exists.
///
/// # Errors
/// Returns a countdown localization error.
pub fn parse_plugin(
    quota: &Value,
    source: &str,
    stale: bool,
    options: &QuotaOptions<'_>,
) -> Result<Option<Value>, QuotaError> {
    let mut pools = Vec::new();
    for entry in ENTRIES {
        let Some(value) = quota_pool(quota, entry.id) else {
            continue;
        };
        let Some(fraction) = value.get("fraction").and_then(Value::as_f64) else {
            continue;
        };
        let reset = value.get("resetTime").and_then(Value::as_str);
        pools.push(pool(entry.id, fraction.clamp(0.0, 1.0), reset, options)?);
    }
    if pools.is_empty() {
        return Ok(None);
    }
    Ok(Some(result(pools, source, options, stale)))
}

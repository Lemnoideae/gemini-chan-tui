//! Quota pool selection and signals.
use serde_json::{Value, json};

/// Snapshot freshness threshold in milliseconds.
pub const QUOTA_SNAPSHOT_MAX_AGE_MS: f64 = 1_200_000.0;
/// Refresh interval in milliseconds.
pub const QUOTA_REFRESH_INTERVAL_MS: f64 = 900_000.0;
/// A quota pool's stable names.
#[derive(Clone, Copy, Debug)]
pub struct QuotaEntry {
    /// Public pool identifier.
    pub id: &'static str,
    /// Snapshot windows key.
    pub key: &'static str,
    /// Provider's bucket identifier.
    pub bucket: &'static str,
    /// Human-readable pool name.
    pub name: &'static str,
    /// Human-readable period name.
    pub period: &'static str,
}
/// Pools in upstream iteration order.
pub const ENTRIES: [QuotaEntry; 4] = [
    QuotaEntry {
        id: "gemini:weekly",
        key: "geminiWeekly",
        bucket: "gemini-weekly",
        name: "Gemini · Weekly",
        period: "Weekly limit",
    },
    QuotaEntry {
        id: "gemini:5h",
        key: "gemini5h",
        bucket: "gemini-5h",
        name: "Gemini · 5h",
        period: "5h limit",
    },
    QuotaEntry {
        id: "claude:weekly",
        key: "claudeWeekly",
        bucket: "3p-weekly",
        name: "Claude / GPT · Weekly",
        period: "Weekly limit",
    },
    QuotaEntry {
        id: "claude:5h",
        key: "claude5h",
        bucket: "3p-5h",
        name: "Claude / GPT · 5h",
        period: "5h limit",
    },
];
/// Parse provider quota buckets using the Node-compatible date-string adapter.
///
/// The caller supplies the local time zone for date-times without an offset.
/// Unusual time-zone histories or environments may still differ from Node.
///
/// # Errors
/// Returns an invalid time error if a parsed timestamp is outside `TimeClip`.
pub fn parse_quota_in_zone(
    payload: &Value,
    zone: &jiff::tz::TimeZone,
) -> Result<Value, crate::clock::InvalidTimeValue> {
    let clock = crate::clock::LocalClock::new(zone.clone());
    parse_quota_with(payload, &|s| {
        let value = super::date_parse::parse_iso_date_with_clock(s, &clock);
        value.is_finite().then_some(value)
    })
}

/// Parse provider quota buckets, using an injected JavaScript-compatible date parser.
///
/// The parser returns `None` for `Date.parse`'s `NaN`. This seam remains available
/// for tests and alternative date-string parsers.
///
/// # Errors
/// Propagates an invalid time error if the parser returns a non-TimeClip timestamp.
#[expect(
    clippy::float_cmp,
    reason = "JavaScript compares quota fractions with exact strict equality"
)]
pub fn parse_quota_with(
    payload: &Value,
    parse_date: &impl Fn(&str) -> Option<f64>,
) -> Result<Value, crate::clock::InvalidTimeValue> {
    let empty = || json!({"available":false,"windows":{}});
    if payload.get("status").and_then(Value::as_str) != Some("SUCCESS")
        || payload
            .get("command")
            .and_then(|c| c.get("name"))
            .and_then(Value::as_str)
            != Some("usage")
    {
        return Ok(empty());
    }
    let mut windows = serde_json::Map::new();
    let groups = payload
        .pointer("/command/data/groups")
        .and_then(Value::as_array);
    for group in groups.into_iter().flatten() {
        let buckets = group.get("buckets").and_then(Value::as_array);
        for bucket in buckets.into_iter().flatten() {
            let Some(entry) = ENTRIES
                .iter()
                .find(|entry| bucket.get("id").and_then(Value::as_str) == Some(entry.bucket))
            else {
                continue;
            };
            if bucket.get("disabled") == Some(&Value::Bool(true)) {
                continue;
            }
            let Some(fraction) = bucket
                .get("remaining_fraction")
                .and_then(Value::as_f64)
                .filter(|v| (0.0..=1.0).contains(v))
            else {
                continue;
            };
            let parsed = bucket
                .get("reset_time")
                .and_then(Value::as_str)
                .and_then(parse_date)
                .filter(|v| v.is_finite() && *v > 0.0);
            let reset = parsed.map(crate::clock::to_iso_string).transpose()?;
            let previous = windows.get(entry.key);
            let replace = previous.is_none_or(|value: &Value| {
                let old = value["fraction"].as_f64().unwrap_or(f64::NAN);
                fraction < old
                    || (fraction == old
                        && reset.as_ref().is_some_and(|new| {
                            value["resetTime"]
                                .as_str()
                                .is_none_or(|old| new.as_str() < old)
                        }))
            });
            if replace {
                windows.insert(
                    entry.key.to_owned(),
                    json!({"fraction":bucket["remaining_fraction"],"resetTime":reset}),
                );
            }
        }
    }
    if windows.is_empty() {
        Ok(empty())
    } else {
        Ok(json!({"available":true,"windows":windows}))
    }
}
/// Remaining fraction below which a pool counts as low.
pub const LOW_QUOTA_THRESHOLD: f64 = 0.2;
/// Whether an identifier names a quota pool.
#[must_use]
pub fn is_quota_selection(id: &str) -> bool {
    ENTRIES.iter().any(|entry| entry.id == id)
}
/// Return the available quota snapshot only while fresh.
#[must_use]
pub fn fresh_quota(quota: &Value, updated_at: f64, now: f64) -> Value {
    let age = now - updated_at;
    if quota.get("available") == Some(&Value::Bool(true))
        && quota.get("windows").is_some_and(Value::is_object)
        && (0.0..QUOTA_SNAPSHOT_MAX_AGE_MS).contains(&age)
    {
        json!({"available":true,"windows":quota["windows"]})
    } else {
        json!({"available":false,"windows":{}})
    }
}
/// Look up a valid quota window and attach its pool label.
#[must_use]
pub fn quota_pool(quota: &Value, id: &str) -> Option<Value> {
    let entry = ENTRIES.iter().find(|entry| entry.id == id)?;
    if !quota.get("available").is_some_and(gc_core::js::truthy) {
        return None;
    }
    let pool = quota.get("windows")?.get(entry.key)?;
    let fraction = pool.get("fraction")?.as_f64()?;
    if !(0.0..=1.0).contains(&fraction) {
        return None;
    }
    Some(
        json!({"name":entry.name,"fraction":pool["fraction"],"resetTime":pool.get("resetTime").filter(|v|!v.is_null()).unwrap_or(&Value::Null)}),
    )
}
/// Determine the tier bound to a selected pool.
#[must_use]
pub fn bound_quota_tier(quota: &Value, id: &str) -> Value {
    let Some(pool) = quota_pool(quota, id) else {
        return json!({"tier":"normal","low":false,"fraction":null});
    };
    let Some(fraction) = pool["fraction"].as_f64() else {
        return json!({"tier":"normal","low":false,"fraction":null});
    };
    let tier = if fraction == 0.0 {
        "empty"
    } else if fraction < 0.1 {
        "critical"
    } else if fraction < LOW_QUOTA_THRESHOLD {
        "low"
    } else if fraction <= 0.5 {
        "half"
    } else {
        "normal"
    };
    json!({"tier":tier,"low":fraction<LOW_QUOTA_THRESHOLD,"fraction":pool["fraction"],"poolLabel":pool["name"]})
}
/// Low and reset signals across all pools.
#[must_use]
pub fn quota_signals(previous: &Value, current: &Value) -> Value {
    let mut low = false;
    let mut reset = false;
    for entry in ENTRIES {
        let before = quota_pool(previous, entry.id).and_then(|p| p["fraction"].as_f64());
        let after = quota_pool(current, entry.id).and_then(|p| p["fraction"].as_f64());
        low |= after.is_some_and(|n| n < LOW_QUOTA_THRESHOLD);
        reset |= before.is_some_and(|n| n < LOW_QUOTA_THRESHOLD) && after.is_some_and(|n| n >= 0.9);
    }
    json!({"low":low,"reset":reset})
}

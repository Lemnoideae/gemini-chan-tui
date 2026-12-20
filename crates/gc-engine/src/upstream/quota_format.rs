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

/// Weekday order (`0` is Sunday) in which weekly days are listed.
pub const WEEKLY_CALENDAR_ORDER: [u8; 7] = [1, 2, 3, 4, 5, 6, 0];
const WEEKLY_DURATION_MS: f64 = 7.0 * 86_400_000.0;
const DEFAULT_SEGMENTS: u32 = 7;

/// Segment count of a custom weekly meter: finite numbers clamped to `2..=20`, else `7`.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is clamped to 2..=20 first"
)]
pub fn normalize_weekly_quota_segments(value: &serde_json::Value) -> u32 {
    value
        .as_f64()
        .filter(|n| n.is_finite())
        .map_or(DEFAULT_SEGMENTS, |n| n.trunc().clamp(2.0, 20.0) as u32)
}

/// Active weekdays in calendar order; an empty or invalid value means every day.
#[must_use]
pub fn normalize_weekly_quota_days(value: &serde_json::Value) -> Vec<u8> {
    let days = value.as_array().filter(|days| {
        !days.is_empty()
            && days.iter().all(|day| {
                day.as_f64()
                    .is_some_and(|n| n.fract() == 0.0 && (0.0..=6.0).contains(&n))
            })
    });
    let Some(days) = days else {
        return WEEKLY_CALENDAR_ORDER.to_vec();
    };
    WEEKLY_CALENDAR_ORDER
        .into_iter()
        .filter(|day| {
            days.iter()
                .any(|v| v.as_f64() == Some(f64::from(u32::from(*day))))
        })
        .collect()
}

/// Whether `value` names a weekly segment mode.
#[must_use]
pub fn is_weekly_quota_segment_mode(value: &str) -> bool {
    matches!(value, "off" | "schedule" | "custom")
}

/// The effective segment mode, honoring the legacy enabled flag.
#[must_use]
pub fn normalize_weekly_quota_segment_mode(config: &serde_json::Value) -> &'static str {
    match config.get("weeklyQuotaSegmentMode") {
        Some(mode) => match mode.as_str() {
            Some("off") => "off",
            Some("custom") => "custom",
            _ => "schedule",
        },
        None if config.get("weeklyQuotaSegmentsEnabled") == Some(&false.into()) => "off",
        None if normalize_weekly_quota_segments(&config["weeklyQuotaSegments"])
            == DEFAULT_SEGMENTS =>
        {
            "schedule"
        }
        None => "custom",
    }
}

/// Whether `id` is a pool with a weekly limit.
#[must_use]
pub fn is_weekly_quota_pool(id: &str) -> bool {
    matches!(id, "gemini:weekly" | "claude:weekly")
}

/// Segments and today's floor of one quota pool.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct QuotaMeter {
    /// Number of bar segments; `0` when the bar is continuous.
    pub segments: u32,
    /// Active days left after today, when the schedule applies.
    pub future_active_days: Option<u32>,
    /// Fraction that should remain at the end of today.
    pub expected: Option<f64>,
    /// Signed percentage points above (`+`) or below (`−`) the floor.
    pub pace: Option<i32>,
}

/// Compute the meter of `pool` (`id`, `fraction`, `resetTime`) with local days from `zone`.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "epoch milliseconds and percentage points are far inside the integer ranges"
)]
pub fn weekly_quota_meter(
    pool: &serde_json::Value,
    config: &serde_json::Value,
    now: f64,
    zone: &jiff::tz::TimeZone,
) -> QuotaMeter {
    let mode = if pool["id"].as_str().is_some_and(is_weekly_quota_pool) {
        normalize_weekly_quota_segment_mode(config)
    } else {
        "off"
    };
    if mode != "schedule" {
        return QuotaMeter {
            segments: if mode == "custom" {
                normalize_weekly_quota_segments(&config["weeklyQuotaSegments"])
            } else {
                0
            },
            ..QuotaMeter::default()
        };
    }
    let active = normalize_weekly_quota_days(&config["weeklyQuotaDays"]);
    let segments = u32::try_from(active.len()).unwrap_or(DEFAULT_SEGMENTS);
    let empty = QuotaMeter {
        segments,
        ..QuotaMeter::default()
    };
    let clock = crate::clock::LocalClock::new(zone.clone());
    let reset = pool["resetTime"].as_str().map_or(f64::NAN, |text| {
        super::date_parse::parse_iso_date_with_clock(text, &clock)
    });
    let remaining = reset - now;
    if !(remaining > 0.0 && remaining <= WEEKLY_DURATION_MS) {
        return empty;
    }
    let local = |ms: f64| {
        jiff::Timestamp::from_millisecond(ms.floor() as i64)
            .ok()
            .map(|at| at.to_zoned_datetime(zone.clone()))
    };
    let (Some(today), Some(reset)) = (local(now), local(reset)) else {
        return empty;
    };
    let is_active = |date: jiff::civil::Date| {
        u8::try_from(date.weekday().to_sunday_zero_offset()).is_ok_and(|day| active.contains(&day))
    };
    let reset_day = reset.date();
    let mut day = today.date();
    let mut future = 0;
    while day < reset_day {
        let Ok(next) = day.tomorrow() else {
            break;
        };
        day = next;
        if is_active(day) && (day < reset_day || reset.hour() >= 12) {
            future += 1;
        }
    }
    let max_future = if is_active(today.date()) {
        segments.saturating_sub(1)
    } else {
        segments
    };
    let future = future.min(max_future);
    let expected = f64::from(future) / f64::from(segments);
    let difference = pool["fraction"]
        .as_f64()
        .filter(|n| expected > 0.0 && n.is_finite())
        .map_or(0.0, |fraction| fraction - expected);
    let rounded = gc_core::js::math_round(difference.abs() * 100.0);
    let pace = (rounded >= 1.0).then(|| (rounded.copysign(difference)) as i32);
    QuotaMeter {
        segments,
        future_active_days: Some(future),
        expected: Some(expected),
        pace,
    }
}

/// Localized floor description and pace status; each is empty when it does not apply.
///
/// # Errors
/// Propagates translation interpolation errors.
pub fn quota_meter_copy(
    meter: &QuotaMeter,
    language: &str,
) -> Result<(String, String), gc_core::js::TypeError> {
    let guide = match meter.expected.filter(|expected| *expected > 0.0) {
        Some(expected) => {
            let days = meter.future_active_days.unwrap_or(0);
            let key = if days == 1 {
                "Today’s floor: keep {percent} for 1 more day"
            } else {
                "Today’s floor: keep {percent} for {days} more days"
            };
            crate::l10n::t(
                language,
                key,
                &json!({"percent":format_percent(expected),"days":days}),
            )?
        }
        None => String::new(),
    };
    let status = match meter.pace {
        Some(pace) => {
            let key = if pace > 0 {
                "Today +{percent}%"
            } else {
                "Over −{percent}%"
            };
            crate::l10n::t(language, key, &json!({"percent":pace.unsigned_abs()}))?
        }
        None => String::new(),
    };
    Ok((guide, status))
}

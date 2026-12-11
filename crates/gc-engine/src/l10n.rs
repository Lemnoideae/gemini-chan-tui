//! Localization helpers used by the companion engine.

use crate::{
    clock::LocalClock,
    upstream::{date_parse, quota_format},
};

/// Normalize a locale tag to one of the five supported languages.
#[must_use]
pub fn normalize_language(language: &str) -> &'static str {
    let tag = gc_core::js::trim(language).to_lowercase().replace('_', "-");
    let parts: Vec<_> = tag.split('-').collect();
    if parts.first() == Some(&"zh") && matches!(parts.get(1), Some(&"tw" | &"hk" | &"mo" | &"hant"))
    {
        return "zh-TW";
    }
    match parts.first().copied().unwrap_or_default() {
        "en" => "en",
        "ja" => "ja",
        "zh" => "zh",
        _ => "ko",
    }
}

/// Return the sleep variant for a timestamp in the selected local time zone.
#[must_use]
pub fn sleep_variant(now: f64, clock: &LocalClock) -> &'static str {
    let c = clock.at(now);
    if c.valid && (6..18).contains(&c.hour) {
        "nap"
    } else {
        "doze"
    }
}

/// Return the local idle time slot for a timestamp.
#[must_use]
pub fn idle_time_slot(now: f64, clock: &LocalClock) -> &'static str {
    let c = clock.at(now);
    if !c.valid {
        return "night";
    }
    let minutes = u16::from(c.hour) * 60 + u16::from(c.minute);
    match minutes {
        0..60 => "midnight",
        60..360 => "dawn",
        360..540 => "morning",
        540..720 => "forenoon",
        720..750 => "noon",
        750..840 => "lunch",
        840..1080 => "afternoon",
        1080..1260 => "evening",
        _ => "night",
    }
}

/// Format a quota reset countdown. Unsupported date strings return `None`.
///
/// # Errors
/// Propagates localization interpolation errors.
pub fn format_countdown(
    reset_time: &str,
    now: f64,
    language: &str,
    clock: &LocalClock,
) -> Result<Option<String>, gc_core::js::TypeError> {
    let language = normalize_language(language);
    let target = date_parse::parse_iso_date_with_clock(reset_time, clock);
    if language != "ko" {
        return quota_format::format_countdown_ms(target, now, language);
    }
    if !target.is_finite() {
        return Ok(None);
    }
    let remaining = target - now;
    if remaining <= 0.0 {
        return Ok(Some("초기화 대기 중".into()));
    }
    let minutes = (remaining / 60_000.0).floor();
    let hours = (minutes / 60.0).floor();
    let days = (hours / 24.0).floor();
    let n = gc_core::js::number_to_string;
    let time = if minutes == 0.0 {
        "1분 미만".to_owned()
    } else if days > 0.0 {
        format!("{}일 {}시간", n(days), n(hours % 24.0))
    } else if hours > 0.0 {
        format!("{}시간 {}분", n(hours), n(minutes % 60.0))
    } else {
        format!("{}분", n(minutes % 60.0))
    };
    Ok(Some(format!("{time} 후 초기화")))
}

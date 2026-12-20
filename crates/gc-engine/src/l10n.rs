//! Localization helpers used by the companion engine.

use crate::{
    clock::LocalClock,
    upstream::{date_parse, i18n, quota_format, quotes},
};
use gc_frames::characters::CharacterId;
use serde_json::Value;
use std::sync::OnceLock;

pub mod name_width;
pub mod pet_pokes;
pub mod player_name;

fn catalog() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../tests/vectors/l10n-catalog.json"))
            .unwrap_or(Value::Null)
    })
}

/// The built-in Korean quote book bundled with the application.
#[must_use]
pub fn korean_quotes() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/quotes-ko.json")).unwrap_or(Value::Null)
    })
}

/// The built-in Korean quote book of a character.
#[must_use]
pub fn korean_quotes_for(character: CharacterId) -> &'static Value {
    static CLAUDE: OnceLock<Value> = OnceLock::new();
    match character {
        CharacterId::Gemini => korean_quotes(),
        CharacterId::Claude => CLAUDE.get_or_init(|| {
            serde_json::from_str(include_str!("../data/quotes-claude-ko.json"))
                .unwrap_or(Value::Null)
        }),
    }
}

/// Merge English and localized books, including Korean custom quotes.
#[must_use]
pub fn merge_quotes_with_ko(
    ids: &[String],
    builtin: &Value,
    localized: &Value,
    custom: &Value,
) -> Value {
    let localized_others = serde_json::json!({
        "zh": localized.get("zh").unwrap_or(&Value::Null),
        "ja": localized.get("ja").unwrap_or(&Value::Null),
        "zh-TW": localized.get("zh-TW").unwrap_or(&Value::Null),
    });
    let mut result = quotes::merge_localized_quotes(ids, builtin, &localized_others, custom);
    if let Some(out) = result.as_object_mut() {
        let ko = localized.get("ko").unwrap_or(&Value::Null);
        let ko_custom = custom
            .get("languages")
            .and_then(|v| v.get("ko"))
            .unwrap_or(&Value::Null);
        out.insert("ko".into(), quotes::merge_quotes(ids, ko, ko_custom));
    }
    result
}

/// Translate local UI text and interpolate its named placeholders.
///
/// # Errors
/// Propagates JavaScript string-conversion errors from interpolation values.
pub fn t(language: &str, key: &str, values: &Value) -> Result<String, gc_core::js::TypeError> {
    let language = normalize_language(language);
    let local = catalog()["tuiKeys"].get(key).is_some()
        || (language == "ko" && catalog()["koKeys"].get(key).is_some());
    if !local {
        return i18n::t(if language == "ko" { "en" } else { language }, key, values);
    }
    let Some(template) = catalog()["translations"]
        .get(key)
        .and_then(|v| v.get(language))
        .and_then(Value::as_str)
    else {
        return i18n::t(if language == "ko" { "en" } else { language }, key, values);
    };
    let mut result = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        result.push_str(&rest[..open]);
        rest = &rest[open..];
        let len = rest
            .as_bytes()
            .iter()
            .skip(1)
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
            .count();
        if len > 0 && rest.as_bytes().get(len + 1) == Some(&b'}') {
            if let Some(value) = values.get(&rest[1..=len]) {
                result.push_str(&gc_core::js::to_string(value)?);
            } else {
                result.push_str(&rest[..len + 2]);
            }
            rest = &rest[len + 2..];
        } else {
            result.push('{');
            rest = &rest[1..];
        }
    }
    result.push_str(rest);
    Ok(result)
}

/// Return the localized label of a skin.
///
/// # Errors
/// Propagates translation interpolation errors.
pub fn skin_label(language: &str, skin: &Value) -> Result<String, gc_core::js::TypeError> {
    let id = skin.get("id").and_then(Value::as_str).unwrap_or_default();
    match id {
        "auto" => return t(language, "overlay.skinAuto", &Value::Null),
        "default" => return t(language, "overlay.skinDefault", &Value::Null),
        "pajamas" if language == "ko" => return Ok("별빛 파자마".to_owned()),
        _ => {}
    }
    let label = skin
        .get("names")
        .and_then(|v| v.get(language))
        .filter(|v| gc_core::js::truthy(v))
        .or_else(|| skin.get("name"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    Ok(label.to_owned())
}

/// Return the localized label of an action.
#[must_use]
pub fn action_label<'a>(
    language: &str,
    id: &str,
    label: Option<&'a str>,
    now: f64,
    clock: &LocalClock,
) -> &'a str {
    let id = gc_frames::actions::base_action_id(id);
    let lang = normalize_language(language);
    if lang != "ko" {
        return i18n::action_label(lang, id, label);
    }
    if id == "sleeping" {
        return if sleep_variant(now, clock) == "doze" {
            "꾸벅꾸벅"
        } else {
            "낮잠 자는 중"
        };
    }
    catalog()["actions"]
        .get(id)
        .and_then(Value::as_str)
        .or(label)
        .unwrap_or("대기 중")
}

/// Return a localized quota model name.
///
/// # Errors
/// Propagates interpolation conversion errors.
pub fn quota_name(language: &str, name: &str) -> Result<String, gc_core::js::TypeError> {
    let lang = normalize_language(language);
    if lang == "ko" {
        return Ok(if name.is_empty() {
            "기본 모델"
        } else {
            name
        }
        .to_owned());
    }
    i18n::quota_name(lang, name)
}

/// Return the compact localized label for a canonical quota pool.
#[must_use]
pub fn quota_pool_label<'a>(language: &str, id: &'a str) -> &'a str {
    let lang = normalize_language(language);
    let Some((model, period)) = id.split_once(':') else {
        return id;
    };
    match (model, period, lang) {
        ("gemini", "weekly", "ko") => "Gemini·주간",
        ("gemini", "weekly", "en") => "Gemini·Wk",
        ("gemini", "weekly", "zh") => "Gemini·周",
        ("gemini", "weekly", _) => "Gemini·週",
        ("claude", "weekly", "ko") => "Claude·주간",
        ("claude", "weekly", "en") => "Claude·Wk",
        ("claude", "weekly", "zh") => "Claude·周",
        ("claude", "weekly", _) => "Claude·週",
        ("gemini", "5h", _) => "Gemini·5h",
        ("claude", "5h", _) => "Claude·5h",
        _ => id,
    }
}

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

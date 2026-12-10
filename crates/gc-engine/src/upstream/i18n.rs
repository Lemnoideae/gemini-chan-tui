//! Upstream localization using the pinned function-output catalog.
use serde_json::Value;
use std::sync::OnceLock;

fn catalog() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../tests/vectors/i18n.json")).unwrap_or(Value::Null)
    })
}
/// Normalize to a language supported by upstream.
#[must_use]
pub fn normalize_language(value: &str) -> &str {
    if matches!(value, "en" | "zh" | "ja" | "zh-TW") {
        value
    } else {
        "en"
    }
}
fn translated<'a>(section: &str, language: &str, key: &str, fallback: &'a str) -> &'a str {
    if !matches!(language, "zh" | "ja" | "zh-TW") {
        return fallback;
    }
    catalog()
        .get(section)
        .and_then(|v| v.get(key))
        .and_then(|v| v.get(language))
        .and_then(Value::as_str)
        .unwrap_or(fallback)
}
/// Translate an upstream string and interpolate ASCII word-name placeholders.
///
/// # Errors
/// Returns a JavaScript string conversion error for non-coercible values.
pub fn t(language: &str, key: &str, values: &Value) -> Result<String, gc_core::js::TypeError> {
    let text = translated("translations", language, key, key);
    let mut result = String::new();
    let mut rest = text;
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
            let name = &rest[1..=len];
            if let Some(value) = values.get(name).filter(|v| !v.is_null()) {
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
/// Translate an action's label, falling back to the supplied label or `Idle`.
#[must_use]
pub fn action_label<'a>(language: &str, id: &str, label: Option<&'a str>) -> &'a str {
    translated("actions", language, id, label.unwrap_or("Idle"))
}
/// Normalize and localize the upstream quota name.
///
/// # Errors
/// Propagates string-conversion errors from interpolation.
pub fn quota_name(language: &str, name: &str) -> Result<String, gc_core::js::TypeError> {
    let normalized = name.replacen("Claude & GPT", "Claude / GPT", 1);
    if catalog()["translations"].get(&normalized).is_some() {
        return t(language, &normalized, &Value::Null);
    }
    for period in ["Weekly", "5h"] {
        let suffix = format!(" · {period}");
        if let Some(base) = normalized.strip_suffix(&suffix) {
            return Ok(format!("{base} · {}", t(language, period, &Value::Null)?));
        }
    }
    Ok(normalized)
}
/// Format the first context detail, or the unavailable label.
///
/// # Errors
/// Propagates JavaScript interpolation conversion errors.
pub fn context_tooltip(language: &str, context: &Value) -> Result<String, gc_core::js::TypeError> {
    if let Some(usage) = context
        .get("details")
        .and_then(|v| v.get(0))
        .filter(|v| gc_core::js::truthy(v))
    {
        t(
            language,
            "Context: {usage}",
            &serde_json::json!({"usage":usage}),
        )
    } else {
        t(language, "Context: unavailable", &Value::Null)
    }
}

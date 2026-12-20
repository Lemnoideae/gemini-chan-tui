//! JS object spread and runtime configuration merge semantics.
use crate::json::js_entries;
use serde_json::{Map, Value, json};

/// Spreads JSON sources in JavaScript property order. Non-BMP string code units become
/// U+FFFD separately because Rust strings cannot contain lone UTF-16 surrogates.
#[must_use]
pub fn js_spread(sources: &[&Value]) -> Map<String, Value> {
    let mut out = Map::new();
    for source in sources {
        match source {
            Value::Object(map) => {
                for (key, value) in js_entries(map) {
                    out.insert(key.clone(), value.clone());
                }
            }
            Value::Array(items) => {
                for (i, value) in items.iter().enumerate() {
                    out.insert(i.to_string(), value.clone());
                }
            }
            Value::String(s) => {
                for (i, unit) in s.encode_utf16().enumerate() {
                    out.insert(
                        i.to_string(),
                        Value::String(
                            char::from_u32(u32::from(unit))
                                .unwrap_or('\u{fffd}')
                                .to_string(),
                        ),
                    );
                }
            }
            _ => {}
        }
    }
    out
}
/// Merges saved TUI configuration, persisted fields and final scale/skin.
#[must_use]
pub fn merge_tui_config(
    saved: Option<&Value>,
    persisted: &Map<String, Value>,
    scale: &Value,
    skin: &Value,
) -> Map<String, Value> {
    let empty = Value::Null;
    let persisted = Value::Object(persisted.clone());
    let mut out = js_spread(&[saved.unwrap_or(&empty), &persisted]);
    out.insert("scale".into(), scale.clone());
    out.insert("skin".into(), skin.clone());
    out
}
/// Defaults in the same insertion order as the overlay bridge.
#[must_use]
pub fn overlay_defaults() -> Map<String, Value> {
    let mut m = Map::new();
    for (k, v) in [
        ("size", json!(220)),
        ("anchor", json!("bottom-right")),
        ("marginX", json!(24)),
        ("marginY", json!(24)),
        ("layer", json!("top")),
        ("showCharacter", json!(true)),
        ("showBubble", json!(true)),
        ("showCtx", json!(true)),
        ("showQuota", json!(true)),
        ("ctxRingDisplay", json!("always")),
        ("quotaRingDisplay", json!("always")),
        ("alwaysShow", json!(false)),
        ("ctxPos", Value::Null),
        ("quotaPos", Value::Null),
        ("ctxReadout", json!("percent")),
        ("shadow", json!("medium")),
        ("frameQuality", json!("standard")),
        ("monitor", Value::Null),
    ] {
        m.insert(k.into(), v);
    }
    m
}
fn rounded(value: &Value, min: f64, max: f64) -> Option<Value> {
    Some(json!(crate::js::math_round(
        value.as_f64()?.clamp(min, max)
    )))
}
/// Normalizes a `monitor` patch value: `null`/`"auto"` select automatic placement, a trimmed
/// non-empty control-free name of at most 128 bytes pins an output, anything else is ignored.
fn validate_monitor(value: &Value) -> Option<Value> {
    match value {
        Value::Null => Some(Value::Null),
        Value::String(s) => {
            if s.chars().any(char::is_control) {
                return None;
            }
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.len() > 128 {
                None
            } else if trimmed == "auto" {
                Some(Value::Null)
            } else {
                Some(Value::String(trimmed.to_owned()))
            }
        }
        _ => None,
    }
}
/// Validates an overlay patch without applying it.
#[must_use]
pub fn validate_overlay_patch(raw: &Value, current: &Map<String, Value>) -> Map<String, Value> {
    let Some(obj) = raw.as_object() else {
        return Map::new();
    };
    let mut p = Map::new();
    for (k, min, max) in [
        ("size", 120.0, 480.0),
        ("marginX", -600.0, 10000.0),
        ("marginY", -600.0, 10000.0),
    ] {
        if let Some(v) = obj.get(k).and_then(|v| rounded(v, min, max)) {
            p.insert(k.into(), v);
        }
    }
    for (k, valid) in [
        (
            "anchor",
            &["bottom-right", "bottom-left", "top-right", "top-left"][..],
        ),
        ("layer", &["top", "overlay"]),
        ("shadow", &["off", "soft", "medium", "strong"]),
        ("ctxReadout", &["percent", "tokens"]),
        ("frameQuality", &["standard", "hq"]),
    ] {
        if let Some(v) = obj
            .get(k)
            .and_then(Value::as_str)
            .filter(|v| valid.contains(v))
        {
            p.insert(k.into(), json!(v));
        }
    }
    for k in ["ctxPos", "quotaPos"] {
        if let Some(v) = obj.get(k) {
            if v.is_null() {
                p.insert(k.into(), Value::Null);
            } else if let Some(m) = v.as_object()
                && let (Some(x), Some(y)) = (
                    m.get("marginX").and_then(|v| rounded(v, -600.0, 10000.0)),
                    m.get("marginY").and_then(|v| rounded(v, -600.0, 10000.0)),
                )
            {
                let mut pos = Map::new();
                pos.insert("marginX".into(), x);
                pos.insert("marginY".into(), y);
                p.insert(k.into(), Value::Object(pos));
            }
        }
    }
    if let Some(v) = obj.get("monitor").and_then(validate_monitor) {
        p.insert("monitor".into(), v);
    }
    for k in ["showCharacter", "showBubble", "alwaysShow"] {
        if let Some(v) = obj.get(k).and_then(Value::as_bool) {
            p.insert(k.into(), json!(v));
        }
    }
    for (mode, show) in [
        ("ctxRingDisplay", "showCtx"),
        ("quotaRingDisplay", "showQuota"),
    ] {
        if let Some(v) = obj
            .get(mode)
            .and_then(Value::as_str)
            .filter(|v| ["always", "click", "hidden"].contains(v))
        {
            p.insert(mode.into(), json!(v));
            p.insert(show.into(), json!(v != "hidden"));
        } else if let Some(v) = obj.get(show).and_then(Value::as_bool) {
            p.insert(show.into(), json!(v));
            let next = if v {
                if current.get(mode).and_then(Value::as_str) == Some("click") {
                    "click"
                } else {
                    "always"
                }
            } else {
                "hidden"
            };
            p.insert(mode.into(), json!(next));
        }
    }
    p
}
/// Reconstructs initial overlay state preserving unknown object fields.
#[must_use]
pub fn overlay_saved(saved: Option<&Value>) -> Map<String, Value> {
    let raw = saved.unwrap_or(&Value::Null);
    let preserved = if raw.is_object() {
        raw.clone()
    } else {
        json!({})
    };
    let defaults = Value::Object(overlay_defaults());
    let patch = Value::Object(validate_overlay_patch(raw, &Map::new()));
    js_spread(&[&preserved, &defaults, &patch])
}
/// Applies a validated patch to saved state.
#[must_use]
pub fn apply_overlay_patch(
    saved: &Map<String, Value>,
    patch: &Map<String, Value>,
) -> Map<String, Value> {
    js_spread(&[&Value::Object(saved.clone()), &Value::Object(patch.clone())])
}
/// Resets saved margins and widget positions.
#[must_use]
pub fn reset_overlay_positions(saved: &Map<String, Value>) -> Map<String, Value> {
    let mut patch = Map::new();
    patch.insert("marginX".into(), json!(24));
    patch.insert("marginY".into(), json!(24));
    patch.insert("ctxPos".into(), Value::Null);
    patch.insert("quotaPos".into(), Value::Null);
    apply_overlay_patch(saved, &patch)
}
/// Creates a telemetry record; payload may replace the initial timestamp.
#[must_use]
pub fn telemetry_record(updated_at_ms: f64, payload: &Map<String, Value>) -> Map<String, Value> {
    let mut result = Map::new();
    result.insert("updatedAt".into(), json!(updated_at_ms));
    for (k, v) in js_entries(payload) {
        result.insert(k.clone(), v.clone());
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounding_keeps_negative_zero_and_half_boundaries() {
        let patch = validate_overlay_patch(&json!({"marginX":-0.4,"marginY":-2.5}), &Map::new());
        assert!(patch["marginX"].as_f64().unwrap().is_sign_negative());
        assert_eq!(patch["marginY"].as_f64(), Some(-2.0));
        let patch =
            validate_overlay_patch(&json!({"marginX":0.499_999_999_999_999_94}), &Map::new());
        assert_eq!(patch["marginX"].as_f64(), Some(0.0));
    }
    #[test]
    fn non_bmp_spread_replaces_each_surrogate_separately() {
        assert_eq!(
            Value::Object(js_spread(&[&json!("a😀z")])),
            json!({"0":"a","1":"�","2":"�","3":"z"})
        );
    }
}

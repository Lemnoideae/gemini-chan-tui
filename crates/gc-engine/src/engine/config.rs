//! Initial companion configuration and persisted projection.
use crate::l10n::{normalize_language, player_name::sanitize_player_name};
use serde_json::{Value, json};
/// Resolved configuration and persistent startup values.
#[derive(Debug, Clone)]
pub struct InitialConfig {
    /// Complete effective in-memory configuration.
    pub config: Value,
    /// Saved scale, unaffected by a temporary CLI override.
    pub persisted_scale: String,
    /// Saved skin, unaffected by a temporary CLI override.
    pub persisted_skin: String,
    /// Whether the JS engine immediately persists this configuration at startup.
    pub persist_initial: bool,
}
/// Saved settings that stay absent until the user changes them.
const OPTIONAL_KEYS: [&str; 9] = [
    "weeklyQuotaSegmentMode",
    "weeklyQuotaDays",
    "weeklyQuotaSegments",
    "weeklyQuotaSegmentsEnabled",
    "apiProvider",
    "apiPeriod",
    "characterMode",
    "defaultCharacter",
    "claudeSkin",
];
pub(crate) fn skin(value: Option<&Value>) -> Option<&str> {
    let id = value?.as_str()?;
    let bytes = id.as_bytes();
    ((1..=40).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && !bytes[0].is_ascii_uppercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-'))
    .then_some(id)
}
fn renderer(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|v| matches!(*v, "kitty" | "halfblock"))
}
fn normalize_scale(value: Option<&Value>) -> String {
    let text = value
        .filter(|v| !v.is_null())
        .and_then(|v| gc_core::js::to_string(v).ok())
        .unwrap_or_default();
    let text = gc_core::js::trim(&text).to_lowercase();
    match text.as_str() {
        "auto" | "1x" | "2x" | "3x" | "4x" | "5x" | "6x" => text,
        "1" | "2" | "3" | "4" | "5" | "6" => format!("{text}x"),
        _ => "auto".into(),
    }
}
fn player_name(value: Option<&Value>) -> String {
    let text = value
        .filter(|v| !v.is_null())
        .and_then(|v| gc_core::js::to_string(v).ok())
        .unwrap_or_default();
    sanitize_player_name(&text, true)
}
/// Resolve configuration from saved values and temporary command-line options.
///
/// `action_ids` contains ingested valid producer action IDs. Invalid non-string
/// options use safe defaults where they cannot be represented by the TUI interface.
#[must_use]
pub fn initial_config(
    saved: &Value,
    options: &Value,
    environment: &Value,
    action_ids: &[String],
) -> InitialConfig {
    let saved_renderer = renderer(saved.get("renderer"));
    let selected_renderer = renderer(options.get("renderer"))
        .or(saved_renderer)
        .unwrap_or_else(|| super::pure::default_renderer(environment));
    let saved_language = saved
        .get("language")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let legacy = saved
        .get("configVersion")
        .is_none_or(|v| !gc_core::js::truthy(v))
        && saved_language == Some("en");
    let option_language = options
        .get("language")
        .filter(|v| gc_core::js::truthy(v))
        .and_then(Value::as_str);
    let language = normalize_language(
        option_language
            .or_else(|| (!legacy).then_some(saved_language).flatten())
            .unwrap_or("ko"),
    );
    let saved_name = player_name(saved.get("playerName"));
    let explicit_name = options.get("playerName");
    let selected_name = explicit_name.map_or_else(|| saved_name.clone(), |v| player_name(Some(v)));
    let persisted_scale = normalize_scale(saved.get("scale"));
    let persisted_skin = skin(saved.get("skin")).unwrap_or("auto").to_owned();
    let scale = options
        .get("scale")
        .map_or_else(|| persisted_scale.clone(), |v| normalize_scale(Some(v)));
    let selected_skin = skin(options.get("skin")).unwrap_or(&persisted_skin);
    let pet_count = saved
        .get("petCount")
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0 && *n <= 9_007_199_254_740_991.0 && n.fract() == 0.0)
        .unwrap_or(0.0);
    let pinned = saved
        .get("pinned")
        .and_then(Value::as_str)
        .filter(|id| action_ids.iter().any(|entry| entry == id));
    let selection = saved
        .get("quotaSelection")
        .and_then(Value::as_str)
        .filter(|id| crate::upstream::quota::is_quota_selection(id));
    // Older builds held the low-quota pose by pinning it; that pin must not survive as manual mode.
    let auto_mode = saved
        .get("autoMode")
        .and_then(Value::as_bool)
        .unwrap_or(true)
        || saved.get("pinned").and_then(Value::as_str) == Some("low_quota");
    let mut config = json!({"configVersion":2,"skin":selected_skin,"renderer":selected_renderer,
        "transitionMode":if options.get("transitionMode").and_then(Value::as_str)==Some("immediate"){"immediate"}else{"loop-end"},
        "scale":scale,"language":language,"playerName":selected_name,"petCount":pet_count,
        "showBubble":saved.get("showBubble").and_then(Value::as_bool).unwrap_or(true),
        "quietBubbles":saved.get("quietBubbles").and_then(Value::as_bool).unwrap_or(true),
        "autoMode":auto_mode,"pinned":pinned,"quotaSelection":selection});
    // Weekly quota, API and character settings stay absent until saved, so that upstream defaults apply.
    for key in OPTIONAL_KEYS {
        if let Some(value) = saved.get(key) {
            config[key] = value.clone();
        }
    }
    let persist_initial = (legacy
        && options
            .get("language")
            .is_none_or(|v| !gc_core::js::truthy(v)))
        || (explicit_name.is_some() && selected_name != saved_name);
    InitialConfig {
        config,
        persisted_scale,
        persisted_skin,
        persist_initial,
    }
}
impl InitialConfig {
    /// Merge saved unknown fields with normalized persistent configuration; omit the temporary transition mode.
    #[must_use]
    pub fn persisted(&self, saved: &Value) -> Value {
        let mut values = self.config.as_object().cloned().unwrap_or_default();
        values.shift_remove("transitionMode");
        Value::Object(gc_core::runtime::merge_tui_config(
            Some(saved),
            &values,
            &json!(self.persisted_scale),
            &json!(self.persisted_skin),
        ))
    }
}

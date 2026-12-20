//! Action catalog and the typed portion needed for frame resolution.
use crate::characters::CharacterId;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// An action definition. Unrecognized properties retain their original JSON values and order.
///
/// Non-numeric `frameMs` and `playbackRate` are treated as absent; JS would return a truthy
/// non-number `frameMs` unchanged for static frames. Non-array `frames` and non-string elements
/// are treated as absent/filtered; JS would throw when mapping a truthy non-array or a non-string
/// element. The plugin catalog contains none of these malformed forms.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionDef {
    /// Action identifier.
    pub id: String,
    /// Bundled static frame names, including an intentionally empty array.
    pub frames: Option<Vec<String>>,
    /// Static frame duration in milliseconds.
    pub frame_ms: Option<f64>,
    /// Positive playback multiplier for cached frames.
    pub playback_rate: Option<f64>,
    /// All properties other than the typed fields.
    pub extra: Map<String, Value>,
}

impl ActionDef {
    /// Builds a typed action from one catalog element. Missing or non-string ids become empty.
    #[must_use]
    pub fn from_value(value: &Value) -> Self {
        let mut extra = value.as_object().cloned().unwrap_or_default();
        let id = extra
            .remove("id")
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let frames = extra.remove("frames").and_then(|v| {
            v.as_array().map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect()
            })
        });
        let frame_ms = extra.remove("frameMs").and_then(|v| v.as_f64());
        let playback_rate = extra.remove("playbackRate").and_then(|v| v.as_f64());
        Self {
            id,
            frames,
            frame_ms,
            playback_rate,
            extra,
        }
    }
    /// JS `frameMs || 450` for numeric inputs.
    #[must_use]
    pub fn static_frame_ms(&self) -> f64 {
        self.frame_ms
            .filter(|v| *v != 0.0 && !v.is_nan())
            .unwrap_or(450.0)
    }
    /// JS `Number.isFinite(rate) && rate > 0`.
    #[must_use]
    pub fn rate(&self) -> f64 {
        self.playback_rate
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(1.0)
    }
}

/// Gemini work variations as `(variant id, parent action id)`.
///
/// Their videos ship with the plugin but are not listed in `actions.json`, so they never
/// appear in the pose picker or the pinned-pose list.
pub const GEMINI_WORK_VARIANTS: [(&str, &str); 4] = [
    ("thinking_chin", "thinking"),
    ("coding_laptop", "coding"),
    ("running_console", "wrench"),
    ("reading_scroll", "reading"),
];

/// The parent action of a work variation of either character, or `id` itself.
///
/// A variation both characters have resolves to Gemini-chan's parent; use
/// [`CharacterId::base_action_id`] when the character is known.
#[must_use]
pub fn base_action_id(id: &str) -> &str {
    let gemini = CharacterId::Gemini.base_action_id(id);
    if gemini == id {
        CharacterId::Claude.base_action_id(id)
    } else {
        gemini
    }
}

/// The definition of a work variation: its parent's static frames under the variant's own id.
///
/// The variation plays at its native rate, so the parent's `playbackRate` is not inherited.
#[must_use]
pub fn variant_action(actions: &[ActionDef], id: &str) -> Option<ActionDef> {
    let base = CharacterId::Gemini.base_action_id(id);
    if base == id {
        return None;
    }
    let parent = actions.iter().find(|action| action.id == base)?;
    Some(ActionDef {
        id: id.to_owned(),
        playback_rate: None,
        ..parent.clone()
    })
}

/// A catalog is missing, invalid JSON, or not an array.
#[derive(Debug)]
pub struct LoadActionsError {
    path: PathBuf,
}
impl std::fmt::Display for LoadActionsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Could not read actions.json at {}", self.path.display())
    }
}
impl std::error::Error for LoadActionsError {}

/// Loads `sidecars/gemini_chan/actions.json`, requiring an array.
///
/// # Errors
/// Returns an error if the file is missing, invalid, or not an array.
pub fn load_actions(plugin_dir: &Path) -> Result<Vec<ActionDef>, LoadActionsError> {
    let path = plugin_dir.join("sidecars/gemini_chan/actions.json");
    let value =
        gc_core::json::read_json(&path).ok_or_else(|| LoadActionsError { path: path.clone() })?;
    let array = value.as_array().ok_or(LoadActionsError { path })?;
    Ok(array.iter().map(ActionDef::from_value).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn load_requires_an_array_and_keeps_extra_fields() {
        let root = tempfile::tempdir().unwrap();
        assert!(load_actions(root.path()).is_err());
        let path = root.path().join("sidecars/gemini_chan/actions.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{}").unwrap();
        assert!(load_actions(root.path()).is_err());
        std::fs::write(
            &path,
            r#"[{"id":"a","frameMs":0,"label":"hello","icon":"x"}]"#,
        )
        .unwrap();
        let actions = load_actions(root.path()).unwrap();
        assert_eq!(actions[0].extra["label"], "hello");
        assert_eq!(actions[0].extra["icon"], "x");
        assert_eq!(actions[0].static_frame_ms(), 450.0);
    }
    #[test]
    fn work_variants_inherit_parent_frames_but_not_playback_rate() {
        let actions = [ActionDef::from_value(
            &json!({"id":"wrench","frames":["coding_01.png"],"frameMs":300,"playbackRate":2}),
        )];
        let variant = variant_action(&actions, "running_console").unwrap();
        assert_eq!(variant.id, "running_console");
        assert_eq!(variant.frames, actions[0].frames);
        assert_eq!(variant.static_frame_ms(), 300.0);
        assert_eq!(variant.rate(), 1.0);
        assert_eq!(base_action_id("running_console"), "wrench");
        assert_eq!(base_action_id("wrench"), "wrench");
        assert_eq!(variant_action(&actions, "wrench"), None);
        assert_eq!(variant_action(&actions, "coding_laptop"), None, "no parent");
    }
    #[test]
    fn truthy_numbers_and_wrong_types() {
        for (value, expected) in [
            (json!(0), 450.0),
            (json!(-10), -10.0),
            (json!("100"), 450.0),
            (json!(true), 450.0),
            (json!({}), 450.0),
            (json!([]), 450.0),
        ] {
            let action = ActionDef::from_value(
                &json!({"id":"a", "frameMs":value, "playbackRate":"2", "frames":["a.png", 1]}),
            );
            assert_eq!(action.static_frame_ms(), expected);
            assert_eq!(action.rate(), 1.0);
            assert_eq!(action.frames, Some(vec!["a.png".into()]));
        }
        assert_eq!(ActionDef::from_value(&json!({"frames":"bad"})).frames, None);
        assert_eq!(ActionDef::from_value(&json!({"id":true})).id, "");
        assert_eq!(ActionDef::from_value(&json!(null)).id, "");
        assert_eq!(
            ActionDef::from_value(&json!({"frames":[]})).frames,
            Some(vec![])
        );
    }
}

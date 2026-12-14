//! Saved configuration and session-only overrides.

use std::{
    io,
    path::{Path, PathBuf},
};

use gc_core::{
    json::{WriteStyle, read_json, write_json_atomic},
    runtime::{
        apply_overlay_patch, overlay_saved, reset_overlay_positions, validate_overlay_patch,
    },
};
use serde_json::{Map, Value, json};

/// Overlay settings persisted separately from temporary CLI overrides.
pub struct OverlaySession {
    path: PathBuf,
    saved: Map<String, Value>,
    overrides: Map<String, Value>,
}

impl OverlaySession {
    /// Load saved settings, validating the supplied session overrides against them.
    #[must_use]
    pub fn load(path: &Path, overrides: &Value) -> Self {
        let raw = read_json(path);
        let saved = overlay_saved(raw.as_ref());
        let overrides = validate_overlay_patch(overrides, &saved);
        Self {
            path: path.to_path_buf(),
            saved,
            overrides,
        }
    }

    /// Return the current effective configuration.
    #[must_use]
    pub fn effective(&self) -> Map<String, Value> {
        apply_overlay_patch(&self.saved, &self.overrides)
    }

    /// Validate and persist a patch, removing the patched session overrides.
    ///
    /// # Errors
    /// Returns an I/O error if saving the configuration fails.
    pub fn set_config(&mut self, raw: &Value) -> io::Result<()> {
        let patch = validate_overlay_patch(raw, &self.effective());
        self.saved = apply_overlay_patch(&self.saved, &patch);
        for key in patch.keys() {
            self.overrides.remove(key);
        }
        self.persist()
    }

    /// Whether `key` currently comes from a session override.
    #[must_use]
    pub fn is_overridden(&self, key: &str) -> bool {
        self.overrides.contains_key(key)
    }

    /// Validate and apply a session-only patch; the saved settings and file stay untouched.
    pub fn set_override(&mut self, raw: &Value) {
        let patch = validate_overlay_patch(raw, &self.effective());
        self.overrides = apply_overlay_patch(&self.overrides, &patch);
    }

    /// Persist the always-show setting.
    ///
    /// # Errors
    /// Returns an I/O error if saving the configuration fails.
    pub fn set_always_show(&mut self, enabled: bool) -> io::Result<()> {
        self.set_config(&json!({"alwaysShow": enabled}))
    }

    /// Reset character margins and ring positions, including their overrides.
    ///
    /// # Errors
    /// Returns an I/O error if saving the configuration fails.
    pub fn reset_positions(&mut self) -> io::Result<()> {
        self.saved = reset_overlay_positions(&self.saved);
        for key in ["marginX", "marginY", "ctxPos", "quotaPos"] {
            self.overrides.remove(key);
        }
        self.persist()
    }

    fn persist(&self) -> io::Result<()> {
        write_json_atomic(
            &self.path,
            &Value::Object(self.saved.clone()),
            WriteStyle::Tui,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_preserve_unknown_fields_and_drop_patched_overrides() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"futureSetting":7,"showCtx":false}"#)?;
        let mut session =
            OverlaySession::load(&path, &json!({"ctxRingDisplay":"click", "marginX": -20}));
        session.set_config(&json!({"showCtx":true}))?;
        assert_eq!(session.effective()["ctxRingDisplay"], "click");
        session.reset_positions()?;
        assert_eq!(session.effective()["marginX"], 24);
        assert_eq!(
            read_json(&path).and_then(|v| v.get("futureSetting").cloned()),
            Some(json!(7))
        );
        Ok(())
    }

    #[test]
    fn session_overrides_never_reach_the_file() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"frameQuality":"hq"}"#)?;
        let mut session = OverlaySession::load(&path, &json!({}));
        assert!(!session.is_overridden("frameQuality"));
        session.set_override(&json!({"frameQuality":"standard", "size": "bad"}));
        assert!(session.is_overridden("frameQuality"));
        assert!(!session.is_overridden("size"));
        assert_eq!(session.effective()["frameQuality"], "standard");
        assert_eq!(
            read_json(&path).and_then(|v| v.get("frameQuality").cloned()),
            Some(json!("hq"))
        );
        Ok(())
    }
}

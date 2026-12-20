//! Companion characters and their asset layout, ported from `scripts/character-registry.mjs`
//! and `scripts/duet-assets.mjs` (plugin v2.0.0).

use std::path::{Path, PathBuf};

use crate::actions::ActionDef;

/// A companion character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CharacterId {
    /// Gemini-chan, the default.
    #[default]
    Gemini,
    /// Claude-chan.
    Claude,
}

impl CharacterId {
    /// Every character, in upstream order.
    pub const ALL: [Self; 2] = [Self::Gemini, Self::Claude];

    /// The configuration value.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::Claude => "claude",
        }
    }

    /// The display name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gemini => "Gemini-chan",
            Self::Claude => "Claude-chan",
        }
    }

    /// Parses a configuration value.
    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|character| character.id() == id)
    }

    /// The directory holding this character's `states` and `videos`.
    #[must_use]
    pub fn asset_dir(self, plugin_dir: &Path) -> PathBuf {
        match self {
            Self::Gemini => plugin_dir.join("assets"),
            Self::Claude => plugin_dir.join("assets/characters/claude"),
        }
    }

    /// The frame cache root. Gemini keeps the original layout.
    #[must_use]
    pub fn cache_dir(self, cache_dir: &Path) -> PathBuf {
        match self {
            Self::Gemini => cache_dir.to_path_buf(),
            Self::Claude => cache_dir.join("_characters/claude"),
        }
    }

    /// The media clip that shows `action_id` for this character.
    #[must_use]
    pub fn media_id(self, action_id: &str) -> &str {
        if self == Self::Gemini
            || CLAUDE_CORE_ACTIONS.contains(&action_id)
            || CLAUDE_WORK_VARIANTS.iter().any(|(id, _)| *id == action_id)
        {
            return action_id;
        }
        CLAUDE_FALLBACK
            .iter()
            .find(|(id, _)| *id == action_id)
            .map_or("idle", |(_, target)| target)
    }

    /// Work variations as `(variant id, parent action id)`.
    #[must_use]
    pub const fn work_variants(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Gemini => &crate::actions::GEMINI_WORK_VARIANTS,
            Self::Claude => &CLAUDE_WORK_VARIANTS,
        }
    }

    /// The parent action of one of this character's work variations, or `id` itself.
    #[must_use]
    pub fn base_action_id(self, id: &str) -> &str {
        self.work_variants()
            .iter()
            .find(|(variant, _)| *variant == id)
            .map_or(id, |(_, base)| base)
    }

    /// Whether the character offers `action_id` in pose menus.
    #[must_use]
    pub fn lists_action(self, action_id: &str) -> bool {
        self == Self::Gemini || CLAUDE_CORE_ACTIONS.contains(&action_id)
    }
}

/// The actions Claude-chan has art for.
pub const CLAUDE_CORE_ACTIONS: [&str; 14] = [
    "idle",
    "thinking",
    "coding",
    "reading",
    "running",
    "searching",
    "done",
    "error",
    "petting",
    "sleeping",
    "coffee",
    "proud",
    "low_quota",
    "wave",
];

/// Claude-chan's work variations as `(variant id, parent action id)`.
pub const CLAUDE_WORK_VARIANTS: [(&str, &str); 8] = [
    ("thinking_chin", "thinking"),
    ("thinking_pace", "thinking"),
    ("coding_laptop", "coding"),
    ("coding_glasses", "coding"),
    ("running_progress", "running"),
    ("running_console", "running"),
    ("reading_scroll", "reading"),
    ("reading_notes", "reading"),
];

/// Catalog actions without Claude art, as `(action id, core action shown instead)`.
pub const CLAUDE_FALLBACK: [(&str, &str); 23] = [
    ("reset_hype", "done"),
    ("sweat", "running"),
    ("music", "idle"),
    ("waiting", "idle"),
    ("magic", "done"),
    ("spin", "wave"),
    ("wrench", "running"),
    ("notes", "thinking"),
    ("brainstorm", "thinking"),
    ("dangling", "idle"),
    ("eat_tokens", "coffee"),
    ("edge_peek", "wave"),
    ("holo_desk", "coding"),
    ("holo_panels", "searching"),
    ("pout_turn", "proud"),
    ("morning_stretch", "wave"),
    ("noon_wrist_stretch", "wave"),
    ("evening_lamp", "done"),
    ("bedtime_blanket", "sleeping"),
    ("planet_flick", "running"),
    ("pet_nuzzle", "petting"),
    ("head_tilt_wait", "idle"),
    ("quota_half", "idle"),
];

/// The static definition of one Claude-chan clip.
#[must_use]
pub fn claude_media_action(media_id: &str) -> ActionDef {
    ActionDef {
        id: media_id.to_owned(),
        frames: Some(vec![
            format!("{media_id}_01.png"),
            format!("{media_id}_02.png"),
        ]),
        frame_ms: Some(450.0),
        playback_rate: Some(1.0),
        extra: serde_json::Map::new(),
    }
}

/// Duet scenes the plugin may ship, in discovery order.
pub const DUET_SCENES: [&str; 4] = ["highfive", "parallel", "relief", "relief_claude"];

/// The source video of a duet scene, when the plugin ships it as a regular file.
#[must_use]
pub fn duet_video(plugin_dir: &Path, scene: &str) -> Option<PathBuf> {
    if !DUET_SCENES.contains(&scene) {
        return None;
    }
    let directory = plugin_dir.join("assets/duets");
    let path = directory.join(format!("{scene}.webm"));
    let resolved = std::fs::canonicalize(&path).ok()?;
    (resolved.is_file() && resolved.parent()? == std::fs::canonicalize(&directory).ok()?)
        .then_some(path)
}

/// The frame cache directory of a duet scene.
#[must_use]
pub fn duet_cache_dir(cache_dir: &Path, scene: &str) -> PathBuf {
    cache_dir.join("_duets").join(scene)
}

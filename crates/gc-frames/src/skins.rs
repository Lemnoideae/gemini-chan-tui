//! Skin packs, ported from `scanSkinPackDirectory` in the upstream `scripts/asset-resolver.mjs`
//! (plugin v1.2.0): the validated data model and [`discover_skin_packs`].

mod discover;

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::Value;

use crate::characters::CharacterId;

pub use discover::discover_skin_packs;

/// One media file of a pack, identified by device and inode when it was discovered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinFile {
    /// Absolute path inside the pack directory.
    pub path: PathBuf,
    /// Device number (`st_dev`).
    pub dev: u64,
    /// Inode number (`st_ino`).
    pub ino: u64,
}

/// Visual override of one action. Validation guarantees at least one field is set and that every
/// name is a key of [`SkinPack::files`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SkinOverride {
    /// `.webm` file name, extracted into `<cache>/_skins/<pack>/<action>`.
    pub video: Option<String>,
    /// `.png` file names shown as a static sequence.
    pub frames: Option<Vec<String>>,
}

/// A validated skin pack.
#[derive(Debug, Clone, PartialEq)]
pub struct SkinPack {
    /// Directory name, which is also the selection id.
    pub id: String,
    /// The character the pack restyles (`characterId`, default Gemini-chan).
    pub character: CharacterId,
    /// Display name (`name`, or `name.en`, or the id).
    pub name: String,
    /// Localized names when `name` is an object, in file order.
    pub names: Option<Vec<(String, String)>>,
    /// Overrides by action id, in file order.
    pub actions: Vec<(String, SkinOverride)>,
    /// Raw `autoTrigger` (validated; interpreted by the engine in P3).
    pub auto_trigger: Option<Value>,
    /// Raw `calendar` (validated; interpreted by the engine in P3).
    pub calendar: Option<Value>,
    /// Routine period the pack belongs to.
    pub period: Option<String>,
    /// Selection priority (a safe integer).
    pub priority: i64,
    /// Flat media files by file name.
    pub files: BTreeMap<String, SkinFile>,
}

impl SkinPack {
    /// Returns the override for `action_id`, if the pack declares one.
    #[must_use]
    pub fn action(&self, action_id: &str) -> Option<&SkinOverride> {
        self.actions
            .iter()
            .find_map(|(id, value)| (id == action_id).then_some(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_should_find_override_by_id() {
        let pack = SkinPack {
            id: "p".into(),
            character: CharacterId::Gemini,
            name: "P".into(),
            names: None,
            actions: vec![(
                "idle".into(),
                SkinOverride {
                    video: Some("idle.webm".into()),
                    frames: None,
                },
            )],
            auto_trigger: None,
            calendar: None,
            period: None,
            priority: 0,
            files: BTreeMap::new(),
        };
        assert_eq!(
            (
                pack.action("idle").and_then(|o| o.video.as_deref()),
                pack.action("wave")
            ),
            (Some("idle.webm"), None)
        );
    }
}

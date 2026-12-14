//! Port of `getPaths()` in `src/paths.mjs`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Environment variable that overrides [`Paths::plugin_dir`].
pub const PLUGIN_DIR_ENV: &str = "GEMINI_CHAN_PLUGIN_DIR";
/// Environment variable that overrides [`Paths::runtime_dir`].
pub const DATA_DIR_ENV: &str = "GEMINI_CHAN_DATA_DIR";
/// Environment variable that overrides [`Paths::frame_cache_dir`].
pub const CACHE_DIR_ENV: &str = "GEMINI_CHAN_CACHE_DIR";

/// Every location the companion reads or writes, resolved once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// Installed upstream plugin (`~/.gemini/config/plugins/gemini-chan`).
    pub plugin_dir: PathBuf,
    /// Runtime directory shared with the upstream plugin (`~/.antigravity-gemini-chan`).
    pub runtime_dir: PathBuf,
    /// User skin packs (`<runtime>/packs/skins`).
    pub skin_packs_dir: PathBuf,
    /// Upstream hook state (`state.json`).
    pub hook_state_path: PathBuf,
    /// TUI hook hint (`tui-hook-hint.json`).
    pub hook_hint_path: PathBuf,
    /// Overlay settings (`overlay-config.json`).
    pub overlay_config_path: PathBuf,
    /// Overlay process id (`overlay.pid`).
    pub overlay_pid_path: PathBuf,
    /// Upstream quota snapshot (`quota-snapshot.json`).
    pub quota_snapshot_path: PathBuf,
    /// Upstream routine greeting claims (`routine-greetings.json`).
    pub routine_greetings_path: PathBuf,
    /// CLI telemetry written by the statusline bridge (`cli-telemetry.json`).
    pub telemetry_path: PathBuf,
    /// TUI settings (`tui-config.json`).
    pub tui_config_path: PathBuf,
    /// Upstream custom quotes (`custom-quotes.json`).
    pub custom_quotes_path: PathBuf,
    /// Extracted frame cache (`~/.cache/gemini-chan-tui/frames`).
    pub frame_cache_dir: PathBuf,
}

impl Paths {
    /// Resolves the paths from the process environment and the home directory.
    ///
    /// Returns `None` only when no home directory can be determined.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        let home = std::env::home_dir()?;
        Some(Self::resolve(&home, |name| std::env::var_os(name)))
    }

    /// Resolves the paths for `home`, reading overrides through `env`.
    ///
    /// An override that is unset or empty falls back to the default, like `||` in JavaScript.
    #[must_use]
    pub fn resolve(home: &Path, env: impl Fn(&str) -> Option<OsString>) -> Self {
        let pick = |name: &str, default: PathBuf| {
            env(name)
                .filter(|value| !value.is_empty())
                .map_or(default, PathBuf::from)
        };
        let plugin_dir = pick(
            PLUGIN_DIR_ENV,
            home.join(".gemini/config/plugins/gemini-chan"),
        );
        let runtime_dir = pick(DATA_DIR_ENV, home.join(".antigravity-gemini-chan"));
        let frame_cache_dir = pick(CACHE_DIR_ENV, home.join(".cache/gemini-chan-tui/frames"));
        let file = |name: &str| runtime_dir.join(name);
        Self {
            skin_packs_dir: runtime_dir.join("packs").join("skins"),
            hook_state_path: file("state.json"),
            hook_hint_path: file("tui-hook-hint.json"),
            overlay_config_path: file("overlay-config.json"),
            overlay_pid_path: file("overlay.pid"),
            quota_snapshot_path: file("quota-snapshot.json"),
            routine_greetings_path: file("routine-greetings.json"),
            telemetry_path: file("cli-telemetry.json"),
            tui_config_path: file("tui-config.json"),
            custom_quotes_path: file("custom-quotes.json"),
            plugin_dir,
            runtime_dir,
            frame_cache_dir,
        }
    }
}

/// High-quality frame cache next to `frame_cache_dir` (`<parent>/frames-hq`).
///
/// Deriving it from the standard cache keeps a custom [`CACHE_DIR_ENV`] isolated.
#[must_use]
pub fn hq_frame_cache_dir(frame_cache_dir: &Path) -> PathBuf {
    frame_cache_dir.parent().map_or_else(
        || PathBuf::from("frames-hq"),
        |parent| parent.join("frames-hq"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let pairs: Vec<(String, OsString)> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), OsString::from(v)))
            .collect();
        move |name| {
            pairs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.clone())
        }
    }

    #[test]
    fn defaults_should_live_under_home() {
        let paths = Paths::resolve(Path::new("/h"), env_of(&[]));
        assert_eq!(
            (
                paths.plugin_dir,
                paths.runtime_dir,
                paths.frame_cache_dir,
                paths.skin_packs_dir,
                paths.tui_config_path,
            ),
            (
                PathBuf::from("/h/.gemini/config/plugins/gemini-chan"),
                PathBuf::from("/h/.antigravity-gemini-chan"),
                PathBuf::from("/h/.cache/gemini-chan-tui/frames"),
                PathBuf::from("/h/.antigravity-gemini-chan/packs/skins"),
                PathBuf::from("/h/.antigravity-gemini-chan/tui-config.json"),
            )
        );
    }

    #[test]
    fn overrides_should_replace_defaults_and_move_runtime_files() {
        let paths = Paths::resolve(
            Path::new("/h"),
            env_of(&[
                (PLUGIN_DIR_ENV, "/p"),
                (DATA_DIR_ENV, "/d"),
                (CACHE_DIR_ENV, "/c"),
            ]),
        );
        assert_eq!(
            (
                paths.plugin_dir,
                paths.overlay_config_path,
                paths.frame_cache_dir
            ),
            (
                PathBuf::from("/p"),
                PathBuf::from("/d/overlay-config.json"),
                PathBuf::from("/c")
            )
        );
    }

    #[test]
    fn hq_frame_cache_should_be_a_sibling_of_the_frame_cache() {
        let paths = Paths::resolve(Path::new("/h"), env_of(&[]));
        assert_eq!(
            hq_frame_cache_dir(&paths.frame_cache_dir),
            PathBuf::from("/h/.cache/gemini-chan-tui/frames-hq")
        );
        let custom = Paths::resolve(
            Path::new("/h"),
            env_of(&[(CACHE_DIR_ENV, "/tmp/test/frames")]),
        );
        assert_eq!(
            hq_frame_cache_dir(&custom.frame_cache_dir),
            PathBuf::from("/tmp/test/frames-hq")
        );
        assert_eq!(
            hq_frame_cache_dir(Path::new("/")),
            PathBuf::from("frames-hq")
        );
        assert_eq!(
            hq_frame_cache_dir(Path::new("frames")),
            PathBuf::from("frames-hq")
        );
    }

    #[test]
    fn empty_override_should_fall_back_like_javascript_or() {
        let paths = Paths::resolve(Path::new("/h"), env_of(&[(DATA_DIR_ENV, "")]));
        assert_eq!(
            paths.runtime_dir,
            PathBuf::from("/h/.antigravity-gemini-chan")
        );
    }
}

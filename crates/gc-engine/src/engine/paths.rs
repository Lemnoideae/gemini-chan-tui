//! Explicit JS-compatible companion path view; no process environment is read here.
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Complete path getter returned by the companion engine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanionPaths {
    /// Plugin root.
    pub plugin_dir: PathBuf,
    /// Runtime root.
    pub runtime_dir: PathBuf,
    /// User skin packs.
    pub skin_packs_dir: PathBuf,
    /// Hook state.
    pub hook_state_path: PathBuf,
    /// Hook hint.
    pub hook_hint_path: PathBuf,
    /// Overlay configuration.
    pub overlay_config_path: PathBuf,
    /// Overlay PID.
    pub overlay_pid_path: PathBuf,
    /// Quota snapshot.
    pub quota_snapshot_path: PathBuf,
    /// Daily greeting claims.
    pub routine_greetings_path: PathBuf,
    /// CLI telemetry.
    pub telemetry_path: PathBuf,
    /// TUI configuration.
    pub tui_config_path: PathBuf,
    /// Custom quotes.
    pub custom_quotes_path: PathBuf,
    /// Extracted frames.
    pub frame_cache_dir: PathBuf,
}
impl CompanionPaths {
    /// Construct explicit defaults, equivalent to `getPaths()` with supplied roots.
    #[must_use]
    pub fn new(plugin: PathBuf, runtime: PathBuf, cache: PathBuf) -> Self {
        Self {
            plugin_dir: plugin,
            skin_packs_dir: runtime.join("packs/skins"),
            hook_state_path: runtime.join("state.json"),
            hook_hint_path: runtime.join("tui-hook-hint.json"),
            overlay_config_path: runtime.join("overlay-config.json"),
            overlay_pid_path: runtime.join("overlay.pid"),
            quota_snapshot_path: runtime.join("quota-snapshot.json"),
            routine_greetings_path: runtime.join("routine-greetings.json"),
            telemetry_path: runtime.join("cli-telemetry.json"),
            tui_config_path: runtime.join("tui-config.json"),
            custom_quotes_path: runtime.join("custom-quotes.json"),
            runtime_dir: runtime,
            frame_cache_dir: cache,
        }
    }
    /// Apply the JS runtime-root override rule. The four dependent paths are moved
    /// only when unchanged from their defaults; other fields retain their values.
    pub fn override_runtime_dir(&mut self, runtime: &Path) {
        if runtime == self.runtime_dir {
            return;
        }
        if self.skin_packs_dir == self.runtime_dir.join("packs/skins") {
            self.skin_packs_dir = runtime.join("packs/skins");
        }
        if self.hook_hint_path == self.runtime_dir.join("tui-hook-hint.json") {
            self.hook_hint_path = runtime.join("tui-hook-hint.json");
        }
        if self.quota_snapshot_path == self.runtime_dir.join("quota-snapshot.json") {
            self.quota_snapshot_path = runtime.join("quota-snapshot.json");
        }
        if self.routine_greetings_path == self.runtime_dir.join("routine-greetings.json") {
            self.routine_greetings_path = runtime.join("routine-greetings.json");
        }
        self.runtime_dir = runtime.to_path_buf();
    }
}

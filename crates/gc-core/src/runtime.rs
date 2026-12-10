//! Typed runtime-file views and JavaScript-compatible merge operations.

mod merge;
mod views;
pub use merge::*;
pub use views::*;

use crate::{
    json::{WriteStyle, write_json_atomic},
    paths::Paths,
};
use serde_json::Value;
use std::{io, path::Path};

/// The eight runtime JSON files shared with JavaScript.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeFile {
    /// TUI settings.
    TuiConfig,
    /// Overlay settings.
    OverlayConfig,
    /// Hook hint.
    HookHint,
    /// CLI telemetry.
    Telemetry,
    /// Upstream hook state.
    HookState,
    /// Upstream greeting claims.
    RoutineGreetings,
    /// Upstream quota cache.
    QuotaSnapshot,
    /// Upstream user quotes.
    CustomQuotes,
}
impl RuntimeFile {
    /// Resolves this file from the supplied paths.
    #[must_use]
    pub fn path(self, paths: &Paths) -> &Path {
        match self {
            Self::TuiConfig => &paths.tui_config_path,
            Self::OverlayConfig => &paths.overlay_config_path,
            Self::HookHint => &paths.hook_hint_path,
            Self::Telemetry => &paths.telemetry_path,
            Self::HookState => &paths.hook_state_path,
            Self::RoutineGreetings => &paths.routine_greetings_path,
            Self::QuotaSnapshot => &paths.quota_snapshot_path,
            Self::CustomQuotes => &paths.custom_quotes_path,
        }
    }
    /// The newline convention used by the JavaScript owner.
    #[must_use]
    pub fn owner_style(self) -> WriteStyle {
        match self {
            Self::TuiConfig | Self::OverlayConfig | Self::HookHint | Self::Telemetry => {
                WriteStyle::Tui
            }
            _ => WriteStyle::Upstream,
        }
    }
}
/// Writes TUI-owned files only. Upstream-owned files require locking in a later phase.
///
/// # Errors
/// Returns permission denied for upstream files, or an I/O error from the atomic writer.
pub fn write_runtime_file(paths: &Paths, file: RuntimeFile, value: &Value) -> io::Result<()> {
    if matches!(
        file,
        RuntimeFile::HookState
            | RuntimeFile::RoutineGreetings
            | RuntimeFile::QuotaSnapshot
            | RuntimeFile::CustomQuotes
    ) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "upstream-owned runtime file requires its own writer",
        ));
    }
    write_json_atomic(file.path(paths), value, file.owner_style())
}

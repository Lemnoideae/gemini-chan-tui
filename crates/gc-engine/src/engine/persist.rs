//! Debounced atomic persistence for the companion configuration.
use super::config::InitialConfig;
use crate::Rng;
use std::{
    io,
    path::{Path, PathBuf},
};
/// The saved config snapshot remains fixed across writes, matching the JS engine closure.
#[derive(Debug)]
pub struct ConfigPersistence {
    path: PathBuf,
    saved: serde_json::Value,
    deadline: Option<f64>,
}
impl ConfigPersistence {
    /// Construct a persistence state. The caller must apply `persist_initial` at startup.
    #[must_use]
    pub fn new(path: PathBuf, saved: serde_json::Value) -> Self {
        Self {
            path,
            saved,
            deadline: None,
        }
    }
    /// Reschedule the 500 ms debounce deadline on the caller's monotonic timer clock.
    pub fn schedule(&mut self, now_ms: f64) {
        self.deadline = Some(now_ms + 500.0);
    }
    /// Current timer deadline, for the host event loop to arrange a wakeup.
    #[must_use]
    pub fn deadline(&self) -> Option<f64> {
        self.deadline
    }
    /// Immediately write the latest config and cancel any pending debounce.
    ///
    /// The caller should suppress I/O errors at the TUI boundary, as JavaScript does.
    /// A successful directory creation consumes one shared RNG draw, even if the later write fails.
    ///
    /// # Errors
    /// Returns an I/O error when the directory, temporary file or rename fails.
    pub fn persist(&mut self, config: &InitialConfig, rng: &mut impl Rng) -> io::Result<()> {
        self.deadline = None;
        ensure_parent(&self.path)?;
        let _ = rng.next_f64();
        gc_core::json::write_json_atomic(
            &self.path,
            &config.persisted(&self.saved),
            gc_core::json::WriteStyle::Tui,
        )
    }
    /// Fire a due timer, returning `None` when no write was due.
    ///
    /// The event loop must wake at `deadline`, not only when a frame is rendered.
    pub fn run_due(
        &mut self,
        now_ms: f64,
        config: &InitialConfig,
        rng: &mut impl Rng,
    ) -> Option<io::Result<()>> {
        self.deadline.filter(|at| now_ms >= *at)?;
        Some(self.persist(config, rng))
    }
    /// Flush a pending timer immediately, or do nothing when no timer is pending.
    pub fn flush(&mut self, config: &InitialConfig, rng: &mut impl Rng) -> Option<io::Result<()>> {
        self.deadline?;
        Some(self.persist(config, rng))
    }
}
fn ensure_parent(path: &Path) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)
}

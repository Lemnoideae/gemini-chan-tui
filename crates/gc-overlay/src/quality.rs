//! Frame quality switching: which extracted frames the overlay shows, and the
//! background worker that extracts the high-quality set on demand.
//!
//! [`QualityState`] is a pure state machine; the application carries out the
//! [`Step`]s it returns. [`Worker`] runs one cancellable extraction on its own thread.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

use gc_core::paths::hq_frame_cache_dir;
use gc_frames::extract::{
    DEFAULT_FPS, ExtractOptions, ExtractScope, HQ_HEIGHT, HQ_WIDTH, entries,
    extract_webm_frames_with_cancel, is_cache_ready,
};

use crate::sprite::{HQ_SPRITE_DIR, STANDARD_SPRITE_DIR};

/// Frame resolution the overlay renders.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Quality {
    /// 392×252 frames in the shared frame cache.
    #[default]
    Standard,
    /// 560×360 frames in the sibling `frames-hq` cache.
    Hq,
}

impl Quality {
    /// Parse a `frameQuality` value; anything but `"hq"` is standard.
    #[must_use]
    pub fn parse(value: &str) -> Self {
        if value == "hq" {
            Self::Hq
        } else {
            Self::Standard
        }
    }

    /// Disk sprite cache directory for this quality.
    #[must_use]
    pub const fn sprite_dir(self) -> &'static str {
        match self {
            Self::Standard => STANDARD_SPRITE_DIR,
            Self::Hq => HQ_SPRITE_DIR,
        }
    }
}

/// Whether the high-quality frames can be shown right away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readiness {
    /// Every entry has reusable frames.
    Ready,
    /// Frames must be extracted first; `total` entries will be processed.
    Missing {
        /// Number of entries the worker will process.
        total: usize,
    },
    /// The catalog cannot be read, so extraction cannot succeed either.
    Error,
}

/// A status bubble about the extraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Extraction started with `total` entries.
    Started {
        /// Number of entries to process.
        total: usize,
    },
    /// High-quality frames are now shown.
    Completed,
    /// Extraction failed; standard frames stay.
    Failed,
}

impl Status {
    /// Label key below `overlay.`.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Started { .. } => "frameQuality.started",
            Self::Completed => "frameQuality.completed",
            Self::Failed => "frameQuality.failed",
        }
    }
}

/// What the worker reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtractEventKind {
    /// `done` of `total` entries are processed.
    Progress {
        /// Entries finished, cached ones included.
        done: usize,
        /// All entries.
        total: usize,
    },
    /// Every entry was processed.
    Finished,
    /// The run stopped because it was cancelled.
    Cancelled,
    /// The run stopped with an error.
    Failed(String),
}

/// A worker report, tagged with the run that produced it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractEvent {
    /// Run identifier from [`Step::Spawn`]; reports of older runs are ignored.
    pub generation: u64,
    /// The report.
    pub kind: ExtractEventKind,
}

/// An action the application performs for [`QualityState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Show the frames of this quality: engine frame cache and disk sprite cache.
    Use(Quality),
    /// Start a worker run with this generation.
    Spawn(u64),
    /// Stop the running worker.
    Cancel,
    /// Publish extraction progress; `None` is idle.
    Progress(Option<(usize, usize)>),
    /// Show a status bubble.
    Status(Status),
    /// Make `"standard"` the effective setting again.
    Revert,
}

/// Desired and shown quality, and the single worker run that may connect them.
#[derive(Debug, Default)]
pub struct QualityState {
    active: Quality,
    desired: Quality,
    worker: Option<u64>,
    generation: u64,
}

impl QualityState {
    /// Quality currently shown.
    #[must_use]
    pub fn active(&self) -> Quality {
        self.active
    }

    /// Quality last asked for.
    #[must_use]
    pub fn desired(&self) -> Quality {
        self.desired
    }

    /// Whether a worker run is in flight.
    #[must_use]
    pub fn extracting(&self) -> bool {
        self.worker.is_some()
    }

    /// Ask for `quality`; `readiness` matters only for [`Quality::Hq`].
    pub fn desire(&mut self, quality: Quality, readiness: Readiness) -> Vec<Step> {
        self.desired = quality;
        match (quality, readiness) {
            (Quality::Standard, _) => {
                let mut steps = self.stop_worker();
                steps.extend(self.show(Quality::Standard));
                steps
            }
            (Quality::Hq, Readiness::Ready) => {
                let mut steps = self.stop_worker();
                steps.extend(self.show(Quality::Hq));
                steps
            }
            // Single flight: an active run already works towards this.
            (Quality::Hq, Readiness::Missing { .. }) if self.worker.is_some() => Vec::new(),
            (Quality::Hq, Readiness::Missing { total }) => {
                self.generation += 1;
                self.worker = Some(self.generation);
                vec![
                    Step::Spawn(self.generation),
                    Step::Progress(Some((0, total))),
                    Step::Status(Status::Started { total }),
                ]
            }
            (Quality::Hq, Readiness::Error) => self.fail(),
        }
    }

    /// Handle a worker report; `ready` is consulted once a run finished.
    pub fn on_event(&mut self, event: &ExtractEvent, ready: impl FnOnce() -> bool) -> Vec<Step> {
        if self.worker != Some(event.generation) {
            return Vec::new();
        }
        match &event.kind {
            ExtractEventKind::Progress { done, total } => {
                vec![Step::Progress(Some((*done, *total)))]
            }
            ExtractEventKind::Cancelled => {
                self.worker = None;
                vec![Step::Progress(None)]
            }
            ExtractEventKind::Finished => {
                self.worker = None;
                if self.desired != Quality::Hq {
                    return vec![Step::Progress(None)];
                }
                if !ready() {
                    return self.fail();
                }
                let mut steps = vec![Step::Progress(None)];
                steps.extend(self.show(Quality::Hq));
                steps.push(Step::Status(Status::Completed));
                steps
            }
            ExtractEventKind::Failed(_) => {
                self.worker = None;
                self.fail()
            }
        }
    }

    fn show(&mut self, quality: Quality) -> Option<Step> {
        (self.active != quality).then(|| {
            self.active = quality;
            Step::Use(quality)
        })
    }

    fn stop_worker(&mut self) -> Vec<Step> {
        if self.worker.take().is_some() {
            vec![Step::Cancel, Step::Progress(None)]
        } else {
            Vec::new()
        }
    }

    fn fail(&mut self) -> Vec<Step> {
        self.desired = Quality::Standard;
        let mut steps = vec![
            Step::Progress(None),
            Step::Status(Status::Failed),
            Step::Revert,
        ];
        steps.extend(self.show(Quality::Standard));
        steps
    }
}

/// Where the frames of each quality live and where they are extracted from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualityDirs {
    /// Installed plugin with the source videos.
    pub plugin_dir: PathBuf,
    /// User skin packs.
    pub skin_packs_dir: PathBuf,
    /// Standard frame cache.
    pub standard: PathBuf,
    /// High-quality frame cache.
    pub hq: PathBuf,
}

impl QualityDirs {
    /// Directories for a standard frame cache; the high-quality one is its sibling.
    #[must_use]
    pub fn new(plugin_dir: &Path, skin_packs_dir: &Path, frame_cache_dir: &Path) -> Self {
        Self {
            plugin_dir: plugin_dir.to_path_buf(),
            skin_packs_dir: skin_packs_dir.to_path_buf(),
            standard: frame_cache_dir.to_path_buf(),
            hq: hq_frame_cache_dir(frame_cache_dir),
        }
    }

    /// Frame cache of `quality`.
    #[must_use]
    pub fn frame_cache_dir(&self, quality: Quality) -> &Path {
        match quality {
            Quality::Standard => &self.standard,
            Quality::Hq => &self.hq,
        }
    }

    /// Extraction settings of the high-quality frames.
    #[must_use]
    pub fn hq_options(&self) -> ExtractOptions<'_> {
        ExtractOptions {
            plugin_dir: &self.plugin_dir,
            cache_dir: &self.hq,
            skin_packs_dir: &self.skin_packs_dir,
            fps: DEFAULT_FPS,
            width: HQ_WIDTH,
            height: Some(HQ_HEIGHT),
            force: false,
            scope: ExtractScope::All,
        }
    }

    /// Whether the high-quality frames can be shown now. Never runs `ffmpeg`.
    #[must_use]
    pub fn readiness(&self) -> Readiness {
        let options = self.hq_options();
        match is_cache_ready(&options) {
            Ok(true) => Readiness::Ready,
            Ok(false) => match entries(&options) {
                Ok(list) => Readiness::Missing { total: list.len() },
                Err(error) => {
                    eprintln!("frame quality: {error}");
                    Readiness::Error
                }
            },
            Err(error) => {
                eprintln!("frame quality: {error}");
                Readiness::Error
            }
        }
    }
}

/// One background extraction run. Dropping it cancels the run and waits for it,
/// so that no `ffmpeg` outlives the overlay even on an error path.
#[derive(Debug)]
pub struct Worker {
    cancel: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Worker {
    /// Extract the high-quality frames on a new thread, reporting through `sink`.
    /// The last report is always `Finished`, `Cancelled` or `Failed`.
    ///
    /// # Errors
    /// Returns an error if the thread cannot be created.
    pub fn spawn(
        dirs: QualityDirs,
        generation: u64,
        sink: impl Fn(ExtractEvent) + Send + 'static,
    ) -> io::Result<Self> {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let handle = thread::Builder::new()
            .name("hq-extract".into())
            .spawn(move || {
                let send = |kind| sink(ExtractEvent { generation, kind });
                let result = extract_webm_frames_with_cancel(
                    &dirs.hq_options(),
                    &flag,
                    |done, total, _, _, _| {
                        send(ExtractEventKind::Progress { done, total });
                    },
                );
                send(match result {
                    Ok(Some(_)) => ExtractEventKind::Finished,
                    Ok(None) => ExtractEventKind::Cancelled,
                    Err(error) => ExtractEventKind::Failed(error.to_string()),
                });
            })?;
        Ok(Self {
            cancel,
            handle: Some(handle),
        })
    }

    /// Cancel the run and wait for it; a running `ffmpeg` is killed within about 50 ms.
    pub fn stop(self) {
        drop(self);
    }

    /// Wait for a run that already reported its end, without cancelling it.
    pub fn join(mut self) {
        if let Some(handle) = self.handle.take() {
            // A panicked worker has nothing left to clean up.
            let _ = handle.join();
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            self.cancel.store(true, Ordering::Relaxed);
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MISSING: Readiness = Readiness::Missing { total: 3 };
    const NOTHING: [Step; 0] = [];

    fn event(generation: u64, kind: ExtractEventKind) -> ExtractEvent {
        ExtractEvent { generation, kind }
    }

    #[test]
    fn hq_with_ready_frames_switches_at_once() {
        let mut state = QualityState::default();
        assert_eq!(
            state.desire(Quality::Hq, Readiness::Ready),
            [Step::Use(Quality::Hq)]
        );
        assert_eq!(state.active(), Quality::Hq);
        assert_eq!(state.desire(Quality::Hq, Readiness::Ready), NOTHING);
        assert_eq!(
            state.desire(Quality::Standard, Readiness::Ready),
            [Step::Use(Quality::Standard)]
        );
    }

    #[test]
    fn missing_frames_spawn_a_single_worker() {
        let mut state = QualityState::default();
        assert_eq!(
            state.desire(Quality::Hq, MISSING),
            [
                Step::Spawn(1),
                Step::Progress(Some((0, 3))),
                Step::Status(Status::Started { total: 3 })
            ]
        );
        assert!(state.extracting());
        assert!(
            state.desire(Quality::Hq, MISSING).is_empty(),
            "single flight"
        );
        assert_eq!(state.active(), Quality::Standard);
        assert_eq!(
            state.on_event(
                &event(1, ExtractEventKind::Progress { done: 2, total: 3 }),
                || { panic!("not finished") }
            ),
            [Step::Progress(Some((2, 3)))]
        );
    }

    #[test]
    fn standard_cancels_a_running_extraction() {
        let mut state = QualityState::default();
        state.desire(Quality::Hq, MISSING);
        assert_eq!(
            state.desire(Quality::Standard, Readiness::Ready),
            [Step::Cancel, Step::Progress(None)]
        );
        assert!(!state.extracting());
        // Late reports of the cancelled run change nothing, finished or not.
        for kind in [
            ExtractEventKind::Progress { done: 3, total: 3 },
            ExtractEventKind::Finished,
            ExtractEventKind::Cancelled,
        ] {
            assert_eq!(state.on_event(&event(1, kind), || true), NOTHING);
        }
        assert_eq!(state.active(), Quality::Standard);
        // A new run gets a new generation, so the old one cannot be mistaken for it.
        assert_eq!(state.desire(Quality::Hq, MISSING)[0], Step::Spawn(2));
        assert_eq!(
            state.on_event(&event(1, ExtractEventKind::Finished), || true),
            NOTHING
        );
    }

    #[test]
    fn completion_switches_only_while_hq_is_still_wanted() {
        let mut state = QualityState::default();
        state.desire(Quality::Hq, MISSING);
        assert_eq!(
            state.on_event(&event(1, ExtractEventKind::Finished), || true),
            [
                Step::Progress(None),
                Step::Use(Quality::Hq),
                Step::Status(Status::Completed)
            ]
        );
        assert_eq!(state.active(), Quality::Hq);
        assert!(!state.extracting());
    }

    #[test]
    fn failure_reverts_to_standard() {
        let mut state = QualityState::default();
        state.desire(Quality::Hq, MISSING);
        let failed = event(1, ExtractEventKind::Failed("ffmpeg: not found".into()));
        assert_eq!(
            state.on_event(&failed, || panic!("not finished")),
            [
                Step::Progress(None),
                Step::Status(Status::Failed),
                Step::Revert
            ]
        );
        assert_eq!(state.desired(), Quality::Standard);
        assert!(!state.extracting());
        // A finished run whose frames are still not usable fails the same way.
        state.desire(Quality::Hq, MISSING);
        assert_eq!(
            state.on_event(&event(2, ExtractEventKind::Finished), || false),
            [
                Step::Progress(None),
                Step::Status(Status::Failed),
                Step::Revert
            ]
        );
        // An unreadable catalog fails without a worker.
        assert_eq!(
            state.desire(Quality::Hq, Readiness::Error),
            [
                Step::Progress(None),
                Step::Status(Status::Failed),
                Step::Revert
            ]
        );
        assert!(!state.extracting());
    }

    #[test]
    fn cancelled_reports_return_to_idle() {
        let mut state = QualityState::default();
        state.desire(Quality::Hq, MISSING);
        assert_eq!(
            state.on_event(&event(1, ExtractEventKind::Cancelled), || true),
            [Step::Progress(None)]
        );
        assert!(!state.extracting());
        assert_eq!(state.active(), Quality::Standard);
    }

    fn worker_events(dirs: QualityDirs) -> Vec<ExtractEventKind> {
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker = Worker::spawn(dirs, 7, move |event| {
            let _ = sender.send(event);
        });
        assert!(worker.is_ok());
        let events: Vec<_> = receiver.iter().collect();
        assert!(events.iter().all(|event| event.generation == 7));
        if let Ok(worker) = worker {
            worker.join();
        }
        events.into_iter().map(|event| event.kind).collect()
    }

    fn plugin(actions: Option<&str>) -> std::io::Result<(tempfile::TempDir, QualityDirs)> {
        let root = tempfile::tempdir()?;
        let plugin = root.path().join("plugin");
        let sidecar = plugin.join("sidecars/gemini_chan");
        std::fs::create_dir_all(&sidecar)?;
        if let Some(actions) = actions {
            std::fs::write(sidecar.join("actions.json"), actions)?;
        }
        let dirs = QualityDirs::new(
            &plugin,
            &root.path().join("packs/skins"),
            &root.path().join("cache/frames"),
        );
        Ok((root, dirs))
    }

    #[test]
    fn worker_reports_progress_then_finished() -> std::io::Result<()> {
        // Without videos nothing needs ffmpeg; every entry still reports progress.
        let (_root, dirs) = plugin(Some(r#"[{"id":"a"},{"id":"b"}]"#))?;
        assert_eq!(dirs.readiness(), Readiness::Missing { total: 2 });
        assert_eq!(
            worker_events(dirs),
            [
                ExtractEventKind::Progress { done: 1, total: 2 },
                ExtractEventKind::Progress { done: 2, total: 2 },
                ExtractEventKind::Finished
            ]
        );
        Ok(())
    }

    #[test]
    fn worker_reports_failure_for_a_missing_catalog() -> std::io::Result<()> {
        let (_root, dirs) = plugin(None)?;
        assert_eq!(dirs.readiness(), Readiness::Error);
        let events = worker_events(dirs);
        assert_eq!(events.len(), 1);
        assert!(matches!(events[0], ExtractEventKind::Failed(_)));
        Ok(())
    }

    #[test]
    fn quality_values_and_directories() {
        assert_eq!(Quality::parse("hq"), Quality::Hq);
        assert_eq!(Quality::parse("standard"), Quality::Standard);
        assert_eq!(Quality::parse("ultra"), Quality::Standard);
        assert_eq!(Quality::Standard.sprite_dir(), "overlay-sprites-v1");
        assert_eq!(Quality::Hq.sprite_dir(), "overlay-sprites-hq-v1");
        let dirs = QualityDirs::new(
            Path::new("/p"),
            Path::new("/s"),
            Path::new("/c/gemini-chan-tui/frames"),
        );
        assert_eq!(
            dirs.frame_cache_dir(Quality::Hq),
            Path::new("/c/gemini-chan-tui/frames-hq")
        );
        assert_eq!(
            dirs.frame_cache_dir(Quality::Standard),
            Path::new("/c/gemini-chan-tui/frames")
        );
        let options = dirs.hq_options();
        assert_eq!((options.width, options.height), (560, Some(360)));
    }
}

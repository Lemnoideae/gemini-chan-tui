//! Hook and telemetry ingestion, work arbitration, and fast-pose scheduling.
//!
//! This is only one part of a companion tick: callers must still implement the
//! other pose priorities, frame advancement, bubbles, and lifecycle.
use super::{
    fast_scheduler::{FastPoseScheduler, FastSchedulerConfig, ScheduleOptions, Work},
    files::{EngineFilePaths, EngineFiles},
    selection,
};
use crate::upstream::pose_scheduler::{WorkRotation, is_work_recovering, leased_work};
use serde_json::Value;
use std::borrow::Cow;

/// Work signals observed after refreshing runtime files.
#[derive(Debug, PartialEq)]
pub struct WorkObservation {
    /// Whether the background monitor reports active tasks.
    pub background_active: bool,
    /// Leased hook work, including background and hint arbitration.
    pub hook_work: Option<Value>,
    /// Current telemetry pose, including an error pose.
    pub telemetry_pose: Option<&'static str>,
    /// Whether hook work is recovering.
    pub recovering: bool,
    /// Whether hook or non-error telemetry work is active.
    pub working: bool,
    /// Active hint category, or the background-tasks category.
    pub category: Option<Value>,
    /// New stop events that request quota refreshes.
    pub quota_refreshes: usize,
}

/// Stateful work pipeline shared by successive companion ticks.
#[derive(Debug)]
pub struct WorkPipeline {
    files: EngineFiles,
    scheduler: FastPoseScheduler,
}
impl WorkPipeline {
    /// Initialize the file reader and scheduler with the engine's initial time.
    #[must_use]
    pub fn new(paths: EngineFilePaths, now: f64, config: FastSchedulerConfig) -> Self {
        Self {
            files: EngineFiles::new(paths, now),
            scheduler: FastPoseScheduler::new(config),
        }
    }

    /// Access the most recently ingested producer data for the rest of the tick.
    #[must_use]
    pub fn files(&self) -> &EngineFiles {
        &self.files
    }

    /// Supply the character's variation pools.
    pub fn set_rotation(&mut self, rotation: WorkRotation) {
        self.scheduler.set_rotation(rotation);
    }

    /// Restart the work cycle after a foreground clip covered the work pose.
    pub fn cover(&mut self) {
        self.scheduler.cover();
    }

    /// Refresh only runtime files, returning newly observed Stop requests.
    pub fn refresh_files(&mut self, now: f64) -> usize {
        self.files.refresh(now)
    }

    /// Record user interaction time for idle and greeting arbitration.
    pub fn touch(&mut self, now: f64) {
        self.files.last_activity = now;
    }

    /// Refresh producer files and resolve work signals without advancing the scheduler.
    ///
    /// The caller must apply higher-priority manual, error, one-shot and other
    /// companion behavior separately. Invalid producer values propagate errors.
    ///
    /// # Errors
    /// Returns a conversion error for malformed hook work or recovery fields.
    pub fn refresh(
        &mut self,
        now: f64,
        background: &mut impl FnMut(&EngineFiles, f64) -> bool,
    ) -> Result<WorkObservation, gc_core::js::TypeError> {
        let quota_refreshes = self.files.refresh(now);
        self.files.refresh_hint(now);
        let background_active = background(&self.files, now);
        let hook = self.files.hook.as_ref();
        let lease = match hook {
            Some(hook) => leased_work(hook, now)?,
            None => None,
        };
        let active = selection::active_hook_work(
            lease.as_ref(),
            hook,
            self.files.telemetry.as_ref(),
            self.files.active_hint.as_ref(),
            background_active,
        );
        let telemetry = selection::active_telemetry_state(self.files.telemetry.as_ref(), now);
        let working = active.is_some() || telemetry.is_some_and(|state| state != "error");
        let category = if background_active {
            Some(Value::String("background-tasks".into()))
        } else {
            self.files
                .active_hint
                .as_ref()
                .filter(|hint| {
                    hint.get("phase") == active.as_ref()
                        && active.is_some()
                        && hint
                            .get("updatedAt")
                            .and_then(Value::as_f64)
                            .unwrap_or(f64::NAN)
                            >= hook
                                .and_then(|h| h.get("updatedAt"))
                                .and_then(Value::as_f64)
                                .unwrap_or(0.0)
                                - 2000.0
                })
                .and_then(|hint| hint.get("category"))
                .cloned()
        };
        let recovering = match hook {
            Some(hook) => is_work_recovering(hook, now)?,
            None => false,
        };
        Ok(WorkObservation {
            background_active,
            hook_work: active,
            telemetry_pose: telemetry,
            recovering,
            working,
            category,
            quota_refreshes,
        })
    }

    /// Next work rotation deadline, when a work phase is active.
    #[must_use]
    pub fn next_rotation(&self) -> Option<f64> {
        self.scheduler.next_rotation()
    }

    /// Predict a pose without advancing the scheduler.
    #[must_use]
    pub fn peek<'a>(
        &'a self,
        next: &'a str,
        now: f64,
        work: Work<'a>,
        recovering: bool,
    ) -> Cow<'a, str> {
        self.scheduler.peek(
            next,
            now,
            ScheduleOptions {
                work,
                immediate: false,
                recovering,
            },
        )
    }

    /// Advance the scheduler only after the caller has selected this priority branch.
    /// A higher-priority manual or hook-error branch must not call this method.
    pub fn schedule<'a>(
        &'a mut self,
        next: &str,
        now: f64,
        work: Work<'_>,
        recovering: bool,
    ) -> &'a str {
        self.scheduler.advance(
            next,
            now,
            ScheduleOptions {
                work,
                immediate: false,
                recovering,
            },
        )
    }
}

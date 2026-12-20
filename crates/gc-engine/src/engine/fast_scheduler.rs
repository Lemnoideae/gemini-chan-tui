//! Low-latency companion pose scheduling.
use crate::upstream::pose_scheduler::{RotationCursor, WorkRotation};
use std::borrow::Cow;
// These are the local tool-classifier pools, which differ from the upstream plugin pools.
pub(crate) fn pool(id: &str) -> Option<&'static [&'static str]> {
    match id {
        "thinking" => Some(&["thinking", "brainstorm", "notes", "holo_panels"]),
        "coding" => Some(&["coding", "holo_desk", "holo_panels", "thinking"]),
        "notes" => Some(&["notes", "thinking", "holo_panels"]),
        "running" => Some(&["running", "holo_panels", "thinking"]),
        "wrench" => Some(&["wrench", "holo_panels", "thinking"]),
        "reading" => Some(&["reading", "holo_panels", "thinking"]),
        "searching" => Some(&["searching", "reading", "holo_panels"]),
        "holo_desk" => Some(&["holo_desk"]),
        "holo_panels" => Some(&["holo_panels"]),
        _ => None,
    }
}
/// Explicit work option, distinguishing an omitted value from `null`.
#[derive(Debug, Clone, Copy, Default)]
pub enum Work<'a> {
    /// Infer the work phase from the requested pose.
    #[default]
    Auto,
    /// Explicitly disable work scheduling.
    None,
    /// Use the given work phase.
    Phase(&'a str),
}
/// Per-call pose scheduling options.
#[derive(Debug, Clone, Copy, Default)]
pub struct ScheduleOptions<'a> {
    /// Work phase or default inference.
    pub work: Work<'a>,
    /// Skip normal scheduling and show the requested pose.
    pub immediate: bool,
    /// Display the recovery pose while working.
    pub recovering: bool,
}
/// Fast scheduler configuration, in milliseconds.
#[derive(Debug, Clone, Copy)]
pub struct FastSchedulerConfig {
    /// Minimum work-pose dwell time.
    pub min_pose_dwell_ms: f64,
    /// Optional grace period before leaving work.
    pub work_to_idle_hold_ms: f64,
    /// Period between work-pose rotations.
    pub work_pose_ms: f64,
}
impl Default for FastSchedulerConfig {
    fn default() -> Self {
        Self {
            min_pose_dwell_ms: 0.0,
            work_to_idle_hold_ms: 0.0,
            work_pose_ms: 5000.0,
        }
    }
}
/// Stateful scheduler. `peek` does not mutate state.
#[derive(Debug)]
pub struct FastPoseScheduler {
    config: FastSchedulerConfig,
    pose: String,
    phase: Option<String>,
    shown_at: f64,
    rotate_at: Option<f64>,
    idle_at: Option<f64>,
    /// Without a rotation the local tool-classifier pools are used.
    rotation: Option<WorkRotation>,
    cursor: RotationCursor,
}
fn resolved_work<'a>(next: &'a str, work: Work<'a>) -> Option<&'a str> {
    match work {
        Work::Auto => pool(next).map(|_| next),
        Work::None => None,
        Work::Phase(value) => Some(value).filter(|value| !value.is_empty()),
    }
}
impl FastPoseScheduler {
    /// Create a scheduler in its initial idle state.
    #[must_use]
    pub fn new(config: FastSchedulerConfig) -> Self {
        Self {
            config,
            pose: "idle".into(),
            phase: None,
            shown_at: f64::NEG_INFINITY,
            rotate_at: None,
            idle_at: None,
            rotation: None,
            cursor: RotationCursor::default(),
        }
    }
    /// Rotate through the character's variation pools instead of the local ones.
    pub fn set_rotation(&mut self, rotation: WorkRotation) {
        self.rotation = Some(rotation);
    }
    /// Restart the work cycle after a foreground clip covered the work pose.
    pub fn cover(&mut self) {
        self.phase = None;
        self.idle_at = None;
    }
    /// The variation pool applies only to phases the Gemini pools know.
    fn rotation_for(&self, phase: &str) -> Option<&WorkRotation> {
        self.rotation.as_ref().filter(|_| {
            matches!(
                phase,
                "thinking"
                    | "coding"
                    | "wrench"
                    | "reading"
                    | "searching"
                    | "holo_desk"
                    | "holo_panels"
            )
        })
    }
    fn show(&mut self, next: &str, now: f64) {
        if self.pose != next {
            self.shown_at = now;
        }
        self.pose = next.into();
    }
    /// Earliest pending work rotation, including the scheduler's 50ms lookahead.
    #[must_use]
    pub fn next_rotation(&self) -> Option<f64> {
        self.phase.as_ref()?;
        self.rotate_at
            .map(|at| (at - 50.0).max(self.shown_at + self.config.min_pose_dwell_ms))
    }
    /// Predict the next pose without changing timers or the current pose.
    #[must_use]
    pub fn peek<'a>(
        &'a self,
        next: &'a str,
        now: f64,
        options: ScheduleOptions<'a>,
    ) -> Cow<'a, str> {
        let work = resolved_work(next, options.work);
        if options.immediate {
            return next.into();
        }
        let Some(work) = work else {
            // Mirrors the dwell `advance` applies before leaving work.
            let immediate_pose = matches!(
                next,
                "error" | "done" | "proud" | "spin" | "wave" | "reset_hype"
            );
            return if !immediate_pose
                && self.phase.is_some()
                && self.rotation.is_some()
                && now - self.shown_at < self.config.min_pose_dwell_ms
            {
                self.pose.as_str().into()
            } else {
                next.into()
            };
        };
        if options.recovering {
            return "sweat".into();
        }
        if self.phase.as_deref() != Some(work) {
            return if self.phase.is_some()
                && self.config.min_pose_dwell_ms > 0.0
                && now - self.shown_at < self.config.min_pose_dwell_ms
            {
                self.pose.as_str().into()
            } else if let Some(rotation) = self.rotation_for(work) {
                self.cursor.peek(work, rotation, None).into()
            } else {
                work.into()
            };
        }
        if self.rotate_at.is_some_and(|at| now + 50.0 >= at)
            && now - self.shown_at >= self.config.min_pose_dwell_ms
        {
            return self.rotated(work).into();
        }
        self.pose.as_str().into()
    }
    /// The clip that follows the displayed one in the same work phase.
    fn rotated(&self, work: &str) -> String {
        if let Some(rotation) = self.rotation_for(work) {
            return self.cursor.peek(work, rotation, Some(&self.pose));
        }
        pool(work)
            .filter(|p| !p.is_empty())
            .map_or(work, |p| {
                let index = p
                    .iter()
                    .position(|id| *id == self.pose)
                    .map_or(0, |index| (index + 1) % p.len());
                p[index]
            })
            .to_owned()
    }
    /// Advance the scheduler and return its displayed pose.
    pub fn advance<'a>(
        &'a mut self,
        next: &str,
        now: f64,
        options: ScheduleOptions<'_>,
    ) -> &'a str {
        let work = resolved_work(next, options.work);
        if options.immediate
            || (work.is_none()
                && matches!(
                    next,
                    "error" | "done" | "proud" | "spin" | "wave" | "reset_hype"
                ))
        {
            self.phase = None;
            self.idle_at = None;
            self.show(next, now);
            return &self.pose;
        }
        let Some(work) = work else {
            if self.phase.is_some() {
                if self.config.work_to_idle_hold_ms > 0.0 {
                    let at = *self.idle_at.get_or_insert(now);
                    if now - at < self.config.work_to_idle_hold_ms {
                        return &self.pose;
                    }
                }
                // Upstream also dwells before going idle; the local pools never did.
                if self.rotation.is_some() && now - self.shown_at < self.config.min_pose_dwell_ms {
                    return &self.pose;
                }
                self.phase = None;
                self.idle_at = None;
            }
            self.show(next, now);
            return &self.pose;
        };
        self.idle_at = None;
        if options.recovering {
            self.phase = None;
            self.show("sweat", now);
            return &self.pose;
        }
        if self.phase.as_deref() != Some(work) {
            if self.phase.is_some()
                && self.config.min_pose_dwell_ms > 0.0
                && now - self.shown_at < self.config.min_pose_dwell_ms
            {
                return &self.pose;
            }
            self.phase = Some(work.into());
            self.rotate_at = Some(now + self.config.work_pose_ms);
            if let Some(rotation) = self
                .rotation
                .clone()
                .filter(|_| self.rotation_for(work).is_some())
            {
                self.shown_at = now;
                let pose = self.cursor.choose(work, &rotation, None);
                self.show(&pose, now);
            } else {
                self.show(work, now);
            }
            return &self.pose;
        }
        if self.rotate_at.is_some_and(|at| now + 50.0 >= at)
            && now - self.shown_at >= self.config.min_pose_dwell_ms
        {
            let next_pose = match self
                .rotation
                .clone()
                .filter(|_| self.rotation_for(work).is_some())
            {
                Some(rotation) => self.cursor.choose(work, &rotation, Some(&self.pose)),
                None => self.rotated(work),
            };
            self.rotate_at = Some(now + self.config.work_pose_ms);
            self.show(&next_pose, now);
        }
        &self.pose
    }
}

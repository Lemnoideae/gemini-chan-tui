//! Stateful idle-controller components from the pinned upstream plugin.
use super::routine::{self, Routine};

/// Maximum lifetime for a pending clip, in milliseconds.
pub const CLIP_TIMEOUT_MS: f64 = 12_000.0;

/// An animation candidate and its engine-defined completion payload.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipCandidate<T> {
    /// Stable identity used to suppress restarting the same clip.
    pub key: String,
    /// Data supplied to the caller when this clip finishes.
    pub payload: T,
}

/// Currently active clip, its receipt token, and expiration deadline.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveClip<T> {
    /// Original clip candidate.
    pub candidate: ClipCandidate<T>,
    /// Monotonic receipt token; stale receipts are ignored.
    pub token: u64,
    /// Time when the clip expires.
    pub deadline: f64,
}

/// Tracks clip lifetime and ignores completion receipts for superseded clips.
#[derive(Clone, Debug)]
pub struct ClipPlayback<T> {
    active: Option<ActiveClip<T>>,
    sequence: u64,
}
impl<T> Default for ClipPlayback<T> {
    fn default() -> Self {
        Self {
            active: None,
            sequence: 0,
        }
    }
}
impl<T> ClipPlayback<T> {
    /// Current clip, if any.
    #[must_use]
    pub const fn active(&self) -> Option<&ActiveClip<T>> {
        self.active.as_ref()
    }

    /// Complete the matching receipt and invoke the supplied completion callback.
    pub fn finish(
        &mut self,
        token: u64,
        now: f64,
        complete: &mut impl FnMut(ClipCandidate<T>, f64),
    ) -> bool {
        if self.active.as_ref().is_none_or(|clip| clip.token != token) {
            return false;
        }
        if let Some(clip) = self.active.take() {
            complete(clip.candidate, now);
        }
        true
    }

    /// Cancel the active clip, if one exists.
    pub fn cancel(&mut self, now: f64, complete: &mut impl FnMut(ClipCandidate<T>, f64)) -> bool {
        self.active
            .as_ref()
            .map(|clip| clip.token)
            .is_some_and(|token| self.finish(token, now, complete))
    }

    /// Complete an active clip if its deadline has elapsed.
    pub fn expire(&mut self, now: f64, complete: &mut impl FnMut(ClipCandidate<T>, f64)) {
        if let Some(token) = self
            .active
            .as_ref()
            .filter(|clip| now >= clip.deadline)
            .map(|clip| clip.token)
        {
            self.finish(token, now, complete);
        }
    }

    /// Interrupt or expire a clip before starting an eligible candidate.
    pub fn resolve(
        &mut self,
        candidate: Option<ClipCandidate<T>>,
        now: f64,
        interrupt: bool,
        ready: bool,
        complete: &mut impl FnMut(ClipCandidate<T>, f64),
    ) -> Option<&ActiveClip<T>> {
        if let Some(active) = self
            .active
            .as_ref()
            .filter(|clip| interrupt || now >= clip.deadline)
        {
            let same = candidate
                .as_ref()
                .is_some_and(|next| next.key == active.candidate.key);
            let token = active.token;
            self.finish(token, now, complete);
            if same {
                return None;
            }
        }
        if self.active.is_none()
            && ready
            && let Some(candidate) = candidate
        {
            self.sequence += 1;
            self.active = Some(ActiveClip {
                candidate,
                token: self.sequence,
                deadline: now + CLIP_TIMEOUT_MS,
            });
        }
        self.active.as_ref()
    }
}

/// Tracks base poses to offer a sleep transition only once per edge.
#[derive(Debug, Default)]
pub struct SleepEdges {
    previous: Option<String>,
}
impl SleepEdges {
    /// Advance the base state and return an eligible transition action ID.
    #[must_use]
    pub fn resolve<'a>(
        &mut self,
        state: &str,
        eligible: bool,
        routine: &Routine,
        has_active_work: bool,
        available_action_ids: &'a [String],
    ) -> Option<&'a str> {
        let result = if eligible {
            self.previous.as_deref().and_then(|previous| {
                routine::sleep_edge(
                    previous,
                    state,
                    routine,
                    has_active_work,
                    available_action_ids,
                )
            })
        } else {
            None
        };
        self.previous = eligible.then(|| state.to_owned());
        result
    }
}

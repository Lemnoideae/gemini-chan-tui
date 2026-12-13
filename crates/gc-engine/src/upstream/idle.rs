//! Stateful idle-controller components from the pinned upstream plugin.
use super::routine::{self, Routine};
use std::collections::HashMap;

/// An upstream hook event eligible for a one-shot animation.
#[derive(Clone, Debug)]
pub struct HookClip<'a> {
    /// Hook animation state.
    pub state: &'a str,
    /// End of the event's validity in epoch milliseconds.
    pub until: f64,
    /// Producer event ID, if present.
    pub event_id: Option<&'a str>,
    /// Producer update time, used when the event ID is absent.
    pub updated_at: Option<f64>,
}

/// One-shot decision. A finished event returns `idle` and no token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookDecision {
    /// Animation state to show.
    pub state: String,
    /// Receipt token, absent for an already-finished event.
    pub token: Option<String>,
}

/// Tracks offered and finished hook event receipts until they expire.
#[derive(Debug, Default)]
pub struct HookOneShots {
    finished: HashMap<String, f64>,
    offered: HashMap<String, f64>,
}
impl HookOneShots {
    /// Resolve a producer hook, expiring old receipts first.
    pub fn resolve(&mut self, hook: Option<&HookClip<'_>>, now: f64) -> Option<HookDecision> {
        self.finished.retain(|_, until| *until > now);
        self.offered.retain(|_, until| *until > now);
        let hook = hook?;
        if !matches!(hook.state, "wave" | "spin" | "done" | "proud")
            || hook.until <= now
            || !hook.until.is_finite()
        {
            return None;
        }
        let token = hook.event_id.map_or_else(
            || {
                let stamp = hook
                    .updated_at
                    .map_or_else(|| "undefined".to_owned(), gc_core::js::number_to_string);
                format!("{}:{stamp}", hook.state)
            },
            str::to_owned,
        );
        if self.finished.contains_key(&token) {
            return Some(HookDecision {
                state: "idle".to_owned(),
                token: None,
            });
        }
        self.offered.insert(token.clone(), hook.until);
        Some(HookDecision {
            state: hook.state.to_owned(),
            token: Some(token),
        })
    }
    /// Mark an offered event finished. Unknown or stale tokens have no effect.
    pub fn finish(&mut self, token: &str) {
        if let Some(until) = self.offered.remove(token) {
            self.finished.insert(token.to_owned(), until);
        }
    }
}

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

//! Ambient idle-cycle controller from the pinned plugin.
use crate::{
    Rng,
    upstream::routine::{self, Routine},
};

/// The producer action fields consumed by the idle cycle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdleAction {
    /// String action ID.
    pub id: String,
    /// Whether the action is eligible for the ambient pool.
    pub idle_ambient: bool,
    /// Whether the action has a video.
    pub video: bool,
    /// Whether the action runs once.
    pub one_shot: bool,
}

/// Inputs for an idle-cycle evaluation.
#[derive(Clone, Copy, Debug)]
pub struct IdleContext<'a> {
    /// Current time in milliseconds.
    pub now: f64,
    /// Last activity time in milliseconds.
    pub activity_at: f64,
    /// Whether ambient behavior is enabled.
    pub ambient_chatter: bool,
    /// Whether low-quota behavior is active.
    pub low_quota: bool,
    /// Current time-of-day routine.
    pub routine: &'a Routine,
    /// Current quota tier.
    pub quota_tier: &'a str,
}

/// Idle-cycle state. Supply the same RNG stream used by the rest of the engine.
#[derive(Debug, Default)]
pub struct IdleCycle {
    vibes: Vec<IdleAction>,
    last_activity: Option<f64>,
    next_vibe: f64,
    vibe_until: f64,
    vibe: Option<IdleAction>,
    sequence: u64,
    previous_vibe: Option<String>,
    was_low: Option<bool>,
    warning_cycles: u8,
}

fn quiet_period(rng: &mut impl Rng) -> f64 {
    6_000.0 + rng.next_f64() * 5_000.0
}

impl IdleCycle {
    /// Create an idle cycle from producer actions.
    #[must_use]
    pub fn new(actions: &[IdleAction]) -> Self {
        let mut result = Self::default();
        result.set_actions(actions);
        result
    }

    /// Replace the action pool, retaining the selected action if it still exists.
    pub fn set_actions(&mut self, actions: &[IdleAction]) {
        self.vibes = actions
            .iter()
            .filter(|action| action.idle_ambient)
            .cloned()
            .collect();
        if let Some(vibe) = &self.vibe {
            self.vibe = self
                .vibes
                .iter()
                .find(|action| action.id == vibe.id)
                .cloned();
            if self.vibe.is_none() {
                self.vibe_until = 0.0;
            }
        }
    }

    /// Resolve the current base or ambient pose.
    pub fn resolve<'a>(&'a mut self, context: IdleContext<'_>, rng: &mut impl Rng) -> &'a str {
        let IdleContext {
            now,
            activity_at,
            ambient_chatter,
            low_quota,
            routine,
            quota_tier,
        } = context;
        if now - activity_at >= 300_000.0 {
            return "sleeping";
        }
        let base = if low_quota { "low_quota" } else { "idle" };
        if !ambient_chatter || self.vibes.is_empty() {
            return base;
        }
        if self.last_activity != Some(activity_at) || self.was_low != Some(low_quota) {
            self.last_activity = Some(activity_at);
            self.next_vibe = if low_quota { now } else { activity_at } + quiet_period(rng);
            self.vibe_until = 0.0;
            self.warning_cycles = 0;
            self.was_low = Some(low_quota);
        }
        if now >= self.next_vibe {
            if low_quota && self.warning_cycles < 2 {
                self.warning_cycles += 1;
                self.next_vibe = now + quiet_period(rng);
                return base;
            }
            self.warning_cycles = 0;
            let ids: Vec<String> = self.vibes.iter().map(|v| v.id.clone()).collect();
            let selected = routine::pick_ambient(
                &ids,
                routine,
                false,
                quota_tier,
                self.previous_vibe.as_deref(),
                rng,
            );
            let Some(id) = selected else {
                self.next_vibe = now + quiet_period(rng);
                return base;
            };
            self.vibe = self.vibes.iter().find(|action| action.id == id).cloned();
            let Some(vibe) = &self.vibe else {
                return base;
            };
            self.previous_vibe = Some(vibe.id.clone());
            self.sequence += 1;
            self.vibe_until = now
                + if vibe.video {
                    12_000.0
                } else if vibe.one_shot {
                    5_500.0
                } else {
                    8_000.0 + rng.next_f64() * 4_000.0
                };
            self.next_vibe = self.vibe_until + quiet_period(rng);
        }
        if now < self.vibe_until {
            self.vibe.as_ref().map_or(base, |v| v.id.as_str())
        } else {
            base
        }
    }

    /// Next ambient selection or active ambient expiration, if initialized.
    #[must_use]
    pub fn next_deadline(&self, now: f64) -> Option<f64> {
        [self.next_vibe, self.vibe_until]
            .into_iter()
            .filter(|time| *time > now)
            .min_by(f64::total_cmp)
    }

    /// Receipt key for the current matching one-shot or video action.
    #[must_use]
    pub fn clip_key(&self, id: &str) -> Option<u64> {
        self.vibe
            .as_ref()
            .filter(|v| v.id == id && (v.video || v.one_shot))
            .map(|_| self.sequence)
    }
    /// Whether the matching current action has a video.
    #[must_use]
    pub fn is_video(&self, id: &str) -> bool {
        self.vibe.as_ref().is_some_and(|v| v.id == id && v.video)
    }
    /// Finish the matching current clip; unknown and stale receipts have no effect.
    pub fn finish(&mut self, id: &str, now: f64, key: Option<u64>, rng: &mut impl Rng) {
        if key.is_some() && key == self.clip_key(id) {
            self.vibe_until = now;
            self.next_vibe = now + quiet_period(rng);
        }
    }
}

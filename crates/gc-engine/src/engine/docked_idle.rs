//! Ambient controller for a surface that can dock at the desktop edge.
use crate::{
    Rng,
    upstream::{
        idle_cycle::{IdleAction, IdleContext},
        routine,
    },
};
/// Timing and edge-selection settings for a docked idle cycle.
#[derive(Clone, Copy, Debug)]
pub struct DockedIdleConfig {
    /// Probability of choosing edge peek when eligible.
    pub edge_peek_weight: f64,
    /// Duration of a one-shot action, in milliseconds.
    pub one_shot_ms: f64,
    /// Maximum video duration, in milliseconds.
    pub clip_timeout_ms: f64,
}
impl Default for DockedIdleConfig {
    fn default() -> Self {
        Self {
            edge_peek_weight: 0.55,
            one_shot_ms: 5500.0,
            clip_timeout_ms: 12000.0,
        }
    }
}
/// Which clip receipt to finish.
#[derive(Clone, Copy, Debug)]
pub enum FinishKey {
    /// Use the current sequence number, as with an omitted JS key.
    Current,
    /// Use an explicit receipt number.
    Receipt(u64),
    /// Explicit null or otherwise invalid receipt; it cannot finish a clip.
    None,
}
/// Default upstream random quiet period, consuming one shared RNG draw.
#[must_use]
pub fn quiet_period<R: Rng>(rng: &mut R) -> f64 {
    6000.0 + rng.next_f64() * 5000.0
}
/// Stateful idle cycle. Methods borrow the engine's single shared RNG.
#[derive(Debug)]
pub struct DockedIdleCycle {
    config: DockedIdleConfig,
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
impl DockedIdleCycle {
    /// Build a controller from the current producer action list.
    #[must_use]
    pub fn new(actions: &[IdleAction], config: DockedIdleConfig) -> Self {
        Self {
            config,
            vibes: actions
                .iter()
                .filter(|action| action.idle_ambient)
                .cloned()
                .collect(),
            last_activity: None,
            next_vibe: 0.0,
            vibe_until: 0.0,
            vibe: None,
            sequence: 0,
            previous_vibe: None,
            was_low: None,
            warning_cycles: 0,
        }
    }
    /// Resolve the base or ambient pose, including edge docking and quota changes.
    ///
    /// `quiet` receives the same RNG as selection and can implement the injected JS quiet period.
    pub fn resolve<'a, R: Rng, F: FnMut(&mut R) -> f64>(
        &'a mut self,
        context: IdleContext<'_>,
        docked: bool,
        rng: &mut R,
        quiet: &mut F,
    ) -> &'a str {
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
        if self.vibe.as_ref().is_some_and(|v| v.id == "quota_half") && quota_tier != "half" {
            self.vibe_until = now;
        }
        let vibes: Vec<&IdleAction> = self
            .vibes
            .iter()
            .filter(|v| docked || v.id != "edge_peek")
            .collect();
        if !ambient_chatter || vibes.is_empty() {
            return base;
        }
        if self.last_activity != Some(activity_at) || self.was_low != Some(low_quota) {
            self.last_activity = Some(activity_at);
            self.next_vibe = if low_quota { now } else { activity_at } + quiet(rng);
            self.vibe_until = 0.0;
            self.warning_cycles = 0;
            self.was_low = Some(low_quota);
        }
        if now >= self.next_vibe {
            if low_quota && self.warning_cycles < 2 {
                self.warning_cycles += 1;
                self.next_vibe = now + quiet(rng);
                return base;
            }
            self.warning_cycles = 0;
            let edge = vibes.iter().copied().find(|v| v.id == "edge_peek");
            self.vibe = if docked
                && edge.is_some()
                && self.previous_vibe.as_deref() != Some("edge_peek")
                && rng.next_f64() < self.config.edge_peek_weight
            {
                edge.cloned()
            } else {
                let ids: Vec<String> = vibes
                    .iter()
                    .filter(|v| v.id != "edge_peek")
                    .map(|v| v.id.clone())
                    .collect();
                routine::pick_ambient(
                    &ids,
                    routine,
                    false,
                    quota_tier,
                    self.previous_vibe.as_deref(),
                    rng,
                )
                .and_then(|id| vibes.iter().find(|v| v.id == id).map(|v| (*v).clone()))
            };
            let Some(vibe) = self.vibe.as_ref() else {
                self.next_vibe = now + quiet(rng);
                return base;
            };
            self.previous_vibe = Some(vibe.id.clone());
            self.sequence += 1;
            self.vibe_until = now
                + if vibe.video {
                    self.config.clip_timeout_ms
                } else if vibe.one_shot {
                    self.config.one_shot_ms
                } else {
                    8000.0 + rng.next_f64() * 4000.0
                };
            self.next_vibe = self.vibe_until + quiet(rng);
        }
        if now < self.vibe_until
            && self.vibe.as_ref().is_some_and(|v| v.id == "edge_peek")
            && !docked
        {
            self.vibe_until = now;
            return base;
        }
        if now < self.vibe_until {
            self.vibe.as_ref().map_or(base, |v| v.id.as_str())
        } else {
            base
        }
    }
    /// Current matching one-shot/video receipt.
    #[must_use]
    pub fn clip_key(&self, id: &str) -> Option<u64> {
        self.vibe
            .as_ref()
            .filter(|v| v.id == id && (v.video || v.one_shot))
            .map(|_| self.sequence)
    }
    /// Next ambient selection or active ambient expiration, if initialized.
    #[must_use]
    pub fn next_deadline(&self, now: f64) -> Option<f64> {
        [self.next_vibe, self.vibe_until]
            .into_iter()
            .filter(|time| *time > now)
            .min_by(f64::total_cmp)
    }
    /// Whether the current matching action is video-backed.
    #[must_use]
    pub fn is_video(&self, id: &str) -> bool {
        self.vibe.as_ref().is_some_and(|v| v.video && v.id == id)
    }
    /// Finish a current clip when its receipt matches.
    pub fn finish<R: Rng, F: FnMut(&mut R) -> f64>(
        &mut self,
        id: &str,
        now: f64,
        key: FinishKey,
        rng: &mut R,
        quiet: &mut F,
    ) {
        let key = match key {
            FinishKey::Current => Some(self.sequence),
            FinishKey::Receipt(n) => Some(n),
            FinishKey::None => None,
        };
        if key.is_some() && key == self.clip_key(id) {
            self.vibe_until = now;
            self.next_vibe = now + quiet(rng);
        }
    }
    /// Cancel a currently playing edge peek and start another quiet period.
    pub fn cancel_edge_peek<R: Rng, F: FnMut(&mut R) -> f64>(
        &mut self,
        now: f64,
        rng: &mut R,
        quiet: &mut F,
    ) -> bool {
        if self.vibe.as_ref().is_none_or(|v| v.id != "edge_peek") || now >= self.vibe_until {
            return false;
        }
        self.vibe_until = now;
        self.next_vibe = now + quiet(rng);
        true
    }
}

//! Stateful interaction controllers from the pinned plugin.
use crate::Rng;

/// Window for a second sleep tap, in milliseconds.
pub const WAKE_TAP_MS: f64 = 400.0;
/// Minimum delay after a toy playback ends, in milliseconds.
pub const TOY_COOLDOWN_MS: f64 = 3_200.0;

/// Double-tap detector used while sleeping.
#[derive(Debug, Default)]
pub struct SleepTaps {
    first: Option<f64>,
}
impl SleepTaps {
    /// Clear any pending tap.
    pub const fn reset(&mut self) {
        self.first = None;
    }
    /// Return whether this tap completes a wake gesture.
    pub fn tap(&mut self, now: f64) -> bool {
        if self
            .first
            .is_some_and(|first| now >= first && now - first <= WAKE_TAP_MS)
        {
            self.reset();
            true
        } else {
            self.first = Some(now);
            false
        }
    }
}

/// A toy approach action and any dialogue attached to it.
#[derive(Debug, PartialEq, Eq)]
pub struct ToyReply {
    /// Selected animation action.
    pub action: &'static str,
    /// Dialogue, empty when throttled.
    pub text: &'static str,
}

/// Toy playback and dialogue throttling state.
#[derive(Debug, Default)]
pub struct ToyPlay {
    kind: Option<&'static str>,
    action: Option<&'static str>,
    until: f64,
    next_play: f64,
    next_quote: f64,
    burst: u64,
    last_action: Option<&'static str>,
}
impl ToyPlay {
    /// Selected toy kind, if enabled.
    #[must_use]
    pub const fn kind(&self) -> Option<&'static str> {
        self.kind
    }
    /// Number of toy actions started since creation.
    #[must_use]
    pub const fn burst(&self) -> u64 {
        self.burst
    }
    /// Current playback receipt, if a toy action is active.
    #[must_use]
    pub fn playback_token(&self) -> Option<String> {
        self.action.map(|_| format!("toy:{}", self.burst))
    }
    /// Change the selected toy; unknown non-null selections are ignored.
    pub fn select(&mut self, kind: Option<&str>) {
        let kind = match kind {
            None => None,
            Some("feather") => Some("feather"),
            Some("yarn") => Some("yarn"),
            Some(_) => return,
        };
        if self.kind == kind {
            return;
        }
        self.kind = kind;
        self.action = None;
        self.until = 0.0;
        self.next_play = 0.0;
    }
    /// Approach the toy, consuming a shared RNG draw only when an action starts.
    pub fn approach(
        &mut self,
        state: &str,
        now: f64,
        manual: bool,
        language: &str,
        rng: &mut impl Rng,
    ) -> Option<ToyReply> {
        let kind = self.kind?;
        if state != "idle" || now < self.next_play || (self.action.is_some() && now < self.until) {
            return None;
        }
        let pool: &[&str] = if kind == "feather" {
            &["spin", "magic", "running", "proud"]
        } else {
            &["running", "spin"]
        };
        let choices: Vec<&'static str> = pool
            .iter()
            .copied()
            .filter(|id| Some(*id) != self.last_action)
            .collect();
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "RNG is in [0, 1), and the toy pool has at most four entries"
        )]
        let index = (rng.next_f64() * choices.len() as f64).floor() as usize;
        let action = *choices.get(index)?;
        self.action = Some(action);
        self.last_action = Some(action);
        self.until = now + 5_500.0;
        self.next_play = now
            + if kind == "feather" {
                TOY_COOLDOWN_MS
            } else {
                6_800.0
            };
        self.burst += 1;
        let text = if manual || now >= self.next_quote {
            toy_reply(language, kind)
        } else {
            ""
        };
        if !text.is_empty() {
            self.next_quote = now + 24_000.0;
        }
        Some(ToyReply { action, text })
    }
    /// Finish the currently playing toy clip, ignoring stale receipts.
    pub fn finish(&mut self, token: Option<&str>, now: f64) -> bool {
        if token.is_none() || self.playback_token().as_deref() != token {
            return false;
        }
        self.next_play = self.next_play.max(now + TOY_COOLDOWN_MS);
        self.action = None;
        true
    }
    /// Resolve or expire the current toy action.
    pub fn resolve(&mut self, state: &str, now: f64) -> Option<&'static str> {
        if state != "idle" || now >= self.until {
            self.action = None;
        }
        self.action
    }
}
fn toy_reply(language: &str, kind: &str) -> &'static str {
    match (language, kind) {
        ("zh" | "zh-TW", "feather") => "哇，抓到了！",
        ("zh", "yarn") => "喵！毛线球别跑～",
        ("zh-TW", "yarn") => "喵！毛線球別跑～",
        ("ja", "feather") => "やった、キャッチ！",
        ("ja", "yarn") => "にゃっ、毛糸玉まて〜！",
        (_, "feather") => "Ooh! Catch it!",
        (_, _) => "Nya~!",
    }
}

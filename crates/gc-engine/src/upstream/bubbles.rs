//! Daily greetings and event bubble selection from the pinned plugin.
use crate::{
    Rng,
    upstream::{pet_pokes::is_working, routine::Routine},
};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};

/// Inputs shared by daily-greeting and event-bubble eligibility.
#[derive(Clone, Copy, Debug)]
pub struct GreetingContext<'a> {
    /// Current local routine, if available.
    pub routine: Option<&'a Routine>,
    /// Current displayed pose.
    pub state: &'a str,
    /// Whether idle behavior is eligible.
    pub idle_eligible: bool,
    /// Whether automatic mode is enabled.
    pub auto_mode: bool,
    /// Whether work or recovery is active.
    pub busy_or_recovering: bool,
}

/// Keeps up to two insertion-ordered dates of already greeted scenes.
#[derive(Debug, Default)]
pub struct DailyGreeting {
    dates: VecDeque<(String, HashSet<String>)>,
}
impl DailyGreeting {
    /// Offer a greeting after checking eligibility and an external shared claim.
    pub fn resolve(
        &mut self,
        context: GreetingContext<'_>,
        claim: &mut impl FnMut(&str, &str) -> bool,
    ) -> Option<Value> {
        let routine = context.routine?;
        let scene = routine.greeting_scene.filter(|s| !s.is_empty())?;
        let key = routine
            .greeting_date_key
            .as_deref()
            .filter(|s| !s.is_empty())?;
        if !context.idle_eligible
            || !context.auto_mode
            || context.busy_or_recovering
            || !matches!(context.state, "idle" | "low_quota")
        {
            return None;
        }
        let index = self.dates.iter().position(|(date, _)| date == key);
        if index.is_some_and(|i| self.dates[i].1.contains(scene)) || !claim(key, scene) {
            return None;
        }
        if let Some(i) = index {
            self.dates[i].1.insert(scene.to_owned());
        } else {
            self.dates
                .push_back((key.to_owned(), HashSet::from([scene.to_owned()])));
        }
        if self.dates.len() > 2 {
            self.dates.pop_front();
        }
        Some(json!({"id":format!("greeting_{scene}")}))
    }
}

/// A producer-supplied bubble event.
#[derive(Clone, Copy, Debug)]
pub struct BubbleEvent<'a> {
    /// Quote ID.
    pub id: &'a str,
    /// Stable event identifier.
    pub event_id: &'a str,
    /// Optional turn identifier.
    pub turn_id: Option<&'a str>,
    /// Event expiration time.
    pub until: f64,
}
/// Producer fields used to select an event bubble.
#[derive(Clone, Copy, Debug)]
pub struct BubbleContext<'a> {
    /// Shared greeting eligibility fields.
    pub greeting: GreetingContext<'a>,
    /// Current hook event ID.
    pub event_id: Option<&'a str>,
    /// Current turn ID.
    pub turn_id: Option<&'a str>,
    /// Explicit bubble events.
    pub events: &'a [BubbleEvent<'a>],
    /// Quota alert text, if any.
    pub quota_alert: Option<&'a str>,
    /// Low quota flag; `None` means absent.
    pub quota_low: Option<bool>,
    /// Optional quota label prefix.
    pub quota_label: Option<&'a str>,
    /// Current quota tier.
    pub quota_tier: Option<&'a str>,
    /// Whether quota-half action exists.
    pub has_quota_half: bool,
    /// Last activity time.
    pub activity_at: Option<f64>,
}
/// Runtime switches for an event-bubble evaluation.
#[derive(Clone, Copy, Debug)]
pub struct BubbleOptions {
    /// Current timestamp.
    pub now: f64,
    /// Use the longer quiet idle interval.
    pub quiet: bool,
    /// Whether bubbles are enabled.
    pub enabled: bool,
    /// Whether a bubble can be displayed now.
    pub ready: bool,
}
/// Bubble state and display throttle for one conversation.
#[derive(Debug)]
pub struct ConversationBubble {
    /// Per-conversation event selection history.
    pub events: EventBubbles,
    /// Earliest display time managed by the engine.
    pub ready_at: f64,
}
impl Default for ConversationBubble {
    fn default() -> Self {
        Self {
            events: EventBubbles::default(),
            ready_at: f64::NEG_INFINITY,
        }
    }
}
/// Insertion-ordered, 16-entry conversation cache with one shared greeting history.
#[derive(Debug, Default)]
pub struct ConversationBubbles {
    /// Daily greeting state shared by every conversation.
    pub greeting: DailyGreeting,
    recent: VecDeque<(String, ConversationBubble)>,
}
impl ConversationBubbles {
    /// Access a conversation, moving it to the most recently used position.
    pub fn get(&mut self, id: &str) -> (&mut ConversationBubble, &mut DailyGreeting) {
        let entry = self
            .recent
            .iter()
            .position(|(key, _)| key == id)
            .and_then(|index| self.recent.remove(index))
            .unwrap_or_else(|| (id.to_owned(), ConversationBubble::default()));
        self.recent.push_back(entry);
        if self.recent.len() > 16 {
            self.recent.pop_front();
        }
        let Some((_, entry)) = self.recent.back_mut() else {
            unreachable!("entry was just inserted")
        };
        (entry, &mut self.greeting)
    }
}

/// Per-conversation event history and pending quotes.
#[derive(Debug, Default)]
pub struct EventBubbles {
    prior: Option<String>,
    prior_turn: Option<String>,
    last_outcome: Option<String>,
    seen: HashMap<String, f64>,
    low: bool,
    last_alert: Option<String>,
    previous_tier: Option<String>,
    last_quota_at: Option<f64>,
    idle_at: Option<f64>,
    next_idle: Option<f64>,
    pending: VecDeque<(Value, f64)>,
}
impl EventBubbles {
    /// Evaluate events and return at most one quote. `greet` may be shared across conversations.
    pub fn resolve(
        &mut self,
        c: BubbleContext<'_>,
        o: BubbleOptions,
        rng: &mut impl Rng,
        greet: &mut DailyGreeting,
        claim: &mut impl FnMut(&str, &str) -> bool,
    ) -> Option<Value> {
        let now = o.now;
        let state = c.greeting.state;
        self.seen.retain(|_, until| *until > now);
        for event in c.events {
            if event.until <= now || self.seen.contains_key(event.event_id) {
                continue;
            }
            let turn = event.turn_id.filter(|s| !s.is_empty());
            if turn.is_none() || turn != self.prior_turn.as_deref() {
                self.enqueue(json!({"id":event.id}), now, o.enabled);
            }
            if let Some(turn) = turn {
                self.prior_turn = Some(turn.to_owned());
            }
            self.seen.insert(event.event_id.to_owned(), event.until);
        }
        if matches!(state, "done" | "proud" | "spin" | "error" | "reset_hype")
            && !c.events.iter().any(|e| e.id == state && e.until > now)
        {
            let key = if state == "reset_hype" {
                None
            } else {
                c.event_id.filter(|s| !s.is_empty())
            };
            if key.map_or_else(
                || self.prior.as_deref() != Some(state),
                |id| self.last_outcome.as_deref() != Some(id),
            ) {
                self.enqueue(json!({"id":state}), now, o.enabled);
                if let Some(key) = key {
                    self.last_outcome = Some(key.to_owned());
                }
            }
        }
        let turn = c.turn_id.filter(|s| !s.is_empty());
        if is_working(state)
            && turn.map_or_else(
                || !self.prior.as_deref().is_some_and(is_working),
                |id| self.prior_turn.as_deref() != Some(id),
            )
        {
            self.enqueue(json!({"id":state}), now, o.enabled);
            if let Some(turn) = turn {
                self.prior_turn = Some(turn.to_owned());
            }
        }
        self.prior = Some(state.to_owned());
        let low_warning = c.quota_low == Some(true) && !self.low;
        self.low = c.quota_low == Some(true);
        let alert = c.quota_alert.filter(|s| !s.is_empty());
        if let Some(alert) = alert.filter(|alert| {
            self.last_alert.as_deref() != Some(*alert)
                || self.last_quota_at.is_none_or(|at| now - at >= 30_000.0)
        }) {
            self.enqueue(json!({"text":alert,"id":"low_quota"}), now, o.enabled);
            self.last_alert = Some(alert.to_owned());
            self.last_quota_at = Some(now);
        } else if low_warning {
            self.enqueue(
                quote_with_prefix("low_quota", c.quota_label),
                now,
                o.enabled,
            );
        }
        if self.previous_tier.as_deref() == Some("normal")
            && c.quota_tier == Some("half")
            && c.has_quota_half
        {
            self.enqueue(
                quote_with_prefix("quota_half", c.quota_label),
                now,
                o.enabled,
            );
        }
        self.previous_tier = c.quota_tier.map(str::to_owned);
        if c.quota_low == Some(false) {
            self.last_alert = None;
        }
        self.schedule_idle(c, o, rng);
        if o.enabled {
            self.pending.retain(|(_, at)| now - *at < 12_000.0);
        } else {
            self.pending.clear();
        }
        if o.ready && o.enabled {
            if self.pending.is_empty()
                && let Some(greeting) = greet.resolve(c.greeting, claim)
            {
                return Some(greeting);
            }
            return self.pending.pop_front().map(|(quote, _)| quote);
        }
        None
    }
    fn schedule_idle(&mut self, c: BubbleContext<'_>, o: BubbleOptions, rng: &mut impl Rng) {
        if !o.enabled
            || !c.greeting.idle_eligible
            || !matches!(c.greeting.state, "idle" | "low_quota")
        {
            self.next_idle = None;
        } else if self.next_idle.is_none() || self.idle_at != c.activity_at {
            self.idle_at = c.activity_at;
            let interval = if o.quiet { 90_000.0 } else { 45_000.0 };
            self.next_idle = Some(o.now + interval * (1.0 + rng.next_f64() * 2.0 / 3.0));
        } else if self.next_idle.is_some_and(|next| o.now >= next) && self.pending.is_empty() {
            self.enqueue(json!({"id":"idle","ambient":true}), o.now, o.enabled);
            self.next_idle = None;
        }
    }
    fn enqueue(&mut self, quote: Value, now: f64, enabled: bool) {
        if enabled {
            self.pending.push_back((quote, now));
        }
    }
}
fn quote_with_prefix(id: &str, label: Option<&str>) -> Value {
    let mut value = json!({"id":id});
    if let Some(label) = label.filter(|s| !s.is_empty()) {
        value["prefix"] = Value::String(label.to_owned());
    }
    value
}

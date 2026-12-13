//! Pet and poke reaction state from the pinned plugin.
use crate::{Rng, upstream::pose_scheduler::is_work_phase};
use serde_json::{Value, json};

/// Active pet/poke reaction and its completion receipt.
#[derive(Clone, Debug, PartialEq)]
pub struct PokeReaction {
    /// Animation action ID.
    pub id: &'static str,
    /// Completion receipt.
    pub token: String,
    /// Deadline in milliseconds.
    pub until: f64,
}

/// Tracks taps and active pet/poke reactions.
#[derive(Debug, Default)]
pub struct PetPokes {
    taps: Vec<f64>,
    working: Option<bool>,
    reaction: Option<PokeReaction>,
    sequence: u64,
}
impl PetPokes {
    /// Resolve the reaction, resetting tap history across work/idle transitions.
    pub fn resolve(&mut self, state: &str, now: f64) -> Option<&PokeReaction> {
        let busy = is_working(state);
        if self.working != Some(busy) {
            self.taps.clear();
            self.working = Some(busy);
        }
        if self.reaction.as_ref().is_some_and(|r| r.until <= now) {
            self.reaction = None;
        }
        self.reaction.as_ref()
    }
    /// Extend the current reaction deadline for a captured loop-end clip.
    pub fn extend_until(&mut self, until: f64) {
        if let Some(reaction) = self.reaction.as_mut() {
            reaction.until = reaction.until.max(until);
        }
    }
    /// Clear tap history and the current reaction, retaining work mode.
    pub fn reset(&mut self) {
        self.taps.clear();
        self.reaction = None;
    }
    /// React to a tap, sharing the engine RNG stream.
    pub fn react(
        &mut self,
        state: &str,
        now: f64,
        language: &str,
        has_pet_nuzzle: bool,
        rng: &mut impl Rng,
    ) -> Option<Value> {
        self.resolve(state, now);
        if self.reaction.as_ref().is_some_and(|r| r.id == "pout_turn") {
            return None;
        }
        let busy = self.working.unwrap_or(false);
        let window = if busy { 2_400.0 } else { 6_000.0 };
        self.taps.retain(|at| now - *at <= window);
        self.taps.push(now);
        if self.taps.len() >= if busy { 3 } else { 5 } {
            self.taps.clear();
            self.new_reaction("pout_turn", now);
            return Some(json!({"id":"pout_turn","reason":if busy {"work"} else {"idle"}}));
        }
        let id = if busy {
            "sweat"
        } else if let Some(reaction) = self.reaction.as_ref().filter(|r| is_petting(r.id)) {
            reaction.id
        } else if has_pet_nuzzle && rng.next_f64() < 0.35 {
            "pet_nuzzle"
        } else {
            "petting"
        };
        if self.reaction.as_ref().is_none_or(|r| r.id != id) {
            self.new_reaction(id, now);
        }
        let mut result = json!({"id":id});
        if busy && let Some(text) = work_line(language, state) {
            result["text"] = Value::String(text.to_owned());
        }
        Some(result)
    }
    fn new_reaction(&mut self, id: &'static str, now: f64) {
        self.sequence += 1;
        self.reaction = Some(PokeReaction {
            id,
            token: format!("poke:{}", self.sequence),
            until: now + 5_500.0,
        });
    }
    /// Finish a matching receipt, ignoring stale tokens.
    pub fn finish(&mut self, token: &str) -> bool {
        if self.reaction.as_ref().is_none_or(|r| r.token != token) {
            return false;
        }
        self.reaction = None;
        true
    }
}
/// Whether a state counts as work for pet/poke interactions.
#[must_use]
pub fn is_working(state: &str) -> bool {
    state == "sweat" || is_work_phase(state)
}
/// Whether a reaction is a petting action.
#[must_use]
pub const fn is_petting(id: &str) -> bool {
    matches!(id.as_bytes(), b"petting" | b"pet_nuzzle")
}
fn work_line(lang: &str, state: &str) -> Option<&'static str> {
    let en = match state {
        "coding" => "Busy coding, don't poke~",
        "thinking" => "Shh, I'm thinking…",
        "searching" => "On the trail. One sec!",
        "reading" => "Hang on, I'm reading…",
        "wrench" => "Hold still, I'm tightening a bolt!",
        "sweat" => "One thing at a time~",
        "holo_desk" => "Easy, paws on the keyboard!",
        "holo_panels" => "Wait, I’m sorting my screens!",
        _ => return None,
    };
    let text = match (lang, state) {
        ("zh", "coding") => "正在写代码呢，别戳我啦～",
        ("zh", "thinking") => "嘘，思路马上就接上啦。",
        ("zh", "searching") => "找到线索了，等我一下！",
        ("zh", "reading") => "等一下嘛，我正看着呢。",
        ("zh", "wrench") => "等等，螺丝还差半圈！",
        ("zh", "sweat") => "一件一件来嘛～",
        ("zh", "holo_desk") => "等等，爪子还在键盘上！",
        ("zh" | "zh-TW", "holo_panels") => "等等，我在排面板呢！",
        ("zh-TW", "coding") => "正在寫程式呢，別戳我啦～",
        ("zh-TW", "thinking") => "噓，思路馬上就接上啦。",
        ("zh-TW", "searching") => "找到線索了，等我一下！",
        ("zh-TW", "reading") => "等一下嘛，我正看著呢。",
        ("zh-TW", "wrench") => "等等，螺絲還差半圈！",
        ("zh-TW", "sweat") => "一件一件來嘛～",
        ("zh-TW", "holo_desk") => "等等，爪子還在鍵盤上！",
        ("ja", "coding") => "コーディング中だよ、つつかないで〜。",
        ("ja", "thinking") => "しーっ、考え中なの。",
        ("ja", "searching") => "手がかり見つけた！ ちょっと待ってね。",
        ("ja", "reading") => "読んでるところだから、ちょっと待って〜。",
        ("ja", "wrench") => "待って、ネジはあと半回し！",
        ("ja", "sweat") => "ひとつずつね〜。",
        ("ja", "holo_desk") => "待って、肉球はキーボードの上！",
        ("ja", "holo_panels") => "パネルを並べてるから待ってね！",
        _ => en,
    };
    Some(text)
}

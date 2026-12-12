//! Korean quote selection around the upstream pet/poke controller.
use crate::{
    Rng,
    l10n::normalize_language,
    upstream::pet_pokes::{PetPokes, PokeReaction},
};
use serde_json::Value;
use std::collections::HashMap;

/// Korean quote history, retained across calls to the wrapped controller.
#[derive(Debug, Default)]
pub struct PetPokeLocalizer {
    last: HashMap<String, String>,
}

/// Stateful pet/poke controller coupled to its Korean quote history.
#[derive(Debug, Default)]
pub struct LocalizedPetPokes {
    inner: PetPokes,
    localizer: PetPokeLocalizer,
}
/// Inputs to a localized pet/poke reaction.
#[derive(Clone, Copy, Debug)]
pub struct LocalizedPokeContext<'a> {
    /// Current pose or work phase.
    pub state: &'a str,
    /// Current time in milliseconds.
    pub now: f64,
    /// Selected language.
    pub language: &'a str,
    /// Whether the pet-nuzzle action is available.
    pub has_pet_nuzzle: bool,
    /// Korean quote pools.
    pub ko_quotes: &'a Value,
}
impl LocalizedPetPokes {
    /// Resolve the inner controller's current reaction.
    pub fn resolve(&mut self, state: &str, now: f64) -> Option<&PokeReaction> {
        self.inner.resolve(state, now)
    }
    /// Extend the current reaction deadline for a captured loop-end clip.
    pub fn extend_until(&mut self, until: f64) {
        self.inner.extend_until(until);
    }
    /// Reset reaction and tap state, retaining quote history.
    pub fn reset(&mut self) {
        self.inner.reset();
    }
    /// Complete a matching reaction.
    pub fn finish(&mut self, token: &str) -> bool {
        self.inner.finish(token)
    }
    /// React using one shared RNG stream, then format localized text.
    pub fn react(
        &mut self,
        context: LocalizedPokeContext<'_>,
        rng: &mut impl Rng,
        format: &impl Fn(&str) -> String,
    ) -> Option<Value> {
        let result = self.inner.react(
            context.state,
            context.now,
            inner_language(context.language),
            context.has_pet_nuzzle,
            rng,
        );
        self.localizer.localize(
            context.language,
            context.state,
            result,
            context.ko_quotes,
            rng,
            format,
        )
    }
}

/// Language to pass to the inner controller before localizing its result.
#[must_use]
pub fn inner_language(language: &str) -> &'static str {
    match normalize_language(language) {
        "ko" => "en",
        other => other,
    }
}

fn fallback(state: &str) -> &'static str {
    match state {
        "thinking" => "쉿, 지금 생각 중이라냥!",
        "coding" => "지금 코딩 중이야, 찌르지 마~",
        "reading" => "여기 집중해서 읽고 있다냥…",
        "running" => "실행 중이야! 잠깐만 기다려~",
        "searching" => "탐정 모드 방해 금지다냥!",
        "sweat" => "열심히 다듬는 중! 잠깐만 기다려~",
        "wrench" => "나사 반 바퀴만 더 조이면 돼!",
        "notes" => "적고 있는 거 잊어버리잖아~",
        "holo_desk" => "홀로그램 만지면 어긋난다냥!",
        "holo_panels" => "화면 흔들지 마~ 집중 중이야!",
        _ => "지금 바쁘다냥! 끝나고 놀아줄게~",
    }
}

impl PetPokeLocalizer {
    fn pick(&mut self, key: &str, pool: &Value, rng: &mut impl Rng) -> String {
        if let Some(line) = pool.as_str() {
            return line.to_owned();
        }
        let Some(pool) = pool.as_array() else {
            return String::new();
        };
        if pool.is_empty() {
            return String::new();
        }
        let lines: Vec<&str> = pool.iter().filter_map(Value::as_str).collect();
        if lines.len() != pool.len() {
            return String::new();
        }
        let chosen = if lines.len() == 1 {
            lines[0]
        } else {
            let previous = self.last.get(key).map(String::as_str);
            let candidates: Vec<_> = lines
                .iter()
                .copied()
                .filter(|line| Some(*line) != previous)
                .collect();
            let options = if candidates.is_empty() {
                &lines
            } else {
                &candidates
            };
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss,
                reason = "RNG is in [0, 1) and the quote pool is bounded by memory"
            )]
            let index = (rng.next_f64() * options.len() as f64).floor() as usize;
            options.get(index).copied().unwrap_or_default()
        };
        self.last.insert(key.to_owned(), chosen.to_owned());
        chosen.to_owned()
    }

    /// Localize a result already returned by the inner controller.
    ///
    /// `format` formats the selected quote with the current player name. Other
    /// languages and results without a matching action are returned unchanged.
    #[must_use]
    pub fn localize(
        &mut self,
        language: &str,
        state: &str,
        result: Option<Value>,
        ko_quotes: &Value,
        rng: &mut impl Rng,
        format: &impl Fn(&str) -> String,
    ) -> Option<Value> {
        let mut result = result?;
        if normalize_language(language) != "ko" {
            return Some(result);
        }
        let id = result.get("id").and_then(Value::as_str).unwrap_or_default();
        let (key, pool, default) = if id == "pout_turn" {
            let reason = result
                .get("reason")
                .filter(|v| gc_core::js::truthy(v))
                .and_then(Value::as_str)
                .unwrap_or("idle");
            let pout = ko_quotes
                .get("pout")
                .filter(|v| v.get("work").is_some() || v.get("idle").is_some());
            let pool = pout
                .and_then(|p| p.get(reason))
                .filter(|v| gc_core::js::truthy(v))
                .or_else(|| {
                    pout.and_then(|p| p.get("idle"))
                        .filter(|v| gc_core::js::truthy(v))
                });
            (format!("pout:{reason}"), pool, fallback("default"))
        } else if id == "sweat" && result.get("text").is_some() {
            let work = ko_quotes.get("workPoke");
            let pool = work
                .and_then(|p| p.get(state))
                .filter(|v| gc_core::js::truthy(v))
                .or_else(|| {
                    work.and_then(|p| p.get("default"))
                        .filter(|v| gc_core::js::truthy(v))
                });
            (format!("workPoke:{state}"), pool, fallback(state))
        } else {
            return Some(result);
        };
        let default_value = Value::String(default.to_owned());
        let text = self.pick(&key, pool.unwrap_or(&default_value), rng);
        if let Some(object) = result.as_object_mut() {
            object.insert("text".to_owned(), Value::String(format(&text)));
        }
        Some(result)
    }
}

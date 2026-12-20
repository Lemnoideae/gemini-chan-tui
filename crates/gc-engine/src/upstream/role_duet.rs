//! The duet triggers of `scripts/role-duet.mjs`.

use std::collections::HashSet;

use gc_frames::characters::CharacterId;
use serde_json::Value;

use super::character::{CharacterMode, SelectionReason};
use crate::{clock::LocalClock, upstream::date_parse};

/// Shortest time between two duets, except after `parallel`.
pub const DUET_COOLDOWN_MS: f64 = 15_000.0;
/// How long a duet stays on screen.
pub const DUET_LENGTH_MS: f64 = 5_200.0;

/// A duet scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    /// The characters swapped.
    Highfive,
    /// Both families are working.
    Parallel,
    /// The departing family's quota ran out.
    Relief,
}

impl Scene {
    /// The upstream scene name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Highfive => "highfive",
            Self::Parallel => "parallel",
            Self::Relief => "relief",
        }
    }
}

/// Evidence about a conversation the foreground client did not report.
#[derive(Debug, Clone, Copy, Default)]
pub struct Inference {
    /// The conversation was inferred from the hook.
    pub conversation: bool,
    /// The inferred conversation is a working main conversation.
    pub work: bool,
}

/// What one tick shows the tracker.
#[derive(Debug, Clone, Default)]
pub struct DuetObservation {
    /// The displayed character.
    pub character: CharacterId,
    /// The effective mode.
    pub mode: CharacterMode,
    /// Why the character was selected; `None` while the display lags the selection.
    pub evidence: Option<SelectionReason>,
    /// The current conversation.
    pub conversation_id: Option<String>,
    /// The hook describes a subagent conversation.
    pub child_conversation: bool,
    /// Concurrent work pairs as `(key, includes this conversation)`.
    pub parallel: Vec<(String, bool)>,
    /// How the conversation was found when the foreground did not report one.
    pub inference: Inference,
    /// Families whose quota is used up; `None` without fresh quota data.
    pub exhausted: Option<Vec<CharacterId>>,
    /// Whether the `parallel` clip is available.
    pub parallel_film: bool,
}

/// A duet that should start now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuetEvent {
    /// The scene.
    pub scene: Scene,
    /// The family that ran out, for `relief`.
    pub departing: Option<CharacterId>,
    /// The work pair, for `parallel`.
    pub pair_key: Option<String>,
}

/// Whether a pair key names `conversation_id` as either member.
#[must_use]
pub fn pair_includes(key: &str, conversation_id: &str) -> bool {
    let Ok(Value::Array(members)) = serde_json::from_str(key) else {
        return false;
    };
    [0, 2]
        .into_iter()
        .any(|at| members.get(at).and_then(Value::as_str) == Some(conversation_id))
}

/// `createRoleDuetTracker`.
#[derive(Debug, Default)]
pub struct DuetTracker {
    previous: Option<DuetObservation>,
    known: Option<CharacterId>,
    last_played: Option<f64>,
    last_scene: Option<Scene>,
    seen_pairs: HashSet<String>,
    relieved: HashSet<CharacterId>,
}

impl DuetTracker {
    /// Record one observation and return the duet it starts. Nothing starts while
    /// `eligible` is false, but the observation is still recorded.
    pub fn observe(
        &mut self,
        next: DuetObservation,
        eligible: bool,
        now: f64,
    ) -> Option<DuetEvent> {
        let previous = self.previous.as_ref();
        let conversation = next.conversation_id.as_deref().filter(|id| !id.is_empty());
        let same_conversation = conversation.is_some()
            && previous.and_then(|p| p.conversation_id.as_deref()) == conversation;
        let auto = next.mode == CharacterMode::Auto;
        if !same_conversation || previous.is_none_or(|p| p.mode != CharacterMode::Auto) || !auto {
            self.known = None;
        }
        let auto_known = auto
            && conversation.is_some()
            && !next.child_conversation
            && matches!(
                next.evidence,
                Some(SelectionReason::Hook | SelectionReason::Conversation)
            );
        let from = if auto {
            auto_known.then_some(self.known).flatten()
        } else {
            previous
                .filter(|p| p.mode != next.mode)
                .map(|p| p.character)
        };
        if auto_known {
            self.known = Some(next.character);
        }
        // A confirmed third-party model breaks the handoff chain. A missing sample does not.
        if !next.child_conversation && next.evidence == Some(SelectionReason::OtherModel) {
            self.known = None;
        }

        let started = next
            .parallel
            .iter()
            .find(|(key, related)| {
                *related
                    && !self.seen_pairs.contains(key)
                    && (same_conversation
                        || next.inference.conversation
                            && previous.is_some_and(|p| {
                                p.inference.work
                                    && p.conversation_id
                                        .as_deref()
                                        .is_some_and(|id| pair_includes(key, id))
                            }))
            })
            .map(|(key, _)| key.clone());
        self.seen_pairs = next.parallel.iter().map(|(key, _)| key.clone()).collect();

        let character = next.character;
        let child = next.child_conversation;
        let parallel_film = next.parallel_film;
        let exhausted = next.exhausted.clone();
        self.previous = Some(next);

        if let Some(exhausted) = &exhausted {
            self.relieved.retain(|family| exhausted.contains(family));
        }
        if !eligible || child {
            return None;
        }
        let switched = from.filter(|from| *from != character);
        let out_of_quota = |family: CharacterId| {
            exhausted
                .as_ref()
                .is_some_and(|list| list.contains(&family))
        };
        let relief = switched.filter(|from| {
            auto_known
                && out_of_quota(*from)
                && !out_of_quota(character)
                && !self.relieved.contains(from)
        });
        let after_cooldown = self
            .last_played
            .is_none_or(|at| now - at >= DUET_COOLDOWN_MS);
        let event = if let Some(departing) = relief {
            self.relieved.insert(departing);
            DuetEvent {
                scene: Scene::Relief,
                departing: Some(departing),
                pair_key: None,
            }
        } else if switched.is_some() && (after_cooldown || self.last_scene == Some(Scene::Parallel))
        {
            DuetEvent {
                scene: Scene::Highfive,
                departing: None,
                pair_key: None,
            }
        } else if switched.is_none() && started.is_some() && after_cooldown && parallel_film {
            DuetEvent {
                scene: Scene::Parallel,
                departing: None,
                pair_key: started,
            }
        } else {
            return None;
        };
        self.last_played = Some(now);
        self.last_scene = Some(event.scene);
        Some(event)
    }
}

/// `resolveDuetFilm`: the scene to show and the clip name, when one is available.
#[must_use]
pub fn resolve_duet_film(
    event: &DuetEvent,
    available: impl Fn(&str) -> bool,
) -> (Scene, Option<&'static str>) {
    let find = |name: &'static str| available(name).then_some(name);
    if event.scene == Scene::Relief {
        let name = if event.departing == Some(CharacterId::Claude) {
            "relief_claude"
        } else {
            "relief"
        };
        return match find(name) {
            Some(film) => (Scene::Relief, Some(film)),
            None => (Scene::Highfive, find("highfive")),
        };
    }
    (event.scene, find(event.scene.as_str()))
}

/// `exhaustedQuotaFamilies` over the engine's quota pools (`id`, `fraction`, `resetTime`).
#[must_use]
pub fn exhausted_families(pools: &[Value], now: f64, clock: &LocalClock) -> Vec<CharacterId> {
    CharacterId::ALL
        .into_iter()
        .filter(|family| {
            ["5h", "weekly"].iter().any(|period| {
                let id = format!("{}:{period}", family.id());
                pools.iter().any(|pool| {
                    pool["id"] == id.as_str()
                        && pool["fraction"].as_f64() == Some(0.0)
                        && match &pool["resetTime"] {
                            Value::Null => true,
                            Value::String(time) => {
                                date_parse::parse_iso_date_with_clock(time, clock) > now
                            }
                            _ => false,
                        }
                })
            })
        })
        .collect()
}

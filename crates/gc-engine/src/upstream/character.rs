//! Model-linked character selection (`scripts/character-selection.mjs`).

use gc_frames::characters::CharacterId;

/// The `characterMode` setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CharacterMode {
    /// Follow the conversation's model.
    #[default]
    Auto,
    /// Always the given character.
    Fixed(CharacterId),
}

impl CharacterMode {
    /// The configuration value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Fixed(id) => id.id(),
        }
    }

    /// Parses a configuration value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        if value == "auto" {
            return Some(Self::Auto);
        }
        CharacterId::parse(value).map(Self::Fixed)
    }

    /// The mode after this one in the `c` key order.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::Fixed(CharacterId::Gemini),
            Self::Fixed(CharacterId::Gemini) => Self::Fixed(CharacterId::Claude),
            Self::Fixed(CharacterId::Claude) => Self::Auto,
        }
    }
}

/// Why a character was selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionReason {
    /// The user fixed the character.
    Fixed,
    /// The hook reported the model.
    Hook,
    /// The conversation recorded the model.
    Conversation,
    /// No model was observed; the default character.
    Fallback,
    /// A model of neither family was observed; the default character.
    OtherModel,
}

impl SelectionReason {
    /// The upstream `reason` string.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Hook => "hook",
            Self::Conversation => "conversation",
            Self::Fallback => "fallback",
            Self::OtherModel => "other-model",
        }
    }
}

/// A selected character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    /// The character.
    pub id: CharacterId,
    /// Why.
    pub reason: SelectionReason,
}

/// `resolveCharacter`: `observation` is a model slug of the current conversation.
#[must_use]
pub fn resolve_character(
    mode: CharacterMode,
    default: CharacterId,
    observation: Option<(&str, SelectionReason)>,
) -> Selection {
    if let CharacterMode::Fixed(id) = mode {
        return Selection {
            id,
            reason: SelectionReason::Fixed,
        };
    }
    if let Some((slug, reason)) = observation
        && let Some(id) = model_family(slug)
    {
        return Selection { id, reason };
    }
    Selection {
        id: default,
        reason: SelectionReason::Fallback,
    }
}

/// The character whose `<family>-` prefix a slug has, with something after it.
#[must_use]
pub fn model_family(slug: &str) -> Option<CharacterId> {
    CharacterId::ALL.into_iter().find(|id| {
        slug.strip_prefix(id.id())
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|rest| !rest.is_empty())
    })
}

/// `normalizeCharacterModel`.
#[must_use]
pub fn normalize_character_model(value: &str) -> Option<String> {
    let lower = gc_core::js::trim(value).to_lowercase();
    let lower = lower.strip_prefix("models/").unwrap_or(&lower);
    let mut slug = String::with_capacity(lower.len());
    let mut space = false;
    for c in lower.chars() {
        if gc_core::js::is_whitespace(c) {
            space = true;
            continue;
        }
        if std::mem::take(&mut space) {
            slug.push('-');
        }
        slug.push(c);
    }
    if space {
        slug.push('-');
    }
    let bytes = slug.as_bytes();
    ((2..=128).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(b)))
    .then_some(slug)
}

/// A model reported for one conversation.
#[derive(Debug, Clone, Copy, Default)]
pub struct ModelObservation<'a> {
    /// The conversation the model belongs to.
    pub conversation_id: Option<&'a str>,
    /// The reported model name.
    pub model: Option<&'a str>,
}

/// `characterForConversation`: the hook's model, then the conversation's, then the default.
#[must_use]
pub fn character_for_conversation(
    mode: CharacterMode,
    default: CharacterId,
    context: ModelObservation<'_>,
    hook: ModelObservation<'_>,
    conversation_id: Option<&str>,
) -> Selection {
    for (observation, source) in [
        (hook, SelectionReason::Hook),
        (context, SelectionReason::Conversation),
    ] {
        if conversation_id.is_none_or(str::is_empty)
            || observation.conversation_id != conversation_id
        {
            continue;
        }
        if let Some(slug) = observation.model.and_then(normalize_character_model) {
            let selected = resolve_character(mode, default, Some((&slug, source)));
            return if selected.reason == SelectionReason::Fallback {
                Selection {
                    reason: SelectionReason::OtherModel,
                    ..selected
                }
            } else {
                selected
            };
        }
    }
    resolve_character(mode, default, None)
}

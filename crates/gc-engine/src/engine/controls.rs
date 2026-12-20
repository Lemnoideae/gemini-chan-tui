//! Configuration action decisions; caller applies persistence and visual side effects.
use super::config::{InitialConfig, skin};
use crate::upstream::character::CharacterMode;
use crate::upstream::quota_format::{
    is_weekly_quota_segment_mode, normalize_weekly_quota_days, normalize_weekly_quota_segments,
};
use gc_frames::characters::CharacterId;
use serde_json::{Value, json};
/// Persistence requested by a control action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Persist {
    /// Do not write or schedule.
    None,
    /// Debounce a write.
    Schedule,
    /// Write immediately and cancel any scheduled write.
    Immediate,
}
/// Action result plus side effects that the engine must execute.
#[derive(Debug, Clone, PartialEq)]
pub struct ControlResult {
    /// JavaScript-visible result.
    pub value: Value,
    /// Persistence effect.
    pub persist: Persist,
    /// The active skin and pending frame paths must be reapplied before persistence.
    pub apply_skin: bool,
    /// Update language-sensitive bubbles after persisting.
    pub relocalize_bubbles: bool,
    /// When bubbles are enabled during a grab, refresh the grab bubble.
    pub refresh_grab_bubble: bool,
}
impl ControlResult {
    fn new(value: Value, persist: Persist) -> Self {
        Self {
            value,
            persist,
            apply_skin: false,
            relocalize_bubbles: false,
            refresh_grab_bubble: false,
        }
    }
}
const SCALES: [&str; 7] = ["auto", "1x", "2x", "3x", "4x", "5x", "6x"];
const LANGUAGES: [&str; 5] = ["ko", "en", "ja", "zh", "zh-TW"];
/// Scale control accepted by the TUI.
#[derive(Debug, Clone, Copy)]
pub enum ScaleAction {
    /// Step up, debouncing only when changed.
    Up,
    /// Step down, debouncing only when changed.
    Down,
    /// Cycle through all modes, persisting immediately.
    Cycle,
    /// Set an already-normalized mode, persisting immediately.
    Set(&'static str),
}
/// Apply one scale action. `config` must be an `initial_config` result.
#[must_use]
pub fn scale(config: &mut InitialConfig, action: ScaleAction) -> ControlResult {
    let current = config.config["scale"].as_str().unwrap_or("auto");
    let index = SCALES.iter().position(|mode| *mode == current).unwrap_or(0);
    let (next, persist) = match action {
        ScaleAction::Up => {
            let next = (index + 1).min(SCALES.len() - 1);
            (
                SCALES[next],
                if next == index {
                    Persist::None
                } else {
                    Persist::Schedule
                },
            )
        }
        ScaleAction::Down => {
            let next = index.saturating_sub(1);
            (
                SCALES[next],
                if next == index {
                    Persist::None
                } else {
                    Persist::Schedule
                },
            )
        }
        ScaleAction::Cycle => (SCALES[(index + 1) % SCALES.len()], Persist::Immediate),
        ScaleAction::Set(mode) => (
            SCALES
                .iter()
                .copied()
                .find(|candidate| *candidate == mode)
                .unwrap_or("auto"),
            Persist::Immediate,
        ),
    };
    if persist != Persist::None {
        config.config["scale"] = json!(next);
        next.clone_into(&mut config.persisted_scale);
    }
    ControlResult::new(json!({"scale":config.config["scale"]}), persist)
}
/// Toggle the terminal renderer and request immediate persistence.
#[must_use]
pub fn toggle_renderer(config: &mut InitialConfig) -> ControlResult {
    let renderer = if config.config["renderer"] == "kitty" {
        "halfblock"
    } else {
        "kitty"
    };
    config.config["renderer"] = json!(renderer);
    ControlResult::new(
        json!({"rendererChanged":true,"renderer":renderer}),
        Persist::Immediate,
    )
}
/// Change skin if it is syntactically valid and is a reserved or discovered selection.
/// `packs` are the discovered skin IDs; their ordering controls cycling.
#[must_use]
pub fn set_skin(config: &mut InitialConfig, selection: &str, packs: &[String]) -> ControlResult {
    set_skin_for(config, CharacterId::Gemini, selection, packs)
}
/// The setting holding a character's skin selection.
#[must_use]
pub const fn skin_key(character: CharacterId) -> &'static str {
    match character {
        CharacterId::Gemini => "skin",
        CharacterId::Claude => "claudeSkin",
    }
}
/// The effective skin selection of a character.
#[must_use]
pub fn skin_selection(config: &Value, character: CharacterId) -> &str {
    config[skin_key(character)]
        .as_str()
        .filter(|id| skin(Some(&json!(id))).is_some())
        .unwrap_or("auto")
}
/// [`set_skin`] for one character; `packs` are that character's discovered skin IDs.
#[must_use]
pub fn set_skin_for(
    config: &mut InitialConfig,
    character: CharacterId,
    selection: &str,
    packs: &[String],
) -> ControlResult {
    let key = skin_key(character);
    let valid = skin(Some(&json!(selection))).is_some()
        && (matches!(selection, "auto" | "default") || packs.iter().any(|id| id == selection));
    if !valid {
        let current = skin_selection(&config.config, character);
        return ControlResult::new(json!({"skin":current}), Persist::None);
    }
    config.config[key] = json!(selection);
    if character == CharacterId::Gemini {
        selection.clone_into(&mut config.persisted_skin);
    }
    let mut result = ControlResult::new(json!({"skin":selection}), Persist::Immediate);
    result.apply_skin = true;
    result
}
/// Cycle through reserved skins followed by the discovered skin order.
#[must_use]
pub fn cycle_skin(config: &mut InitialConfig, packs: &[String]) -> ControlResult {
    cycle_skin_for(config, CharacterId::Gemini, packs)
}
/// [`cycle_skin`] for one character.
#[must_use]
pub fn cycle_skin_for(
    config: &mut InitialConfig,
    character: CharacterId,
    packs: &[String],
) -> ControlResult {
    let choices = std::iter::once("auto")
        .chain(std::iter::once("default"))
        .chain(packs.iter().map(String::as_str))
        .collect::<Vec<_>>();
    let index = choices
        .iter()
        .position(|id| skin_selection(&config.config, character) == *id);
    set_skin_for(
        config,
        character,
        choices[index.map_or(0, |i| (i + 1) % choices.len())],
        packs,
    )
}
/// Set a supported language; the caller performs bubble relocalization after persistence.
#[must_use]
pub fn set_language(config: &mut InitialConfig, language: &str) -> ControlResult {
    if !LANGUAGES.contains(&language) {
        return ControlResult::new(json!({"language":config.config["language"]}), Persist::None);
    }
    config.config["language"] = json!(language);
    let mut result = ControlResult::new(json!({"language":language}), Persist::Immediate);
    result.relocalize_bubbles = true;
    result
}
/// Cycle languages in the TUI order.
#[must_use]
pub fn cycle_language(config: &mut InitialConfig) -> ControlResult {
    let index = LANGUAGES
        .iter()
        .position(|id| config.config["language"].as_str() == Some(*id));
    set_language(
        config,
        LANGUAGES[index.map_or(0, |i| (i + 1) % LANGUAGES.len())],
    )
}
/// Toggle bubbles and indicate whether a held-character bubble needs to be shown.
#[must_use]
pub fn toggle_bubbles(config: &mut InitialConfig, manual_hold: bool) -> ControlResult {
    let enabled = !config.config["showBubble"].as_bool().unwrap_or(false);
    config.config["showBubble"] = json!(enabled);
    let mut result = ControlResult::new(json!({"showBubble":enabled}), Persist::Immediate);
    result.refresh_grab_bubble = enabled && manual_hold;
    result
}
/// Set a canonical quota ID or an ID present in the current pool list; `None` selects automatic.
/// Caller must refresh files before resolving the current pools.
#[must_use]
pub fn set_quota_selection(
    config: &mut InitialConfig,
    selection: Option<&str>,
    available: &[String],
) -> ControlResult {
    let valid = selection.is_none_or(|id| {
        crate::upstream::quota::is_quota_selection(id) || available.iter().any(|pool| pool == id)
    });
    if valid {
        config.config["quotaSelection"] = json!(selection);
    }
    ControlResult::new(
        json!({"quotaSelection":config.config["quotaSelection"]}),
        if valid {
            Persist::Immediate
        } else {
            Persist::None
        },
    )
}
/// Choose the next quota selection. The caller must refresh again and validate with `set_quota_selection`.
#[must_use]
pub fn next_quota_selection(
    config: &InitialConfig,
    available: &[String],
    backward: bool,
) -> Option<String> {
    let canonical = crate::upstream::quota::ENTRIES
        .iter()
        .map(|e| e.id)
        .collect::<Vec<_>>();
    let mut ids = if available.is_empty() {
        canonical.clone()
    } else {
        canonical
            .iter()
            .copied()
            .filter(|id| available.iter().any(|a| a == id))
            .collect()
    };
    if !available.is_empty() {
        ids.extend(
            available
                .iter()
                .map(String::as_str)
                .filter(|id| !canonical.contains(id)),
        );
    }
    let mut cycle = vec![None];
    cycle.extend(ids.into_iter().map(Some));
    let index = cycle
        .iter()
        .position(|item| *item == config.config["quotaSelection"].as_str())
        .unwrap_or(0);
    cycle[if backward {
        (index + cycle.len() - 1) % cycle.len()
    } else {
        (index + 1) % cycle.len()
    }]
    .map(str::to_owned)
}

/// Apply the valid weekly quota settings of `patch`; returns whether anything changed.
pub fn set_weekly_quota(config: &mut InitialConfig, patch: &Value) -> bool {
    let mut changed = false;
    let mut apply = |key: &str, value: Value| {
        if config.config.get(key) != Some(&value) {
            config.config[key] = value;
            changed = true;
        }
    };
    if let Some(mode) = patch["weeklyQuotaSegmentMode"]
        .as_str()
        .filter(|mode| is_weekly_quota_segment_mode(mode))
    {
        apply("weeklyQuotaSegmentMode", json!(mode));
    }
    let days = &patch["weeklyQuotaDays"];
    let valid = days.as_array().is_some_and(|days| {
        !days.is_empty() && days.iter().all(|day| day.as_u64().is_some_and(|n| n <= 6))
    });
    if valid {
        apply("weeklyQuotaDays", json!(normalize_weekly_quota_days(days)));
    }
    let segments = &patch["weeklyQuotaSegments"];
    if segments.is_number() {
        apply(
            "weeklyQuotaSegments",
            json!(normalize_weekly_quota_segments(segments)),
        );
    }
    changed
}

/// API estimate providers in cycling order; the first is the default.
pub const API_PROVIDERS: [&str; 3] = ["auto", "gemini", "claude"];
/// API estimate periods in cycling order; the first is the default.
pub const API_PERIODS: [&str; 2] = ["weekly", "5h"];

fn choice(value: Option<&Value>, choices: &[&'static str]) -> Option<&'static str> {
    let value = value?.as_str()?;
    choices.iter().copied().find(|choice| *choice == value)
}

/// The valid `apiProvider` of a settings object.
#[must_use]
pub fn api_provider(settings: &Value) -> Option<&'static str> {
    choice(settings.get("apiProvider"), &API_PROVIDERS)
}

/// The valid `apiPeriod` of a settings object.
#[must_use]
pub fn api_period(settings: &Value) -> Option<&'static str> {
    choice(settings.get("apiPeriod"), &API_PERIODS)
}

/// The entry after `current`, wrapping around.
#[must_use]
pub fn next_choice(current: &str, choices: &[&'static str]) -> &'static str {
    let index = choices.iter().position(|choice| *choice == current);
    choices[index.map_or(0, |index| (index + 1) % choices.len())]
}

/// Apply the valid API estimate settings of `patch`; returns whether anything changed.
/// Neither setting touches the quota selection or the character.
pub fn set_api_value(config: &mut InitialConfig, patch: &Value) -> bool {
    let mut changed = false;
    for (key, value) in [
        ("apiProvider", api_provider(patch)),
        ("apiPeriod", api_period(patch)),
    ] {
        if let Some(value) = value
            && config.config.get(key).and_then(Value::as_str) != Some(value)
        {
            config.config[key] = json!(value);
            changed = true;
        }
    }
    changed
}

/// The valid `characterMode` of a settings object.
#[must_use]
pub fn character_mode(settings: &Value) -> Option<CharacterMode> {
    CharacterMode::parse(settings.get("characterMode")?.as_str()?)
}

/// The valid `defaultCharacter` of a settings object.
#[must_use]
pub fn default_character(settings: &Value) -> CharacterId {
    settings
        .get("defaultCharacter")
        .and_then(Value::as_str)
        .and_then(CharacterId::parse)
        .unwrap_or_default()
}

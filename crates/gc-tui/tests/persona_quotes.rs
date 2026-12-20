//! Persona dialogue pool and display-width invariants for `quotes-ko.json`.
//!
//! Ports the legacy `tests/tui.test.mjs` Korean dialogue assertions so any
//! edit to `crates/gc-engine/data/quotes-ko.json` is checked deterministically
//! against `docs/PERSONA.md` §5.3.

use std::collections::HashSet;

use gc_engine::clock::LocalClock;
use gc_engine::frames::characters::CharacterId;
use gc_engine::l10n::{
    action_label, korean_quotes, korean_quotes_for, player_name::format_player_dialogue,
};
use gc_tui::text::{display_width, split_graphemes, wrap_text};
use jiff::tz::TimeZone;
use serde::Deserialize;
use serde_json::Value;

const RAW_ACTIONS_JSON: &str = include_str!("../../gc-frames/tests/vectors/actions.json");
const RAW_QUOTES_KO_JSON: &str = include_str!("../../gc-engine/data/quotes-ko.json");

const INNER_WIDTH: usize = 36;
const DEFAULT_NAMES: &[&str] = &["", "지훈", "알렉스"];
const EXTENDED_NAMES: &[&str] = &["", "지훈", "알렉스", "알렉산드리아공주"];
const V120_ACTIONS: &[&str] = &[
    "morning_stretch",
    "noon_wrist_stretch",
    "evening_lamp",
    "bedtime_blanket",
    "planet_flick",
    "head_tilt_wait",
    "pet_nuzzle",
    "quota_half",
];

#[derive(Deserialize)]
struct ActionDef {
    id: String,
    label: String,
}

fn compact_grapheme_len(text: &str) -> usize {
    let compact: String = text
        .chars()
        .filter(|ch| *ch != '\u{feff}' && (!ch.is_whitespace() || *ch == '\u{85}'))
        .collect();
    split_graphemes(&compact).len()
}

fn as_str_vec<'a>(value: &'a Value, ctx: &str) -> Vec<&'a str> {
    let Some(array) = value.as_array() else {
        panic!("expected array at {ctx}");
    };
    array
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            let Some(text) = item.as_str() else {
                panic!("expected string at {ctx}[{idx}]");
            };
            text
        })
        .collect()
}

fn check_wrapped_pool(ctx: &str, pool: &[&str], names: &[&str], terse_labels: &HashSet<&str>) {
    for &raw in pool {
        for &name in names {
            let formatted = format_player_dialogue(raw, name);
            assert!(!formatted.is_empty(), "empty formatted line in {ctx}");
            assert!(
                !formatted.contains('{') && !formatted.contains('}'),
                "unresolved placeholder in {ctx}: {formatted}"
            );
            assert!(
                !terse_labels.contains(formatted.as_str()),
                "terse label leaked in {ctx}: {formatted}"
            );

            let wrapped = wrap_text(&formatted, INNER_WIDTH, 2);
            assert!(
                wrapped.len() <= 2,
                "too many lines in {ctx} (name={name}): {formatted}"
            );

            let total_compact = compact_grapheme_len(&formatted);
            let joined = wrapped.join("");
            let consumed_compact = compact_grapheme_len(&joined);
            assert_eq!(
                consumed_compact, total_compact,
                "unexpected truncation in {ctx} (name={name}): {formatted} -> {wrapped:?}"
            );

            for line in &wrapped {
                assert!(
                    display_width(line) <= INNER_WIDTH,
                    "wrapped line overflow ({} > {INNER_WIDTH}) in {ctx} (name={name}): {line}",
                    display_width(line)
                );
            }
        }
    }
}

#[test]
fn korean_dialogue_excludes_whiskers() {
    assert!(
        !RAW_QUOTES_KO_JSON.contains("수염")
            && !RAW_QUOTES_KO_JSON.to_ascii_lowercase().contains("whisker"),
        "quotes-ko.json must not mention whiskers"
    );
}

fn unique_count(pool: &[&str]) -> usize {
    pool.iter().copied().collect::<HashSet<_>>().len()
}

fn check_min_unique_pool(
    ctx: &str,
    value: &Value,
    min_unique: usize,
    names: &[&str],
    terse_labels: &HashSet<&str>,
) {
    let pool = as_str_vec(value, ctx);
    let unique = unique_count(&pool);
    assert!(
        unique >= min_unique,
        "expected >= {min_unique} unique KO quotes in {ctx}, got {unique}"
    );
    check_wrapped_pool(ctx, &pool, names, terse_labels);
}

fn check_min_len_pool(
    ctx: &str,
    value: &Value,
    min_len: usize,
    names: &[&str],
    terse_labels: &HashSet<&str>,
) {
    let pool = as_str_vec(value, ctx);
    assert!(
        pool.len() >= min_len,
        "expected >= {min_len} quotes in {ctx}, got {}",
        pool.len()
    );
    check_wrapped_pool(ctx, &pool, names, terse_labels);
}

fn check_core_pools(quotes: &Value, terse_labels: &HashSet<&str>) {
    check_min_unique_pool(
        "ambient",
        &quotes["ambient"],
        12,
        DEFAULT_NAMES,
        terse_labels,
    );
    check_min_unique_pool(
        "pout.work",
        &quotes["pout"]["work"],
        6,
        DEFAULT_NAMES,
        terse_labels,
    );
    check_min_unique_pool(
        "pout.idle",
        &quotes["pout"]["idle"],
        6,
        DEFAULT_NAMES,
        terse_labels,
    );

    check_min_len_pool(
        "workPoke.default",
        &quotes["workPoke"]["default"],
        4,
        DEFAULT_NAMES,
        terse_labels,
    );
    let Some(work_poke_map) = quotes["workPoke"].as_object() else {
        panic!("expected object at workPoke");
    };
    for (key, value) in work_poke_map {
        let ctx = format!("workPoke.{key}");
        let pool = as_str_vec(value, &ctx);
        check_wrapped_pool(&ctx, &pool, DEFAULT_NAMES, terse_labels);
    }

    check_min_len_pool(
        "system.autoResume",
        &quotes["system"]["autoResume"],
        4,
        DEFAULT_NAMES,
        terse_labels,
    );
    check_min_len_pool(
        "system.nameSet",
        &quotes["system"]["nameSet"],
        4,
        &["지훈", "알렉스"],
        terse_labels,
    );
    check_min_len_pool(
        "system.nameCleared",
        &quotes["system"]["nameCleared"],
        3,
        DEFAULT_NAMES,
        terse_labels,
    );
}

fn check_action_and_greeting_pools(
    actions: &[ActionDef],
    quotes: &Value,
    terse_labels: &HashSet<&str>,
) {
    for action in actions {
        let ctx = format!("states.{}", action.id);
        check_min_unique_pool(
            &ctx,
            &quotes["states"][&action.id],
            10,
            DEFAULT_NAMES,
            terse_labels,
        );
    }

    for &id in V120_ACTIONS {
        let ctx = format!("states.{id}");
        let pool = as_str_vec(&quotes["states"][id], &ctx);
        assert_eq!(pool.len(), 10, "expected 10 quotes in {ctx}");
        let named_count = pool.iter().filter(|q| q.contains("{?name:")).count();
        assert_eq!(named_count, 5, "expected 5 named templates in {ctx}");
        check_wrapped_pool(&ctx, &pool, EXTENDED_NAMES, terse_labels);
    }

    for scene in ["morning", "late_night"] {
        let ctx = format!("greetings.{scene}");
        let pool = as_str_vec(&quotes["greetings"][scene], &ctx);
        assert_eq!(unique_count(&pool), 6, "expected 6 unique quotes in {ctx}");
        let named_count = pool.iter().filter(|q| q.contains("{?name:")).count();
        assert_eq!(named_count, 3, "expected 3 named templates in {ctx}");
        check_wrapped_pool(&ctx, &pool, EXTENDED_NAMES, terse_labels);
    }

    for id in ["proud", "spin"] {
        let ctx = format!("workDone.{id}");
        check_min_unique_pool(
            &ctx,
            &quotes["workDone"][id],
            5,
            DEFAULT_NAMES,
            terse_labels,
        );
    }
}

fn check_interaction_and_timed_pools(quotes: &Value, terse_labels: &HashSet<&str>) {
    for key in [
        "feather",
        "yarn",
        "selectFeather",
        "selectYarn",
        "putAway",
        "busy",
    ] {
        let ctx = format!("toy.{key}");
        check_min_len_pool(&ctx, &quotes["toy"][key], 1, DEFAULT_NAMES, terse_labels);
    }

    for (ctx, value) in [
        ("drag.grabbed.idle", &quotes["drag"]["grabbed"]["idle"]),
        ("drag.grabbed.work", &quotes["drag"]["grabbed"]["work"]),
        ("drag.dropped", &quotes["drag"]["dropped"]),
    ] {
        check_min_unique_pool(ctx, value, 6, DEFAULT_NAMES, terse_labels);
    }

    let mut exact_pools: Vec<(String, Vec<&str>, usize)> = vec![
        (
            "sleep.doze".to_owned(),
            as_str_vec(&quotes["sleep"]["doze"], "sleep.doze"),
            10,
        ),
        (
            "sleep.wake.nap".to_owned(),
            as_str_vec(&quotes["sleep"]["wake"]["nap"], "sleep.wake.nap"),
            5,
        ),
        (
            "sleep.wake.doze".to_owned(),
            as_str_vec(&quotes["sleep"]["wake"]["doze"], "sleep.wake.doze"),
            5,
        ),
        (
            "sleep.startledWork".to_owned(),
            as_str_vec(&quotes["sleep"]["startledWork"], "sleep.startledWork"),
            10,
        ),
        (
            "drag.grabbed.sleeping".to_owned(),
            as_str_vec(
                &quotes["drag"]["grabbed"]["sleeping"],
                "drag.grabbed.sleeping",
            ),
            5,
        ),
        (
            "drag.droppedSleeping".to_owned(),
            as_str_vec(&quotes["drag"]["droppedSleeping"], "drag.droppedSleeping"),
            5,
        ),
    ];

    let Some(idle_by_time) = quotes["idleByTime"].as_object() else {
        panic!("expected object at idleByTime");
    };
    for (key, value) in idle_by_time {
        let expected = if matches!(key.as_str(), "morning" | "lunch" | "evening") {
            8
        } else {
            5
        };
        let ctx = format!("idleByTime.{key}");
        let pool = as_str_vec(value, &ctx);
        exact_pools.push((ctx, pool, expected));
    }

    for (ctx, pool, expected) in exact_pools {
        assert_eq!(pool.len(), expected, "expected {expected} quotes in {ctx}");
        assert_eq!(
            unique_count(&pool),
            expected,
            "expected {expected} unique quotes in {ctx}"
        );
        check_wrapped_pool(&ctx, &pool, DEFAULT_NAMES, terse_labels);
    }
}

#[test]
fn korean_dialogue_pools_satisfy_persona_invariants() {
    let actions: Vec<ActionDef> = match serde_json::from_str(RAW_ACTIONS_JSON) {
        Ok(parsed) => parsed,
        Err(err) => panic!("failed to parse actions.json: {err}"),
    };
    assert_eq!(actions.len(), 37, "expected 37 actions in actions.json");

    let quotes = korean_quotes();
    let clock = LocalClock::new(TimeZone::UTC);
    let daytime_ms = 12.0 * 3_600_000.0;
    let nighttime_ms = 0.0;

    let mut terse_labels: HashSet<&str> = HashSet::new();
    for action in &actions {
        let ko_label = action_label("ko", &action.id, Some(&action.label), daytime_ms, &clock);
        assert!(!ko_label.is_empty(), "empty KO label for {}", action.id);
        assert_ne!(
            ko_label, action.label,
            "missing localized KO label for {}",
            action.id
        );
        terse_labels.insert(ko_label);
    }
    terse_labels.insert(action_label(
        "ko",
        "sleeping",
        Some("Sleeping"),
        nighttime_ms,
        &clock,
    ));

    check_core_pools(quotes, &terse_labels);
    check_action_and_greeting_pools(&actions, quotes, &terse_labels);
    check_interaction_and_timed_pools(quotes, &terse_labels);
}

/// Every string pool of a quote book as `(path, lines)`.
fn pools<'a>(path: &str, value: &'a Value, out: &mut Vec<(String, Vec<&'a str>)>) {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                pools(&format!("{path}.{key}"), value, out);
            }
        }
        _ => out.push((path.to_owned(), as_str_vec(value, path))),
    }
}

/// Claude-chan's book has the same sections as Gemini-chan's, the same width, template
/// and label rules, none of Gemini-chan's feline traits and no comma after a connective
/// ending.
#[test]
fn claude_dialogue_pools_satisfy_persona_invariants() {
    let actions: Vec<ActionDef> = match serde_json::from_str(RAW_ACTIONS_JSON) {
        Ok(parsed) => parsed,
        Err(err) => panic!("failed to parse actions.json: {err}"),
    };
    let quotes = korean_quotes_for(CharacterId::Claude);
    let clock = LocalClock::new(TimeZone::UTC);
    let terse_labels: HashSet<&str> = actions
        .iter()
        .flat_map(|action| {
            [0.0, 12.0 * 3_600_000.0]
                .map(|now| action_label("ko", &action.id, Some(&action.label), now, &clock))
        })
        .collect();

    let mut claude = Vec::new();
    pools("claude", quotes, &mut claude);
    let mut gemini = Vec::new();
    pools("claude", korean_quotes(), &mut gemini);
    let claude_paths: HashSet<&str> = claude.iter().map(|(path, _)| path.as_str()).collect();
    for (path, _) in &gemini {
        // Actions without their own art use the lines of the clip standing in for them.
        if let Some(id) = path.strip_prefix("claude.states.")
            && CharacterId::Claude.media_id(id) != id
            && !claude_paths.contains(path.as_str())
        {
            let media = format!("claude.states.{}", CharacterId::Claude.media_id(id));
            assert!(claude_paths.contains(media.as_str()), "no lines for {path}");
            continue;
        }
        assert!(claude_paths.contains(path.as_str()), "missing {path}");
    }

    for (path, pool) in &claude {
        let minimum = if path.starts_with("claude.states.") {
            6
        } else {
            2
        };
        assert!(unique_count(pool) >= minimum, "{path}: {}", pool.len());
        assert_eq!(unique_count(pool), pool.len(), "repeated line in {path}");
        let names: &[&str] = if path == "claude.system.nameSet" {
            &["지훈", "알렉스", "알렉산드리아공주"]
        } else {
            EXTENDED_NAMES
        };
        check_wrapped_pool(path, pool, names, &terse_labels);
        for line in pool {
            for banned in [
                "수염",
                "whisker",
                "냥",
                "고양이",
                "꼬리",
                "앞발",
                "젤리",
                "그르릉",
                "참치",
            ] {
                assert!(!line.contains(banned), "{banned} in {path}: {line}");
            }
            for comma in [
                "고, ", "며, ", "면서, ", "서, ", "니, ", "면, ", "는데, ", "지만, ",
            ] {
                assert!(!line.contains(comma), "connective comma in {path}: {line}");
            }
        }
    }
}

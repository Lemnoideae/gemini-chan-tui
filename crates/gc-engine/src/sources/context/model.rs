//! Host context model normalization and pinned model enumeration.
/// License for the Context Panel model enumeration.
pub const MODEL_ENUM_LICENSE: &str = include_str!("LICENSE.context-panel");

/// Normalize a producer model name to the upstream slug format.
#[must_use]
pub fn model_slug(raw: &str) -> String {
    let mut value = gc_core::js::to_lower_case(gc_core::js::trim(raw));
    if value.ends_with(')') {
        let before = &value[..value.len() - 1];
        let start = before.rfind(')').map_or(0, |i| i + 1);
        if let Some(relative) = before[start..].find('(') {
            let index = start + relative;
            let prefix = before[..index].trim_end_matches(gc_core::js::is_whitespace);
            value = format!("{}-{}", prefix, &before[index + 1..]);
        }
    }
    let mut collapsed = String::new();
    let mut whitespace = false;
    for c in value.chars() {
        if gc_core::js::is_whitespace(c) {
            if !whitespace {
                collapsed.push('-');
            }
            whitespace = true;
        } else {
            collapsed.push(c);
            whitespace = false;
        }
    }
    if let Some(rest) = collapsed.strip_prefix("claude-") {
        let major_len = rest.bytes().take_while(u8::is_ascii_digit).count();
        if major_len > 0 {
            let mut end = major_len;
            if rest.as_bytes().get(end) == Some(&b'.') {
                let count = rest[end + 1..]
                    .bytes()
                    .take_while(u8::is_ascii_digit)
                    .count();
                if count > 0 {
                    end += count + 1;
                }
            }
            if let Some(suffix) = rest.get(end..).and_then(|s| s.strip_prefix('-'))
                && let Some(kind) = ["sonnet", "opus", "haiku"]
                    .iter()
                    .find(|kind| suffix.starts_with(**kind))
            {
                collapsed = format!("claude-{kind}-{}{}", &rest[..end], &suffix[kind.len()..]);
            }
        }
    }
    if let Some(rest) = collapsed.strip_prefix("claude-")
        && let Some(hyphen) = rest.find('-')
    {
        let word = &rest[..hyphen];
        let suffix = &rest[hyphen + 1..];
        let digits = suffix.bytes().take_while(u8::is_ascii_digit).count();
        if !word.is_empty()
            && word.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            && digits > 0
            && suffix.as_bytes().get(digits) == Some(&b'.')
        {
            collapsed = format!(
                "claude-{word}-{}-{}",
                &suffix[..digits],
                &suffix[digits + 1..]
            );
        }
    }
    collapsed
}
/// Resolve a pinned Context Panel model enumeration value.
#[must_use]
pub fn model_id(id: u32) -> Option<&'static str> {
    Some(match id {
        246 => "gemini-2.5-pro",
        312 => "gemini-2.5-flash",
        313 | 329 => "gemini-2.5-flash-thinking",
        330 => "gemini-2.5-flash-lite",
        281 | 282 => "claude-sonnet-4",
        290 | 291 => "claude-opus-4",
        333 | 334 => "claude-sonnet-4-5",
        340 | 341 => "claude-haiku-4-5",
        342 => "gpt-oss-120b-medium",
        1016 | 1036 | 1037 => "gemini-3.1-pro",
        1018 | 1047 | 1084 => "gemini-3-flash-preview",
        1020 => "gemini-3.5-flash-medium",
        1021 => "gemini-3.1-flash-image",
        1026 => "claude-opus-4-6",
        1035 => "claude-sonnet-4-6",
        1050 => "gemini-3.1-flash-lite",
        1071 => "gemini-3.6-flash-high",
        1072 => "gemini-3.6-flash-medium",
        1073 => "gemini-3.6-flash-low",
        1132 | 1133 => "gemini-3.5-flash-high",
        1187 => "gemini-3.5-flash-extra-low",
        1196 | 1266 => "gemini-3.6-flash",
        1298 => "gemini-3.7-flash-high",
        1299 => "gemini-3.7-flash-medium",
        1300 => "gemini-3.7-flash-low",
        1301 => "gemini-3.7-flash-tiered",
        1318 => "gemini-3.8-flash-high",
        1319 => "gemini-3.8-flash-medium",
        1320 => "gemini-3.8-flash-low",
        1322 => "gemini-3.8-flash-tiered",
        1400 => "claude-opus-5-5-low",
        1401 => "claude-opus-5-5-medium",
        1402 => "claude-opus-5-5-high",
        1403 => "claude-sonnet-5-5-low",
        1404 => "claude-sonnet-5-5-medium",
        1405 => "claude-sonnet-5-5-high",
        1417 => "gemini-4-argon-high",
        1418 => "gemini-4-argon-medium",
        1419 => "gemini-4-argon-low",
        1427 => "gemini-4-carbon-high",
        1437 => "gemini-4-carbon-medium",
        1438 => "gemini-4-carbon-low",
        1525 => "gemini-4-hydrogen-high",
        1526 => "gemini-4-hydrogen-medium",
        1527 => "gemini-4-hydrogen-low",
        1528 => "gemini-4-hydrogen-xhigh",
        1533 => "gemini-4-neon-medium",
        1537 => "gemini-4-neon-high",
        1667 => "gemini-pro-orchestrator",
        1669 => "gemini-flash-worker-agy",
        1681 => "gemini-pro-orchestrator-argon",
        _ => return None,
    })
}
/// Select metadata, latest accounted planner, or pbtxt model, in upstream priority order.
#[must_use]
pub fn choose_model(database_model: &str, selected: &str, steps: &[serde_json::Value]) -> String {
    if !database_model.is_empty() {
        return database_model.to_owned();
    }
    let latest = steps.iter().rev().find(|step| {
        step.get("type").and_then(serde_json::Value::as_str) == Some("PLANNER_RESPONSE")
            && ["input_tokens", "cache_read_tokens"].iter().any(|key| {
                step.get(*key)
                    .and_then(super::safe_integer)
                    .is_some_and(|value| value > 0)
            })
    });
    latest
        .and_then(|step| step.get("model"))
        .and_then(serde_json::Value::as_str)
        .map(model_slug)
        .filter(|model| !model.is_empty())
        .unwrap_or_else(|| selected.to_owned())
}
/// Extract the selected agent model from `antigravity_state.pbtxt`.
#[must_use]
pub fn selected_model(text: &str) -> String {
    const KEY: &str = "last_selected_agent_model";
    for (at, _) in text.match_indices(KEY) {
        let mut rest = &text[at + KEY.len()..];
        rest = rest.trim_start_matches(gc_core::js::is_whitespace);
        let Some(after) = rest.strip_prefix(':') else {
            continue;
        };
        rest = after.trim_start_matches(gc_core::js::is_whitespace);
        if let Some(after) = rest.strip_prefix('"') {
            rest = after;
        }
        let end = rest
            .bytes()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-'))
            .count();
        if end == 0 {
            continue;
        }
        let selected = &rest[..end];
        if let Some(id) = selected
            .strip_prefix("MODEL_PLACEHOLDER_M")
            .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        {
            return id
                .parse::<u32>()
                .ok()
                .and_then(|n| n.checked_add(1000))
                .and_then(model_id)
                .unwrap_or("")
                .to_owned();
        }
        let legacy = selected.strip_prefix("MODEL_").unwrap_or("");
        let legacy = legacy
            .strip_prefix("GOOGLE")
            .or_else(|| legacy.strip_prefix("OPENAI"))
            .unwrap_or(legacy);
        let legacy = legacy.strip_prefix('_').unwrap_or(legacy);
        if matches!(
            legacy,
            "GEMINI_2_5_FLASH" | "GEMINI_2_5_PRO" | "GPT_OSS_120B_MEDIUM" | "CLAUDE_4_5_HAIKU"
        ) {
            return model_slug(
                &legacy
                    .to_ascii_lowercase()
                    .replace("2_5", "2.5")
                    .replace("4_5", "4.5")
                    .replace('_', "-"),
            );
        }
        let lower = selected.to_ascii_lowercase();
        if ["gemini-", "claude-", "gpt-"]
            .iter()
            .any(|prefix| lower.starts_with(prefix))
        {
            return model_slug(selected);
        }
        return String::new();
    }
    String::new()
}

//! Formatting of transcript summaries after host model lookup.
use super::{ledger::summarize_ledger, safe_integer};
use serde_json::{Value, json};

/// Host-provided summary inputs. `model` must already be a normalized model slug.
#[derive(Debug)]
pub struct SummaryOptions<'a> {
    /// Selected conversation ID, if known.
    pub id: Option<&'a str>,
    /// Whether the conversation's existence is known.
    pub known: bool,
    /// Most recent source modification time in epoch milliseconds.
    pub updated_at: f64,
    /// Model selected by host metadata or the latest planner row.
    pub model: &'a str,
    /// Context limit from host metadata, when valid.
    pub database_limit: Option<u64>,
    /// Available skills count.
    pub skills_count: u64,
    /// Enabled MCP server count.
    pub mcp_count: u64,
}
fn token_value(value: Option<&Value>) -> f64 {
    value
        .filter(|v| safe_integer(v).is_some_and(|v| v > 0))
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
}
fn compact(value: f64, precise: bool) -> String {
    let (scaled, suffix, digits) = if value >= 1_000_000.0 {
        (value / 1_000_000.0, "M", 1)
    } else if value < 1_000.0 {
        return gc_core::js::number_to_string(value);
    } else {
        let n = value / 1000.0;
        (n, "k", usize::from(precise || n < 99.95))
    };
    let n = gc_core::js::string_to_number(&gc_core::js::to_fixed(scaled, digits));
    format!("{}{suffix}", gc_core::js::number_to_string(n))
}
/// Drop a trailing thinking tier, which the label does not show.
fn without_thinking_tier(model: &str) -> &str {
    // The longer spellings come first so that `-extra-low` is not read as `-low`.
    const TIERS: [&str; 11] = [
        "-minimal",
        "-extra-low",
        "-extra-high",
        "-xlow",
        "-xhigh",
        "-low",
        "-high",
        "-medium",
        "-max",
        "-tiered",
        "-none",
    ];
    TIERS
        .iter()
        .find_map(|tier| model.strip_suffix(tier))
        .unwrap_or(model)
}
fn model_label(model: &str) -> String {
    if model.is_empty() {
        return "Default model".into();
    }
    if model == "gemini-pro-orchestrator" {
        return "Orchestrator (Carbon)".into();
    }
    if model == "gemini-pro-orchestrator-argon" {
        return "Orchestrator (Argon)".into();
    }
    let mut parts: Vec<&str> = without_thinking_tier(model).split('-').collect();
    // The upstream replaces the version separator only for claude-<word>-<major>-<minor>.
    let version = if parts.len() >= 4
        && parts[0] == "claude"
        && !parts[1].is_empty()
        && parts[1]
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && !parts[2].is_empty()
        && parts[2].bytes().all(|c| c.is_ascii_digit())
        && !parts[3].is_empty()
        && parts[3].bytes().all(|c| c.is_ascii_digit())
    {
        Some(format!("{}.{}", parts[2], parts[3]))
    } else {
        None
    };
    if let Some(ref version) = version {
        parts.splice(2..4, [version.as_str()]);
    }
    parts
        .into_iter()
        .map(|s| {
            let mut chars = s.chars();
            chars.next().map_or_else(String::new, |first| {
                format!("{}{}", first.to_uppercase(), chars.as_str())
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}
/// Render an upstream-shaped summary using a normalized model and optional metadata limit.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "Node represents metadata counts and limits as JavaScript numbers"
)]
pub fn summarize(steps: &[Value], options: &SummaryOptions<'_>) -> Value {
    let ledger = summarize_ledger(steps);
    let used = ledger["usedTokens"].as_f64().unwrap_or(0.0);
    let mut latest = None;
    let mut pending = false;
    for step in steps {
        match step.get("type").and_then(Value::as_str) {
            Some("CHECKPOINT") => pending = true,
            Some("PLANNER_RESPONSE")
                if token_value(step.get("input_tokens"))
                    + token_value(step.get("cache_read_tokens"))
                    > 0.0 =>
            {
                latest = Some(step);
                pending = false;
            }
            _ => {}
        }
    }
    let row_limit = latest.map_or(0.0, |step| {
        ["context_limit", "context_window", "max_context_tokens"]
            .iter()
            .map(|key| token_value(step.get(*key)))
            .find(|v| *v > 0.0)
            .unwrap_or(0.0)
    });
    let db_limit = options
        .database_limit
        .filter(|n| *n > 0 && *n <= 9_007_199_254_740_991)
        .map_or(0.0, |n| n as f64);
    let is_known_model = ["gemini-", "claude-", "gpt-"]
        .iter()
        .any(|prefix| options.model.starts_with(prefix))
        && !options.model.contains("orchestrator");
    let limit = if db_limit > 0.0 {
        db_limit
    } else if row_limit > 0.0 {
        row_limit
    } else if is_known_model {
        256_000.0
    } else {
        512_000.0
    };
    let percentage = used / limit * 100.0;
    let tone = if used > 300_000.0 || percentage > 70.0 {
        "high"
    } else if used >= 150_000.0 || percentage >= 40.0 {
        "warm"
    } else {
        "cool"
    };
    let usage = format!(
        "{} / {} ({}%)",
        compact(used, true),
        compact(limit, true),
        gc_core::js::to_fixed(percentage, 1)
    );
    let mut details = Vec::new();
    if options.known {
        details.push(usage.clone());
    }
    if !options.model.is_empty() {
        details.push(model_label(options.model));
    }
    if !pending
        && let Some(step) = latest
        && step
            .get("cache_read_tokens")
            .and_then(safe_integer)
            .is_some_and(|n| n >= 0)
    {
        let prompt =
            token_value(step.get("input_tokens")) + token_value(step.get("cache_read_tokens"));
        let hit = ledger["cacheHitRate"].as_f64().unwrap_or(0.0);
        details.push(format!(
            "Input {} · {}% cached",
            compact(prompt, true),
            gc_core::js::number_to_string(gc_core::js::math_round(hit))
        ));
    }
    json!({"conversationId":options.id,"available":used>0.0,"isEmpty":options.known && used==0.0,"updatedAt":options.updated_at,
      "usedTokens":used,"contextLimit":limit,"limitTokens":limit,"percent":percentage,"usedPct":percentage,"tone":tone,
      "text":if options.known {compact(used,false)}else{"—".into()},"details":details,
      "tooltip":if options.known {format!("Context: {usage}")}else{"Context: unavailable".into()},
      "model":options.model,"modelLabel":model_label(options.model),"freeTokens":(limit-used).max(0.0),
      "cacheHitRate":ledger["cacheHitRate"],"cacheReadTokens":ledger["cacheReadTokens"],"sessionCacheRate":ledger["sessionCacheRate"],
      "compactionCount":ledger["compactionCount"],"compactionSavedTokens":ledger["compactionSavedTokens"],"buckets":ledger["buckets"],"topTools":ledger["topTools"],
      "skillsCount":options.skills_count,"mcpCount":options.mcp_count})
}

#[cfg(test)]
mod tests {
    use super::model_label;
    #[test]
    fn labels_omit_the_thinking_tier() {
        for (model, label) in [
            ("gemini-4-neon-medium", "Gemini 4 Neon"),
            ("gemini-4-neon-extra-low", "Gemini 4 Neon"),
            ("gemini-4-hydrogen-xhigh", "Gemini 4 Hydrogen"),
            ("gemini-3.5-flash-tiered", "Gemini 3.5 Flash"),
            ("claude-opus-4-6-thinking", "Claude Opus 4.6 Thinking"),
            ("claude-sonnet-4-5", "Claude Sonnet 4.5"),
        ] {
            assert_eq!(model_label(model), label, "{model}");
        }
    }
}

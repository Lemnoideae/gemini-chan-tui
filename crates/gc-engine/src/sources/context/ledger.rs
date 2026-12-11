//! Transcript token-attribution ledger.
use super::{
    safe_integer,
    transcript::{estimate_step, estimate_text},
};
use serde_json::{Value, json};

fn tokens(value: Option<&Value>) -> f64 {
    value
        .filter(|v| safe_integer(v).is_some_and(|n| n > 0))
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
}
fn prompt(step: &Value) -> f64 {
    tokens(step.get("input_tokens")) + tokens(step.get("cache_read_tokens"))
}
fn ratio(part: f64, total: f64) -> f64 {
    if total == 0.0 {
        0.0
    } else {
        part / total * 100.0
    }
}
#[expect(
    clippy::cast_precision_loss,
    reason = "Node converts lengths to IEEE-754 numbers"
)]
fn js_length(value: usize) -> f64 {
    value as f64
}
fn estimate_value(value: &Value) -> f64 {
    js_length(estimate_text(value))
}
#[derive(Default)]
struct Ledger {
    buckets: [f64; 4],
    tools: Vec<(String, f64)>,
    calls: Vec<Option<String>>,
    first_prompt: f64,
    fixed_system: f64,
    latest: Option<Value>,
    pending: Option<f64>,
    compactions: u64,
    saved: f64,
    session_input: f64,
    session_cache: f64,
}
impl Ledger {
    fn sum(&self) -> f64 {
        self.buckets.iter().sum()
    }
    fn tool(&mut self, name: Option<&str>, count: f64) {
        self.buckets[2] += count;
        if let Some(name) = name.filter(|s| !s.is_empty())
            && count != 0.0
        {
            if let Some((_, total)) = self.tools.iter_mut().find(|(key, _)| key == name) {
                *total += count;
            } else {
                self.tools.push((name.to_owned(), count));
            }
        }
    }
    fn reconcile(&mut self, target: f64) {
        let current = self.sum();
        if current <= target {
            self.buckets[3] += target - current;
            return;
        }
        let reserve = self.buckets[3].min(self.fixed_system).min(target);
        self.buckets[3] -= reserve;
        let budget = target - reserve;
        let mut assigned = 0.0;
        for bucket in &mut self.buckets {
            *bucket = (*bucket * budget / (current - reserve)).floor();
            assigned += *bucket;
        }
        let old_tools: f64 = self.tools.iter().map(|(_, n)| n).sum();
        if old_tools > self.buckets[2] {
            for (_, value) in &mut self.tools {
                *value = (*value * self.buckets[2] / old_tools).floor();
            }
        }
        self.buckets[3] += reserve + budget - assigned;
    }
    fn reset(&mut self, summary: f64) {
        self.buckets = [
            0.0,
            0.0,
            0.0,
            if self.first_prompt == 0.0 {
                10_000.0
            } else {
                self.fixed_system
            } + summary,
        ];
        self.tools.clear();
        self.calls.clear();
    }
    fn observe(&mut self, step: &Value) {
        let kind = step.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "CHECKPOINT" {
            let output = tokens(step.get("output_tokens"));
            let summary = if output == 0.0 {
                js_length(estimate_step(step))
            } else {
                output
            };
            if let Some(pending) = self.pending {
                self.saved += (pending - self.sum()).max(0.0);
            }
            let p = prompt(step);
            self.pending = Some(if p == 0.0 { self.sum() } else { p });
            self.compactions += 1;
            self.reset(summary);
            return;
        }
        if kind == "PLANNER_RESPONSE" {
            let input = prompt(step);
            if input == 0.0 {
                return;
            }
            if self.first_prompt == 0.0 {
                self.first_prompt = input;
                if self.sum() > (input * 0.85).floor() {
                    self.reconcile((input * 0.85).floor());
                }
                self.fixed_system = input - self.sum();
            }
            if let Some(pending) = self.pending.take() {
                self.saved += (pending - input).max(0.0);
            } else if let Some(last) = self.latest.as_ref()
                && prompt(last) - input > 5000.0_f64.max(prompt(last) * 0.12)
            {
                self.compactions += 1;
                self.saved += prompt(last) - input;
                self.reset(0.0);
            }
            self.reconcile(input);
            self.latest = Some(step.clone());
            self.session_input += input;
            self.session_cache += tokens(step.get("cache_read_tokens"));
            let calls = step
                .get("tool_calls")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            self.calls = calls
                .iter()
                .map(|call| call.get("name").and_then(Value::as_str).map(str::to_owned))
                .collect();
            let weights: Vec<f64> = calls
                .iter()
                .map(|call| estimate_value(&Value::String(gc_core::json::to_js_string(call))))
                .collect();
            let total_weight: f64 = weights.iter().sum::<f64>()
                + estimate_value(step.get("content").unwrap_or(&Value::Null))
                + estimate_value(step.get("thinking").unwrap_or(&Value::Null));
            let output = tokens(step.get("output_tokens"));
            let mut tool_output = 0.0;
            for (index, weight) in weights.iter().enumerate() {
                let allocation = if *weight == 0.0 {
                    0.0
                } else {
                    (output * weight / total_weight).floor()
                };
                let name = self.calls[index].clone();
                self.tool(name.as_deref(), allocation);
                tool_output += allocation;
            }
            self.buckets[1] += output - tool_output;
            return;
        }
        let estimate = js_length(estimate_step(step));
        if kind == "USER_INPUT" {
            self.buckets[0] += estimate;
        } else if step.get("source").and_then(Value::as_str) == Some("SYSTEM")
            || kind == "SYSTEM_MESSAGE"
        {
            self.buckets[3] += estimate;
        } else if matches!(
            kind,
            "GENERIC" | "TOOL_RESULT" | "TOOL_OUTPUT" | "TOOL_RESPONSE"
        ) {
            let pending = if self.calls.is_empty() {
                None
            } else {
                self.calls.remove(0)
            };
            let name = step
                .get("tool_name")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or(pending);
            self.tool(name.as_deref(), estimate);
        } else {
            self.buckets[3] += estimate;
        }
    }
}
/// Summarize transcript token attribution and compaction metrics before formatting/model lookup.
#[must_use]
pub fn summarize_ledger(steps: &[Value]) -> Value {
    let mut ledger = Ledger::default();
    for step in steps {
        ledger.observe(step);
    }
    if let Some(pending) = ledger.pending {
        ledger.saved += (pending - ledger.sum()).max(0.0);
    }
    if ledger.first_prompt == 0.0
        && !steps.is_empty()
        && ledger.compactions == 0
        && ledger.sum() != 0.0
    {
        ledger.buckets[3] += 10_000.0;
    }
    let cache = if ledger.pending.is_none() {
        ledger
            .latest
            .as_ref()
            .map_or(0.0, |v| tokens(v.get("cache_read_tokens")))
    } else {
        0.0
    };
    let hit = ledger
        .latest
        .as_ref()
        .filter(|_| ledger.pending.is_none())
        .map_or(0.0, |v| ratio(cache, prompt(v)));
    let used = ledger.sum();
    let names = ["messages", "replies", "tools", "system"];
    let buckets: serde_json::Map<String, Value> = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            (
                (*n).into(),
                json!({"tokens":ledger.buckets[i],"pct":ratio(ledger.buckets[i],used)}),
            )
        })
        .collect();
    ledger.tools.retain(|(_, n)| *n > 0.0);
    ledger.tools.sort_by(|a, b| b.1.total_cmp(&a.1));
    let tools: Vec<Value> = ledger
        .tools
        .iter()
        .take(5)
        .map(|(name, count)| json!({"name":name,"tokens":count}))
        .collect();
    json!({"usedTokens":used,"buckets":buckets,"topTools":tools,"compactionCount":ledger.compactions,"compactionSavedTokens":ledger.saved,"cacheReadTokens":cache,"cacheHitRate":hit,"sessionCacheRate":ratio(ledger.session_cache,ledger.session_input)})
}

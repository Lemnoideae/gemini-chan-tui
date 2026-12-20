//! API-equivalent value: Node differential vectors, the incremental scan and settings.
use gc_engine::sources::api_value::{
    ApiValueReader, BrainRoots, format_usd, matches_pool_family, pool_cycle_window,
    summarize_api_value,
};
use serde_json::{Value, json};
use std::{fmt::Write as _, path::Path};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const RESET: &str = "2026-12-22T00:00:00Z";

/// 2026-12-20T00:00:00Z.
const NOW: f64 = 1_797_724_800_000.0;

fn vectors() -> Result<Value, serde_json::Error> {
    serde_json::from_str(include_str!("vectors/api-value.json"))
}

/// Numbers compare by value, as JavaScript does not separate `0` from `0.0`.
fn same(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
        }
        _ => actual == expected,
    }
}

#[test]
fn summaries_should_match_node() -> TestResult {
    let data = vectors()?;
    let rows = data["summaries"].as_array().ok_or("summaries")?;
    assert!(rows.len() > 600);
    for row in rows {
        let steps = row["steps"].as_array().ok_or("steps")?;
        let actual = summarize_api_value(steps, row["family"].as_str()).unwrap_or(Value::Null);
        assert!(same(&actual, &row["result"]), "{row}\n{actual}");
    }
    Ok(())
}

#[test]
fn windows_and_families_should_match_node() -> TestResult {
    let data = vectors()?;
    for row in data["windows"].as_array().ok_or("windows")? {
        let actual = row["selection"]
            .as_str()
            .and_then(|selection| pool_cycle_window(selection, &row["pool"], row["now"].as_f64()?));
        let actual = actual.map_or(Value::Null, |w| {
            json!({"id":w.id,"name":w.name,"family":w.family,"startMs":w.start_ms,
                "endMs":w.end_ms,"resetTime":w.reset_time})
        });
        assert!(same(&actual, &row["result"]), "{row}\n{actual}");
    }
    for row in data["families"].as_array().ok_or("families")? {
        let model = row["model"].as_str().ok_or("model")?;
        let family = row["family"].as_str().ok_or("family")?;
        assert_eq!(
            matches_pool_family(model, family),
            row["result"].as_bool().ok_or("result")?,
            "{row}"
        );
    }
    Ok(())
}

#[cfg(feature = "oracle")]
#[test]
fn api_value_vectors_should_match_fresh_node_output_when_oracle_enabled() -> TestResult {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let status = std::process::Command::new("node")
        .arg(root.join("tests/oracle/upstream/gen-api-value.mjs"))
        .arg("--check")
        .status()?;
    assert!(status.success());
    Ok(())
}

/// A fresh `brain` directory, removed on drop.
struct Brain(std::path::PathBuf);
impl Brain {
    fn new(label: &str) -> std::io::Result<Self> {
        let dir = std::env::temp_dir().join(format!("gc-api-value-{label}-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
}
impl Drop for Brain {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn row(index: usize, model: &str, at: &str, input: u64) -> String {
    json!({"type":"PLANNER_RESPONSE","step_index":index,"created_at":at,"model":model,
        "input_tokens":input,"cache_read_tokens":100,"output_tokens":10})
    .to_string()
}

fn write_log(brain: &Path, id: &str, name: &str, text: &str) -> std::io::Result<()> {
    let logs = brain.join(id).join(".system_generated/logs");
    std::fs::create_dir_all(&logs)?;
    std::fs::write(logs.join(name), text)
}

/// Fixed rows carry fixed dates, so the clock of these tests is fixed too. The scan cutoff
/// compares file modification times, which only have to be newer than a week before `NOW`.
fn window() -> Result<gc_engine::sources::api_value::CycleWindow, &'static str> {
    pool_cycle_window("gemini:weekly", &json!({"resetTime":RESET,"name":"G"}), NOW).ok_or("window")
}

#[test]
fn a_large_brain_directory_should_be_parsed_once() -> TestResult {
    let dir = Brain::new("large")?;
    let brain = dir.0.clone();
    for conversation in 0..50 {
        let mut text = String::new();
        for index in 0..500 {
            if index % 2 == 0 {
                writeln!(
                    text,
                    "{}",
                    row(index, "gemini-4-neon-high", "2026-12-19T00:00:00Z", 1)
                )?;
            } else {
                writeln!(text, r#"{{"type":"USER_INPUT","step_index":{index}}}"#)?;
            }
        }
        write_log(
            &brain,
            &format!("chat-{conversation}"),
            "transcript.jsonl",
            &text,
        )?;
    }
    let mut reader = ApiValueReader::new(BrainRoots::Fixed(vec![brain.clone()]));
    let window = window()?;
    let first = reader.cycle(&window, NOW);
    assert_eq!(first["conversations"], 50);
    assert_eq!(first["totalTokens"], 50 * 250 * 111);
    assert_eq!(reader.parses(), 50);
    for step in 1..5 {
        assert_eq!(
            reader.cycle(&window, NOW + f64::from(step) * 20_000.0),
            first
        );
    }
    assert_eq!(reader.parses(), 50, "unchanged files are not parsed again");
    write_log(
        &brain,
        "chat-0",
        "transcript.jsonl",
        &row(0, "gemini-4-neon", "2026-12-19T00:00:00Z", 5),
    )?;
    let changed = reader.cycle(&window, NOW + 120_000.0);
    assert_eq!(reader.parses(), 51);
    assert_ne!(changed, first);
    std::fs::remove_dir_all(brain.join("chat-1"))?;
    assert_eq!(reader.cycle(&window, NOW + 180_000.0)["conversations"], 49);
    Ok(())
}

#[test]
fn full_and_compact_transcripts_should_merge_and_filter_by_window() -> TestResult {
    let dir = Brain::new("merge")?;
    let brain = dir.0.clone();
    let inside = "2026-12-19T00:00:00Z";
    let full = [
        row(1, "gemini-4-neon", "2026-12-01T00:00:00Z", 1000),
        row(2, "claude-opus-4", inside, 1000),
        row(3, "gemini-4-neon", inside, 1000),
    ]
    .join("\n");
    let compact = [
        row(3, "gemini-4-neon", inside, 1000),
        row(4, "gemini-4-neon", inside, 2000),
    ]
    .join("\n");
    write_log(&brain, "chat", "transcript_full.jsonl", &full)?;
    write_log(&brain, "chat", "transcript.jsonl", &compact)?;
    let mut reader = ApiValueReader::new(BrainRoots::Fixed(vec![brain]));
    let cycle = reader.cycle(&window()?, NOW);
    assert_eq!(cycle["uncachedTokens"], 3000);
    assert_eq!(cycle["conversations"], 1);
    let (all, model) = reader.conversation("chat", None, None, NOW);
    assert_eq!(all.ok_or("all")?["uncachedTokens"], 5000);
    assert_eq!(model.as_deref(), Some("gemini-4-neon"));
    let (claude, _) = reader.conversation("chat", None, Some("claude"), NOW);
    assert_eq!(claude.ok_or("claude")?["uncachedTokens"], 1000);
    assert_eq!(
        reader.conversation("missing", None, None, NOW),
        (None, None)
    );
    assert_eq!(reader.conversation("..", None, None, NOW), (None, None));
    Ok(())
}

#[test]
fn dollars_should_be_grouped_and_never_round_a_charge_to_zero() {
    assert_eq!(format_usd(None), "—");
    assert_eq!(format_usd(Some(0.0)), "$0.00");
    assert_eq!(format_usd(Some(0.004)), "<$0.01");
    assert_eq!(format_usd(Some(1.234)), "$1.23");
    assert_eq!(format_usd(Some(1_234_567.891)), "$1,234,567.89");
}

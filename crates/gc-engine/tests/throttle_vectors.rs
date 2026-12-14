//! Differential vectors for quote throttle scheduling.
use gc_engine::upstream::quote_throttle::{QuoteThrottle, bubble_remaining};
use serde_json::Value;
#[test]
fn throttle_should_match_node_timer_sequence() {
    let data: Value = serde_json::from_str(include_str!("vectors/throttle.json")).unwrap();
    for row in data["remaining"].as_array().unwrap() {
        assert_eq!(
            bubble_remaining(row["expiry"].as_f64().unwrap(), row["at"].as_f64().unwrap()),
            row["result"].as_f64().unwrap()
        );
    }
    let mut throttle = QuoteThrottle::<String>::default();
    for row in data["rows"].as_array().unwrap() {
        let a = &row["action"];
        let now = a["at"].as_f64().unwrap();
        let mut shown = Vec::new();
        let mut display = |s: String| {
            shown.push(s);
            !a["reject"].as_bool().unwrap_or(false)
        };
        match a["op"].as_str().unwrap() {
            "offer" => throttle.offer(
                a["id"].as_str().unwrap().into(),
                a["interactive"].as_bool().unwrap_or(false),
                now,
                &mut display,
            ),
            "advance" => {
                if throttle.deadline().is_some_and(|d| d <= now) {
                    throttle.flush(now, &mut display);
                }
            }
            "reset" => throttle.reset(),
            "discard" => throttle.discard_pending(),
            _ => panic!("unknown action"),
        }
        assert_eq!(serde_json::to_value(shown).unwrap(), row["shown"], "{row}");
        assert_eq!(throttle.deadline(), row["deadline"].as_f64(), "{row}");
    }
}
#[cfg(feature = "oracle")]
#[test]
fn throttle_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-throttle.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

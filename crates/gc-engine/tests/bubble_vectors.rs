//! Node vectors for greeting and event bubble state.
use gc_engine::{
    Rng,
    upstream::{
        bubbles::{
            BubbleContext, BubbleEvent, BubbleOptions, ConversationBubbles, DailyGreeting,
            EventBubbles, GreetingContext,
        },
        routine::Routine,
    },
};
use serde_json::{Value, json};
#[derive(Default)]
struct ScriptedRng {
    calls: u64,
}
impl Rng for ScriptedRng {
    fn next_f64(&mut self) -> f64 {
        let draws = [0.5, 0.1, 0.9];
        let i = usize::try_from(self.calls % 3).unwrap_or_default();
        self.calls += 1;
        draws[i]
    }
}
#[test]
fn bubbles_should_match_node_queue_claims_and_rng() {
    let data: Value = serde_json::from_str(include_str!("vectors/bubbles.json")).unwrap();
    let mut rng = ScriptedRng::default();
    let mut greet = DailyGreeting::default();
    let mut bubbles = EventBubbles::default();
    for row in data["rows"].as_array().unwrap() {
        let scene = match row["scene"].as_str() {
            Some("morning") => Some("morning"),
            Some("late_night") => Some("late_night"),
            _ => None,
        };
        let routine = Routine {
            slot: "morning",
            is_noon_window: false,
            local_date_key: String::new(),
            festival: None,
            greeting_scene: scene,
            greeting_date_key: row["date"].as_str().map(str::to_owned),
        };
        let greeting = GreetingContext {
            routine: scene.map(|_| &routine),
            state: row["state"].as_str().unwrap(),
            idle_eligible: row["eligible"].as_bool().unwrap_or(true),
            auto_mode: row["auto"].as_bool().unwrap_or(true),
            busy_or_recovering: row["work"].as_bool().unwrap_or(false)
                || row["recovering"].as_bool().unwrap_or(false),
        };
        let events: Vec<BubbleEvent<'_>> =
            row["events"].as_array().map_or_else(Vec::new, |events| {
                events
                    .iter()
                    .map(|e| BubbleEvent {
                        id: e["id"].as_str().unwrap(),
                        event_id: e["eventId"].as_str().unwrap(),
                        turn_id: e["turnId"].as_str(),
                        until: e["until"].as_f64().unwrap(),
                    })
                    .collect()
            });
        let c = BubbleContext {
            greeting,
            event_id: row["event"].as_str(),
            turn_id: row["turn"].as_str(),
            events: &events,
            quota_alert: row["alert"].as_str(),
            quota_low: row["low"].as_bool(),
            quota_label: row["label"].as_str(),
            quota_tier: row["tier"].as_str(),
            has_quota_half: row["half"].as_bool().unwrap_or(false),
            activity_at: row["activity"].as_f64(),
        };
        let o = BubbleOptions {
            now: row["now"].as_f64().unwrap(),
            quiet: row["quiet"].as_bool().unwrap_or(true),
            enabled: row["enabled"].as_bool().unwrap_or(true),
            ready: row["ready"].as_bool().unwrap_or(true),
        };
        let mut claims = Vec::new();
        let mut claim = |date: &str, scene: &str| {
            claims.push(json!({"date":date,"scene":scene}));
            !row["deny"].as_bool().unwrap_or(false)
        };
        let output = bubbles
            .resolve(c, o, &mut rng, &mut greet, &mut claim)
            .unwrap_or(Value::Null);
        assert_eq!(output, row["output"], "{row}");
        assert_eq!(rng.calls, row["calls"].as_u64().unwrap(), "{row}");
        assert_eq!(Value::Array(claims), row["claims"], "{row}");
    }
}
#[test]
fn conversations_should_evict_least_recently_used_after_sixteen() {
    let mut cache = ConversationBubbles::default();
    for id in 0..16 {
        cache.get(&id.to_string()).0.ready_at = f64::from(id);
    }
    assert_eq!(cache.get("0").0.ready_at, 0.0);
    cache.get("new").0.ready_at = 99.0;
    assert_eq!(cache.get("0").0.ready_at, 0.0);
    assert_eq!(cache.get("1").0.ready_at, f64::NEG_INFINITY);
}
#[derive(Default)]
struct HalfRng {
    calls: u64,
}
impl Rng for HalfRng {
    fn next_f64(&mut self) -> f64 {
        self.calls += 1;
        0.5
    }
}
#[test]
fn conversations_should_match_node_lru_and_shared_greetings() {
    let data: Value = serde_json::from_str(include_str!("vectors/conversations.json")).unwrap();
    let mut cache = ConversationBubbles::default();
    let mut rng = HalfRng::default();
    for row in data["rows"].as_array().unwrap() {
        let now = row["now"].as_f64().unwrap();
        let (item, greeting) = cache.get(row["id"].as_str().unwrap());
        let was_new = !item.ready_at.is_finite();
        if was_new {
            item.ready_at = now;
        }
        let scene = if row["scene"] == "morning" {
            "morning"
        } else {
            "late_night"
        };
        let routine = Routine {
            slot: "morning",
            is_noon_window: false,
            local_date_key: String::new(),
            festival: None,
            greeting_scene: Some(scene),
            greeting_date_key: row["date"].as_str().map(str::to_owned),
        };
        let g = GreetingContext {
            routine: Some(&routine),
            state: "idle",
            idle_eligible: true,
            auto_mode: true,
            busy_or_recovering: false,
        };
        let c = BubbleContext {
            greeting: g,
            event_id: None,
            turn_id: None,
            events: &[],
            quota_alert: None,
            quota_low: None,
            quota_label: None,
            quota_tier: None,
            has_quota_half: false,
            activity_at: Some(0.0),
        };
        let o = BubbleOptions {
            now,
            quiet: true,
            enabled: true,
            ready: true,
        };
        let mut claims = Vec::new();
        let mut claim = |date: &str, scene: &str| {
            claims.push(json!({"date":date,"scene":scene}));
            true
        };
        let output = item
            .events
            .resolve(c, o, &mut rng, greeting, &mut claim)
            .unwrap_or(Value::Null);
        assert_eq!(output, row["output"], "{row}");
        assert_eq!(was_new, row["wasNew"].as_bool().unwrap(), "{row}");
        assert_eq!(item.ready_at, row["readyAt"].as_f64().unwrap(), "{row}");
        assert_eq!(rng.calls, row["calls"].as_u64().unwrap(), "{row}");
        assert_eq!(Value::Array(claims), row["claims"], "{row}");
    }
}
#[cfg(feature = "oracle")]
#[test]
fn conversation_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-conversations.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
#[cfg(feature = "oracle")]
#[test]
fn bubble_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-bubbles.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}

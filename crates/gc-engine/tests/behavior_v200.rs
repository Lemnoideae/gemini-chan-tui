//! Engine behavior for upstream 2.0.0. These replace the retired plugin 1.2.0 traces and need
//! neither Node nor an installed plugin.
use gc_engine::{
    clock::LocalClock,
    engine::{
        companion::{Engine, EngineOptions, QuotaSource, Tick},
        files::EngineFilePaths,
    },
    random::Mulberry32,
    sources::{BackgroundTaskSource, PresenceSource, quota_poller::CurrentQuota},
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const NOW: f64 = 1_780_315_200_000.0;
const ACTIONS: [&str; 17] = [
    "idle",
    "sleeping",
    "coding",
    "holo_desk",
    "holo_panels",
    "reading",
    "notes",
    "thinking",
    "searching",
    "running",
    "error",
    "proud",
    "coffee",
    "low_quota",
    "reset_hype",
    "eat_tokens",
    "wave",
];

/// Remaining quota fractions of the two Gemini pools, shared with the running engine.
#[derive(Clone, Default)]
struct Quota(Rc<Cell<(f64, f64)>>);
impl Quota {
    fn set(&self, five_hour: f64) {
        self.0.set((five_hour, 0.8));
    }
}
impl QuotaSource for Quota {
    fn current(&mut self, now: f64) -> CurrentQuota {
        let (five_hour, weekly) = self.0.get();
        CurrentQuota {
            quota: Some(json!({"available":true,"windows":{
                "gemini5h":{"fraction":five_hour},"geminiWeekly":{"fraction":weekly}}})),
            quota_updated_at: Some(now),
            stale: false,
        }
    }
    fn refresh(&mut self) {}
}
struct Background(Rc<Cell<bool>>);
impl BackgroundTaskSource for Background {
    fn is_active(&mut self, _: Option<&Value>, _: bool, _: f64) -> bool {
        self.0.get()
    }
}
struct Presence(Rc<RefCell<bool>>);
impl PresenceSource for Presence {
    fn is_present(&mut self, _: f64, _: Option<&Value>, _: Option<&Value>) -> bool {
        *self.0.borrow()
    }
}

/// An engine over a synthetic plugin whose clips last twenty seconds.
struct Fixture {
    root: PathBuf,
    engine: Engine<Mulberry32>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
impl Fixture {
    fn new(name: &str, mode: &str, language: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().join(format!("gc-v200-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let sidecar = root.join("plugin/sidecars/gemini_chan");
        let states = root.join("plugin/assets/states");
        std::fs::create_dir_all(&sidecar)?;
        std::fs::create_dir_all(&states)?;
        let actions: Vec<Value> = ACTIONS
            .iter()
            .map(|id| {
                let ambient = matches!(*id, "coffee" | "low_quota");
                json!({"id":id,"frames":vec![format!("{id}.png"); 20],"frameMs":1000,
                    "idleAmbient":ambient,"oneShot":ambient})
            })
            .collect();
        std::fs::write(
            sidecar.join("actions.json"),
            Value::from(actions).to_string(),
        )?;
        for id in ACTIONS {
            std::fs::write(states.join(format!("{id}.png")), [])?;
        }
        let engine = Engine::new(
            EngineOptions {
                plugin: root.join("plugin"),
                cache: root.join("cache"),
                files: EngineFilePaths {
                    hook: root.join("state.json"),
                    active_conversation: root.join("active-conversation.json"),
                    telemetry: root.join("cli-telemetry.json"),
                    quota_snapshot: None,
                    hint: root.join("tui-hook-hint.json"),
                },
                custom_quotes: None,
                config_output: None,
                saved: json!({}),
                options: json!({"transitionMode":mode,"language":language,"skin":"default","renderer":"halfblock"}),
                environment: json!({}),
                now: NOW,
                clock: LocalClock::new(jiff::tz::TimeZone::UTC),
            },
            Mulberry32::new(1),
        )?;
        Ok(Self { root, engine })
    }
    fn hook(&self, fields: &Value, at: f64) -> TestResult {
        let mut session = json!({"conversationId":"conv","turnId":"turn","updatedAt":at});
        for (key, value) in fields.as_object().ok_or("hook fields")? {
            session[key] = value.clone();
        }
        std::fs::write(
            self.root.join("state.json"),
            json!({"latestConversationId":"conv","sessions":{"conv":session}}).to_string(),
        )?;
        Ok(())
    }
    fn work(&self, state: &str, at: f64) -> TestResult {
        self.hook(&json!({"event":"PreToolUse","state":state}), at)
    }
    fn telemetry(&self, used: u64, at: f64) -> TestResult {
        std::fs::write(
            self.root.join("cli-telemetry.json"),
            json!({"updatedAt":at,"conversation_id":"conv","context_window":
                {"context_window_size":200_000,"current_usage":{"input_tokens":used}}})
            .to_string(),
        )?;
        Ok(())
    }
    fn tick(&mut self, offset: f64) -> Result<Tick, Box<dyn std::error::Error>> {
        self.engine
            .tick(NOW + offset, &mut |_, _| false)
            .map_err(|_| "tick".into())
    }
    /// The non-idle poses shown while nothing happens for `seconds`.
    fn ambient_poses(&mut self, seconds: u32) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let mut poses: Vec<String> = Vec::new();
        let mut previous = "idle".to_owned();
        for half in 0..seconds * 2 {
            let pose = self.tick(f64::from(half) * 500.0)?.pose;
            if pose != previous && pose != "idle" {
                poses.push(pose.clone());
            }
            previous = pose;
        }
        Ok(poses)
    }
}
fn bubble_id(tick: &Tick) -> Option<&str> {
    tick.bubble
        .as_ref()
        .and_then(|bubble| bubble["id"].as_str())
}

#[test]
fn low_quota_alerts_once_and_only_reminds_intermittently() -> TestResult {
    let mut f = Fixture::new("low", "immediate", "en")?;
    let quota = Quota::default();
    quota.set(0.12);
    f.engine.set_quota_source(quota);
    let tick = f.tick(0.0)?;
    assert_eq!(tick.pose, "idle");
    assert_eq!(tick.quota["lowQuota"], true);
    assert_eq!(bubble_id(&tick), Some("low_quota"));
    assert_eq!(
        tick.bubble.as_ref().map(|b| b["text"].clone()),
        Some(json!("gemini:5h: 12%"))
    );
    let poses = f.ambient_poses(240)?;
    assert!(poses.iter().any(|p| p == "low_quota"), "{poses:?}");
    assert!(
        poses.windows(2).all(|w| w != ["low_quota", "low_quota"]),
        "{poses:?}"
    );
    Ok(())
}

#[test]
fn quota_between_twenty_and_twenty_five_percent_is_not_low() -> TestResult {
    let mut f = Fixture::new("half", "immediate", "en")?;
    let quota = Quota::default();
    quota.set(0.22);
    f.engine.set_quota_source(quota);
    let tick = f.tick(0.0)?;
    assert_eq!(tick.quota["lowQuota"], false);
    assert_ne!(bubble_id(&tick), Some("low_quota"));
    let poses = f.ambient_poses(240)?;
    assert!(poses.iter().all(|p| p != "low_quota"), "{poses:?}");
    Ok(())
}

#[test]
fn a_korean_low_quota_alert_uses_the_persona_line() -> TestResult {
    let mut f = Fixture::new("korean", "immediate", "ko")?;
    let quota = Quota::default();
    quota.set(0.12);
    f.engine.set_quota_source(quota);
    let korean = f.tick(0.0)?;
    assert_eq!(bubble_id(&korean), Some("low_quota"));
    let line = korean.bubble.as_ref().and_then(|b| b["text"].as_str());
    assert!(line.is_some_and(|text| text != "gemini:5h: 12%" && !text.is_empty()));
    assert_eq!(
        f.engine.set_language("en", NOW + 100.0)["language"],
        "en",
        "language switch"
    );
    let english = f.tick(200.0)?;
    let line = english.bubble.as_ref().and_then(|b| b["text"].as_str());
    assert!(
        line.is_none_or(|text| !text.chars().any(|c| ('가'..='힣').contains(&c))),
        "{line:?}"
    );
    Ok(())
}

#[test]
fn quota_pools_can_be_selected_and_cycled() -> TestResult {
    let mut f = Fixture::new("select", "immediate", "en")?;
    let quota = Quota::default();
    quota.set(0.4);
    f.engine.set_quota_source(quota);
    assert_eq!(f.tick(0.0)?.quota["selected"]["id"], "gemini:5h");
    f.engine
        .set_quota_selection(Some("gemini:weekly"), NOW + 100.0)
        .map_err(|_| "select")?;
    assert_eq!(f.tick(200.0)?.quota["selected"]["id"], "gemini:weekly");
    f.engine
        .cycle_quota_pool(1, NOW + 300.0)
        .map_err(|_| "cycle")?;
    assert_eq!(f.tick(400.0)?.quota["selected"]["id"], "gemini:5h");
    Ok(())
}

#[test]
fn a_quota_reset_celebrates_only_after_the_pool_was_low() -> TestResult {
    for (before, celebrated) in [(0.19, true), (0.22, false)] {
        let mut f = Fixture::new(
            if celebrated { "reset" } else { "noreset" },
            "immediate",
            "en",
        )?;
        let quota = Quota::default();
        quota.set(before);
        f.engine.set_quota_source(quota.clone());
        f.tick(0.0)?;
        quota.set(0.95);
        let tick = f.tick(100.0)?;
        assert_eq!(tick.pose == "reset_hype", celebrated, "{before}");
    }
    Ok(())
}

#[test]
fn a_completed_turn_that_used_many_tokens_earns_a_snack() -> TestResult {
    for (used, rewarded) in [(40_000, true), (20_000, false)] {
        let mut f = Fixture::new(
            if rewarded { "snack" } else { "nosnack" },
            "immediate",
            "en",
        )?;
        f.telemetry(10_000, NOW)?;
        f.work("coding", NOW)?;
        assert_eq!(f.tick(0.0)?.pose, "coding");
        f.telemetry(used, NOW + 6_000.0)?;
        f.hook(
            &json!({"event":"Stop","state":"idle","completedTurnId":"turn"}),
            NOW + 6_000.0,
        )?;
        assert_eq!(f.tick(6_000.0)?.pose == "eat_tokens", rewarded, "{used}");
    }
    Ok(())
}

#[test]
fn work_poses_dwell_five_seconds_then_rotate() -> TestResult {
    let mut f = Fixture::new("dwell", "immediate", "en")?;
    f.work("coding", NOW)?;
    assert_eq!(f.tick(0.0)?.pose, "coding");
    f.work("reading", NOW + 1_000.0)?;
    assert_eq!(f.tick(4_999.0)?.pose, "coding");
    assert_eq!(f.tick(5_000.0)?.pose, "reading");
    assert_eq!(f.tick(9_999.0)?.pose, "reading");
    let rotated = f.tick(10_000.0)?.pose;
    assert!(
        ["holo_panels", "notes"].contains(&rotated.as_str()),
        "{rotated}"
    );
    Ok(())
}

#[test]
fn background_tasks_from_owned_sources_start_work_and_release_it_after_the_dwell() -> TestResult {
    let mut f = Fixture::new("sources", "immediate", "en")?;
    let active = Rc::new(Cell::new(false));
    let present = Rc::new(RefCell::new(true));
    f.engine
        .set_background_source(Background(Rc::clone(&active)));
    f.engine.set_presence_source(Presence(present));
    let tick =
        |f: &mut Fixture, offset: f64| f.engine.tick_sources(NOW + offset).map_err(|_| "tick");
    assert_eq!(tick(&mut f, 0.0)?.pose, "idle");
    assert!(f.engine.presentation().antigravity_running);
    active.set(true);
    let running = tick(&mut f, 100.0)?;
    assert_eq!(running.pose, "running");
    assert_eq!(
        running.active_work_category,
        Some(json!("background-tasks"))
    );
    active.set(false);
    assert_eq!(tick(&mut f, 5_099.0)?.pose, "running");
    assert_eq!(tick(&mut f, 5_100.0)?.pose, "idle");
    Ok(())
}

#[test]
fn loop_end_expired_work_is_predicted_after_the_dwell_and_commits_at_the_loop_end() -> TestResult {
    let mut f = Fixture::new("expiry", "loop-end", "en")?;
    // The ninety-second lease runs out a hundred milliseconds after the first tick.
    f.work("coding", NOW - 89_900.0)?;
    assert_eq!(f.tick(0.0)?.pose, "coding");
    let expired = f.tick(100.0)?;
    assert!(!expired.working);
    assert_eq!(
        (expired.pose.as_str(), expired.pending_pose),
        ("coding", None)
    );
    let dwelt = f.tick(5_000.0)?;
    assert_eq!(dwelt.pose, "coding");
    assert_eq!(dwelt.pending_pose.as_deref(), Some("idle"));
    let looped = f.tick(20_000.0)?;
    // Idle or an ambient clip: either way the work pose is gone.
    assert_ne!(looped.pose, "coding");
    assert_eq!(looped.pending_pose, None);
    Ok(())
}

#[test]
fn loop_end_work_change_is_predicted_only_after_the_dwell() -> TestResult {
    let mut f = Fixture::new("change", "loop-end", "en")?;
    f.work("coding", NOW)?;
    assert_eq!(f.tick(0.0)?.pose, "coding");
    f.work("reading", NOW + 200.0)?;
    let held = f.tick(200.0)?;
    assert_eq!((held.pose.as_str(), held.pending_pose), ("coding", None));
    assert_eq!(f.tick(5_000.0)?.pending_pose.as_deref(), Some("reading"));
    assert_eq!(f.tick(20_000.0)?.pose, "reading");
    Ok(())
}

#[test]
fn loop_end_error_wakes_a_sleeping_companion_at_once() -> TestResult {
    let mut f = Fixture::new("startle", "loop-end", "en")?;
    assert_eq!(f.tick(400_000.0)?.pose, "sleeping");
    let at = NOW + 400_100.0;
    f.hook(
        &json!({"event":"PostToolUse","state":"error","errorUntil":at + 5_000.0}),
        at,
    )?;
    let tick = f.tick(400_100.0)?;
    assert_eq!((tick.pose.as_str(), tick.pending_pose), ("error", None));
    Ok(())
}

#[test]
fn background_work_withholds_the_token_snack() -> TestResult {
    let mut f = Fixture::new("busy-snack", "immediate", "en")?;
    f.telemetry(10_000, NOW)?;
    f.work("coding", NOW)?;
    f.tick(0.0)?;
    f.telemetry(40_000, NOW + 6_000.0)?;
    f.hook(
        &json!({"event":"Stop","state":"idle","completedTurnId":"turn"}),
        NOW + 6_000.0,
    )?;
    let tick = f
        .engine
        .tick(NOW + 6_000.0, &mut |_, _| true)
        .map_err(|_| "tick")?;
    assert_eq!(tick.pose, "running");
    Ok(())
}

#[test]
fn a_pinned_pose_holds_over_work_until_auto_mode_returns() -> TestResult {
    let mut f = Fixture::new("pinned", "immediate", "en")?;
    f.work("coding", NOW)?;
    assert_eq!(f.tick(0.0)?.pose, "coding");
    f.engine.handle_action("toggle_bubbles", NOW + 100.0);
    assert_eq!(
        f.engine.select_pose(Some("reading"), false, NOW + 100.0),
        json!({"pinned":"reading","mode":"loop"})
    );
    let pinned = f.tick(200.0)?;
    assert_eq!((pinned.pose.as_str(), pinned.bubble), ("reading", None));
    f.engine.select_pose(None, false, NOW + 300.0);
    // The work cycle restarts after the pin, so any clip of the coding pool may come next.
    let back = f.tick(400.0)?.pose;
    assert!(
        ["coding", "holo_desk", "holo_panels"].contains(&back.as_str()),
        "{back}"
    );
    Ok(())
}

#[test]
fn quota_pools_carry_their_provider_and_weekly_meter() -> TestResult {
    let mut f = Fixture::new("meter", "immediate", "en")?;
    let quota = Quota::default();
    quota.set(0.4);
    f.engine.set_quota_source(quota);
    f.engine
        .set_weekly_quota(&json!({"weeklyQuotaSegmentMode":"custom","weeklyQuotaSegments":10}));
    let tick = f.tick(0.0)?;
    let pools = tick.quota["pools"].as_array().ok_or("pools")?;
    for (id, segments) in [("gemini:5h", 0), ("gemini:weekly", 10)] {
        let pool = pools.iter().find(|p| p["id"] == id).ok_or("pool")?;
        assert_eq!(pool["provider"], "gemini", "{id}");
        assert_eq!(pool["meter"]["segments"], segments, "{id}");
    }
    assert_eq!(tick.quota["selected"]["provider"], "gemini");
    assert_eq!(tick.quota["selected"]["meter"]["segments"], 0);
    Ok(())
}

struct DatedQuota;
impl QuotaSource for DatedQuota {
    fn current(&mut self, now: f64) -> CurrentQuota {
        let window = json!({"fraction":0.6,"resetTime":"2026-06-03T00:00:00Z"});
        CurrentQuota {
            quota: Some(json!({"available":true,"windows":{
                "gemini5h":window,"geminiWeekly":window,"claudeWeekly":window}})),
            quota_updated_at: Some(now),
            stale: false,
        }
    }
    fn refresh(&mut self) {}
}

#[test]
fn api_settings_leave_the_quota_pool_and_the_character_alone() -> TestResult {
    let mut f = Fixture::new("api", "immediate", "en")?;
    f.engine.set_quota_source(DatedQuota);
    let logs = f.root.join("brain/conv/.system_generated/logs");
    std::fs::create_dir_all(&logs)?;
    let row = |index: u32, model: &str| {
        json!({"type":"PLANNER_RESPONSE","step_index":index,"model":model,
            "created_at":"2026-06-01T00:00:00Z","input_tokens":1_000_000})
        .to_string()
    };
    std::fs::write(
        logs.join("transcript.jsonl"),
        [row(1, "claude-opus-4-6"), row(2, "gemini-4-neon")].join("\n"),
    )?;
    f.work("working", NOW)?;
    f.engine
        .set_quota_selection(Some("gemini:5h"), NOW)
        .map_err(|_| "select")?;
    let before = f.tick(100.0)?;
    let api = &before.snapshot.api_value;
    assert_eq!(
        (&api["provider"], &api["period"]),
        (&json!("auto"), &json!("weekly"))
    );
    assert_eq!(api["conversation"]["costUsd"], json!(8.0));
    assert_eq!(api["cycle"]["id"], "gemini:weekly", "{api}");
    assert_eq!(api["cycle"]["costUsd"], json!(3.0));

    let mut at = 200.0;
    for (action, key, expected) in [
        ("cycle_api_provider", "apiProvider", "gemini"),
        ("cycle_api_provider", "apiProvider", "claude"),
        ("cycle_api_period", "apiPeriod", "5h"),
        ("cycle_api_period", "apiPeriod", "weekly"),
        ("cycle_api_provider", "apiProvider", "auto"),
    ] {
        assert_eq!(f.engine.handle_action(action, NOW + at)[key], expected);
        at += 100.0;
        let tick = f.tick(at)?;
        assert_eq!(tick.quota["selected"]["id"], "gemini:5h", "{action}");
        assert_eq!(tick.snapshot.config["quotaSelection"], "gemini:5h");
        assert_eq!(tick.snapshot.active_skin_id, before.snapshot.active_skin_id);
        assert_eq!(tick.pose, before.pose);
        assert_eq!(
            tick.snapshot.config["pinned"],
            before.snapshot.config["pinned"]
        );
    }
    f.engine
        .set_api_value(&json!({"apiProvider":"claude","apiPeriod":"daily"}));
    let api = f.tick(at + 100.0)?.snapshot.api_value;
    assert_eq!(
        (&api["provider"], &api["period"]),
        (&json!("claude"), &json!("weekly"))
    );
    assert_eq!(api["conversation"]["costUsd"], json!(5.0));
    assert_eq!(api["cycle"]["id"], "claude:weekly");
    Ok(())
}

//! Individual wake-minimum regression sensors with isolated synthetic state.
use super::*;
use crate::random::Mulberry32;
use std::sync::atomic::{AtomicUsize, Ordering};
static SEQ: AtomicUsize = AtomicUsize::new(0);
pub(super) const NOW: f64 = 1_780_315_200_000.0;
const DUE: f64 = NOW + 1_000.0;
pub(super) type Error = Box<dyn std::error::Error>;
fn setup() -> Result<(PathBuf, Engine<Mulberry32>), Error> {
    setup_with(r#"[{"id":"idle","frames":["idle.png"]}]"#)
}
pub(super) fn setup_with(actions: &str) -> Result<(PathBuf, Engine<Mulberry32>), Error> {
    let root = std::env::temp_dir().join(format!(
        "gc-wake-unit-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let plugin = root.join("plugin");
    let catalog = plugin.join("sidecars/gemini_chan/actions.json");
    std::fs::create_dir_all(catalog.parent().ok_or("catalog")?)?;
    std::fs::write(catalog, actions)?;
    let mut engine = Engine::new_with_skin_dir(
        EngineOptions {
            plugin,
            cache: root.join("cache"),
            files: EngineFilePaths {
                hook: root.join("state.json"),
                active_conversation: root.join("active.json"),
                telemetry: root.join("telemetry.json"),
                quota_snapshot: None,
                hint: root.join("hint.json"),
            },
            custom_quotes: None,
            config_output: None,
            saved: json!({"showBubble":false}),
            options: json!({"language":"en","skin":"default"}),
            environment: json!({}),
            now: NOW,
            clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        },
        Mulberry32::new(1),
        None,
    )?;
    engine.manual.hold = Some("idle".into());
    Ok((root, engine))
}
fn check(engine: &Engine<Mulberry32>) {
    assert_eq!(engine.next_wake_at(NOW), Some(DUE));
    assert_eq!(engine.next_wake_at(DUE + 5.0), Some(DUE + 5.0));
}
macro_rules! wake_case {
    ($name:ident, $e:ident, $body:block) => {
        #[test]
        fn $name() -> Result<(), Error> {
            let (root,mut $e)=setup()?;
            $body
            check(&$e);
            std::fs::remove_dir_all(root)?;
            Ok(())
        }
    };
}
wake_case!(event_bubble, e, {
    e.event_bubble = Some((json!({"id":"done"}), DUE));
});
wake_case!(popped_pose, e, {
    e.popped_pose = Some(("idle".into(), DUE));
});
wake_case!(manual_poke, e, {
    e.manual_poke = Some(PokeReaction {
        id: "petting",
        token: "x".into(),
        until: DUE,
    });
});
wake_case!(toy_burst, e, {
    e.toy_burst = Some(ToyBurst {
        action: "wave",
        token: "x".into(),
        until: DUE,
    });
});
wake_case!(toy_cooldown, e, {
    e.toy_cooldown_until = DUE;
});
wake_case!(hook_latch, e, {
    e.latched_hook = Some(LatchedHook {
        key: "x".into(),
        pose: "done".into(),
        started: false,
        expires_at: DUE,
    });
});
wake_case!(error_latch, e, {
    e.latched_error = Some(LatchedHook {
        key: "x".into(),
        pose: "error".into(),
        started: false,
        expires_at: DUE,
    });
});
wake_case!(startle, e, {
    e.immediate_startle_until = DUE;
});
wake_case!(token_reward, e, {
    e.rewards.immediate_token_until = DUE;
});
wake_case!(quota_reset, e, {
    e.rewards.reset_until = DUE;
});
wake_case!(pending_startle, e, {
    e.pending_startle = Some((false, DUE));
});
wake_case!(pending_token, e, {
    e.rewards.pending_token_reward = Some((false, DUE));
});
wake_case!(pending_reset, e, {
    e.rewards.pending_quota_reset = Some((false, DUE));
});
#[test]
fn hook_lease_expiry() -> Result<(), Error> {
    let (root, mut e) = setup()?;
    std::fs::write(root.join("state.json"),json!({"latestConversationId":"conv","sessions":{"conv":{"conversationId":"conv","event":"PreToolUse","state":"coding","turnId":"turn","updatedAt":NOW-89_000.0}}}).to_string())?;
    e.work.refresh_files(NOW);
    check(&e);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn telemetry_expiry() -> Result<(), Error> {
    let (root, mut e) = setup()?;
    std::fs::write(
        root.join("telemetry.json"),
        json!({"agent_state":"error","updatedAt":NOW-14_000.0}).to_string(),
    )?;
    e.work.refresh_files(NOW);
    check(&e);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn started_loop_latches_wait_for_single_frame_boundary_without_spinning() -> Result<(), Error> {
    let (root, mut e) = setup()?;
    e.config.config["transitionMode"] = json!("loop-end");
    e.has_ticked = true;
    e.frames.paths = vec![root.join("single.png")];
    e.frames.frame_ms = 100.0;
    e.pose_started_at = NOW;
    e.current_source = "hook-oneshot";
    e.latched_hook = Some(LatchedHook {
        key: "x".into(),
        pose: "done".into(),
        started: true,
        expires_at: NOW - 1.0,
    });
    e.latched_error = Some(LatchedHook {
        key: "y".into(),
        pose: "error".into(),
        started: true,
        expires_at: NOW - 1.0,
    });
    e.pending_startle = Some((true, NOW - 1.0));
    e.rewards.pending_token_reward = Some((true, NOW - 1.0));
    e.rewards.pending_quota_reset = Some((true, NOW - 1.0));
    assert_eq!(e.next_wake_at(NOW), Some(NOW + 450.0));
    assert_eq!(e.next_wake_at(NOW + 500.0), Some(NOW + 500.0));
    // A clip without frames completes on the very next tick (JS `count === 0`).
    e.frames.paths.clear();
    assert_eq!(e.next_wake_at(NOW), Some(NOW));
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn loop_owned_manual_expiry_waits_for_the_boundary() -> Result<(), Error> {
    let (root, mut e) = setup()?;
    e.config.config["transitionMode"] = json!("loop-end");
    e.has_ticked = true;
    e.frames.paths = vec![root.join("single.png")];
    e.frames.frame_ms = 100.0;
    e.pose_started_at = NOW;
    let until = NOW + 100.0;
    e.current_source = "manual-oneshot";
    e.manual.shot = Some(ManualOneShot {
        id: "idle".into(),
        token: "x".into(),
        until,
        once_clip: false,
    });
    assert_eq!(e.next_wake_at(NOW), Some(NOW + 450.0));
    e.manual.shot = None;
    e.current_source = "poke";
    e.manual_poke = Some(PokeReaction {
        id: "petting",
        token: "x".into(),
        until,
    });
    assert_eq!(e.next_wake_at(NOW), Some(NOW + 450.0));
    e.manual_poke = None;
    e.current_source = "toy";
    e.toy_burst = Some(ToyBurst {
        action: "wave",
        token: "x".into(),
        until,
    });
    assert_eq!(e.next_wake_at(NOW), Some(NOW + 450.0));
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn single_frame_ambient_clip_wakes_at_the_loop_boundary() -> Result<(), Error> {
    let (root, mut e) = setup_with(
        r#"[{"id":"idle","frames":["idle.png"]},
            {"id":"stretch","frames":["stretch.png"],"idleAmbient":true,"oneShot":true}]"#,
    )?;
    let routine = routine::evaluate(e.clock.at(NOW));
    let selected = e
        .idle
        .resolve(
            IdleContext {
                now: NOW,
                activity_at: NOW - 20_000.0,
                ambient_chatter: true,
                routine: &routine,
                quota_tier: "full",
            },
            false,
            &mut e.rng,
        )
        .to_owned();
    assert_eq!(selected, "stretch");
    e.config.config["transitionMode"] = json!("loop-end");
    e.has_ticked = true;
    e.pose = selected;
    e.current_source = "idle";
    e.frames.paths = vec![root.join("stretch.png")];
    e.frames.frame_ms = 100.0;
    e.pose_started_at = NOW;
    assert_eq!(e.next_wake_at(NOW), Some(NOW + 450.0));
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn clip_deadline() -> Result<(), Error> {
    let (root, mut e) = setup()?;
    e.clips.resolve(
        Some(ClipCandidate {
            key: "x".into(),
            payload: "done".into(),
        }),
        NOW - 11_000.0,
        false,
        true,
        &mut |_, _| {},
    );
    check(&e);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

/// A loop-end engine whose clips last twenty seconds, so only an immediate switch changes pose.
pub(super) fn loop_end_setup() -> Result<(PathBuf, Engine<Mulberry32>), Error> {
    let actions: Vec<_> = [
        "idle",
        "sleeping",
        "coding",
        "dangling",
        "pout_turn",
        "error",
        "wave",
        "spin",
        "magic",
        "running",
        "proud",
    ]
    .iter()
    .map(|id| json!({"id":id,"frames":vec![format!("{id}.png"); 20],"frameMs":1000}))
    .collect();
    let (root, mut e) = setup_with(&Value::Array(actions.clone()).to_string())?;
    let states = root.join("plugin/assets/states");
    std::fs::create_dir_all(&states)?;
    for action in &actions {
        std::fs::write(
            states.join(action["frames"][0].as_str().ok_or("frame")?),
            [],
        )?;
    }
    e.manual.hold = None;
    e.config.config["transitionMode"] = json!("loop-end");
    Ok((root, e))
}
pub(super) fn step(e: &mut Engine<Mulberry32>, now: f64) -> Result<Tick, Error> {
    e.tick(now, &mut |_, _| false)
        .map_err(|_| Error::from("tick"))
}
#[test]
fn loop_end_drag_release_lands_at_once() -> Result<(), Error> {
    let (root, mut e) = loop_end_setup()?;
    step(&mut e, NOW)?;
    e.begin_grab(NOW + 100.0).map_err(|_| "grab")?;
    assert_eq!(step(&mut e, NOW + 100.0)?.pose, "dangling");
    e.end_grab(NOW + 200.0);
    let tick = step(&mut e, NOW + 200.0)?;
    assert_eq!(tick.pose, "pout_turn");
    assert_eq!(tick.pending_pose, None);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn loop_end_wake_from_sleep_does_not_wait_for_the_loop() -> Result<(), Error> {
    let (root, mut e) = loop_end_setup()?;
    e.work.touch(NOW - 400_000.0);
    assert_eq!(step(&mut e, NOW)?.pose, "sleeping");
    // User activity without any command of its own.
    e.work.touch(NOW + 100.0);
    let tick = step(&mut e, NOW + 100.0)?;
    assert_eq!(tick.pose, "idle");
    assert_eq!(tick.pending_pose, None);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
#[test]
fn loop_end_toy_after_work_drops_the_pending_pose() -> Result<(), Error> {
    let (root, mut e) = loop_end_setup()?;
    let hook = |event: &str, state: &str, at: f64| {
        json!({"latestConversationId":"conv","sessions":{"conv":{"conversationId":"conv","event":event,"state":state,"turnId":"turn","updatedAt":at}}}).to_string()
    };
    std::fs::write(root.join("state.json"), hook("PreToolUse", "coding", NOW))?;
    assert_eq!(step(&mut e, NOW)?.pose, "coding");
    std::fs::write(root.join("state.json"), hook("Stop", "idle", NOW + 6_000.0))?;
    let waiting = step(&mut e, NOW + 6_000.0)?;
    assert_eq!(waiting.pose, "coding");
    assert_eq!(waiting.pending_pose.as_deref(), Some("idle"));
    let reply = e
        .play_toy(NOW + 6_100.0, &mut |_, _| false)
        .map_err(|_| "toy")?;
    let tick = step(&mut e, NOW + 6_100.0)?;
    assert_eq!(Some(tick.pose.as_str()), reply["toyAction"].as_str());
    assert_eq!(tick.pending_pose, None);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

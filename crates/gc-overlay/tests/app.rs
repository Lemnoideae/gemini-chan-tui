//! Headless tests for scheduling, signal sources and PID cleanup.
use std::{
    error::Error,
    time::{Duration, Instant},
};

use calloop::EventLoop;
use gc_overlay::{
    app::{
        Deadlines, IDLE_CEILING_MS, MIN_WAIT_MS, Signal, SignalAction, docking_change,
        insert_signal_sources, install_pid_panic_hook, next_tick_at, reschedule_at, signal_action,
        sync_revealed, tray_changed,
    },
    controller::{Command, Visibility},
};

#[test]
fn next_tick_is_the_earliest_deadline_within_floor_and_ceiling() {
    let at = |engine_wake, persist, fallback| {
        next_tick_at(Deadlines {
            now: 1000.0,
            engine_wake,
            persist,
            fallback,
        }) - 1000.0
    };
    assert!((at(None, None, false) - IDLE_CEILING_MS).abs() < f64::EPSILON);
    assert!((at(None, None, true) - 500.0).abs() < f64::EPSILON);
    assert!((at(Some(1042.0), Some(1900.0), false) - 42.0).abs() < f64::EPSILON);
    assert!((at(Some(5000.0), Some(1900.0), false) - 900.0).abs() < f64::EPSILON);
    assert!((at(Some(900.0), None, false) - MIN_WAIT_MS).abs() < f64::EPSILON);
    assert!((at(Some(9000.0), Some(9000.0), false) - IDLE_CEILING_MS).abs() < f64::EPSILON);
}

#[test]
fn idle_and_hidden_wakes_at_most_twice_a_second() {
    for fallback in [false, true] {
        let (mut now, mut wakeups) = (0.0, 0_u32);
        while now < 60_000.0 {
            now = next_tick_at(Deadlines {
                now,
                fallback,
                ..Deadlines::default()
            });
            wakeups += 1;
        }
        assert!(wakeups <= 120, "{wakeups} wakeups in a minute");
    }
}

#[derive(Default)]
struct Seen(Vec<Signal>);

#[test]
fn signals_keep_their_kind_and_quit_is_fast() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let message = dir.path().join("overlay-signal.json");
    let mut event_loop: EventLoop<Seen> = EventLoop::try_new()?;
    let guard = insert_signal_sources(&event_loop.handle(), |seen: &mut Seen, signal| {
        seen.0.push(signal);
    })?;
    let mut deliver = |number| -> Result<(Signal, Duration), Box<dyn Error>> {
        let mut seen = Seen::default();
        let start = Instant::now();
        signal_hook::low_level::raise(number)?;
        event_loop.dispatch(Duration::from_secs(2), &mut seen)?;
        assert_eq!(seen.0.len(), 1);
        Ok((seen.0.remove(0), start.elapsed()))
    };

    let (toggle, _) = deliver(signal_hook::consts::SIGUSR1)?;
    assert_eq!(
        signal_action(toggle, &message),
        SignalAction::Command(Command::SetVisibility(Visibility::Toggle))
    );
    for (mode, expected) in [("hide", Visibility::Hide), ("show", Visibility::Show)] {
        std::fs::write(&message, format!(r#"{{"mode":"{mode}"}}"#))?;
        let (remote, _) = deliver(signal_hook::consts::SIGUSR2)?;
        assert_eq!(
            signal_action(remote, &message),
            SignalAction::Command(Command::SetVisibility(expected))
        );
        assert!(!message.exists());
    }
    for (contents, expected) in [
        (
            r#"{"mode":"next-monitor","ts":1}"#,
            SignalAction::NextMonitor,
        ),
        (
            r#"{"mode":"set-monitor","monitor":"DP-1","ts":1}"#,
            SignalAction::Command(Command::SetConfig(serde_json::json!({"monitor":"DP-1"}))),
        ),
        (
            r#"{"mode":"set-monitor","monitor":null,"ts":1}"#,
            SignalAction::Command(Command::SetConfig(serde_json::json!({"monitor":null}))),
        ),
    ] {
        std::fs::write(&message, contents)?;
        let (remote, _) = deliver(signal_hook::consts::SIGUSR2)?;
        assert_eq!(signal_action(remote, &message), expected, "{contents}");
        assert!(!message.exists());
    }
    for number in [signal_hook::consts::SIGTERM, signal_hook::consts::SIGINT] {
        let (quit, elapsed) = deliver(number)?;
        assert_eq!(
            signal_action(quit, &message),
            SignalAction::Command(Command::Quit)
        );
        assert!(elapsed <= Duration::from_millis(10), "{elapsed:?}");
    }
    drop(guard);
    Ok(())
}

#[test]
fn panic_hook_removes_only_an_owned_pid_file() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let owned = dir.path().join("owned.pid");
    let other = dir.path().join("other.pid");
    std::fs::write(&owned, "42\n")?;
    std::fs::write(&other, "43\n")?;
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    install_pid_panic_hook(owned.clone(), 42);
    install_pid_panic_hook(other.clone(), 42);
    let caught = std::panic::catch_unwind(|| std::panic::panic_any("test"));
    std::panic::set_hook(previous);
    assert!(caught.is_err());
    assert!(!owned.exists());
    assert!(other.exists());
    Ok(())
}

#[test]
fn rescheduling_honours_the_fallback_ceiling_and_hidden_characters() {
    let deadlines = |fallback| Deadlines {
        now: 1000.0,
        engine_wake: Some(1040.0),
        persist: None,
        fallback,
    };
    assert!((reschedule_at(true, deadlines(true)) - 1040.0).abs() < f64::EPSILON);
    assert!((reschedule_at(false, deadlines(true)) - 1500.0).abs() < f64::EPSILON);
    assert!((reschedule_at(false, deadlines(false)) - 3000.0).abs() < f64::EPSILON);
}

#[test]
fn animation_frames_do_not_rebuild_the_tray() {
    let base = serde_json::json!({
        "framePath":"a","poseLabel":"Idle","quota":{"selection":null,"pools":[],"updatedAt":1},
    });
    let mut next = base.clone();
    next["framePath"] = "b".into();
    next["quota"]["updatedAt"] = 2.into();
    assert!(!tray_changed(&base, &next));
    for (pointer, value) in [("/poseLabel", "Busy"), ("/quota/selection", "pro")] {
        let mut changed = next.clone();
        if let Some(slot) = changed.pointer_mut(pointer) {
            *slot = value.into();
        }
        assert!(tray_changed(&base, &changed), "{pointer}");
    }
}

#[test]
fn monitor_list_changes_rebuild_the_tray() {
    let with = |monitors: serde_json::Value| serde_json::json!({"framePath":"a","poseLabel":"Idle","monitors":monitors});
    let one = with(serde_json::json!([{"name":"DP-1","logicalSize":[2560,1440]}]));
    assert!(!tray_changed(&one, &one.clone()));
    let mut frame_only = one.clone();
    frame_only["framePath"] = "b".into();
    assert!(!tray_changed(&one, &frame_only));
    let two = with(serde_json::json!([
        {"name":"DP-1","logicalSize":[2560,1440]},
        {"name":"eDP-1","logicalSize":null},
    ]));
    assert!(tray_changed(&one, &two));
    assert!(tray_changed(&two, &with(serde_json::json!([]))));
    // A snapshot from before monitors existed differs from an empty list.
    assert!(tray_changed(
        &serde_json::json!({"poseLabel":"Idle"}),
        &with(serde_json::json!([]))
    ));
}

#[test]
fn hiding_or_leaving_click_mode_forgets_revealed_rings() {
    let snapshot = |visible, ctx: &str| {
        serde_json::json!({"characterVisible":visible,
            "overlayConfig":{"ctxRingDisplay":ctx,"quotaRingDisplay":"always"}})
    };
    // A click reveals the rings, which then survive ordinary updates.
    let mut revealed = sync_revealed(true, &snapshot(true, "click"));
    assert!(revealed);
    // Hide, then show again: they stay folded until the next click.
    revealed = sync_revealed(revealed, &snapshot(false, "click"));
    revealed = sync_revealed(revealed, &snapshot(true, "click"));
    assert!(!revealed);
    // Leaving click mode and returning folds them too.
    revealed = sync_revealed(true, &snapshot(true, "always"));
    revealed = sync_revealed(revealed, &snapshot(true, "click"));
    assert!(!revealed);
    let quota_only = serde_json::json!({"characterVisible":true,
        "overlayConfig":{"ctxRingDisplay":"hidden","quotaRingDisplay":"click"}});
    assert!(sync_revealed(true, &quota_only));
}

#[test]
fn edge_docking_is_reported_only_when_it_changes() {
    let mut reported = false;
    let sent: Vec<_> = [false, true, true, false, false, true]
        .into_iter()
        .filter_map(|docked| docking_change(&mut reported, docked))
        .collect();
    assert_eq!(
        sent,
        [true, false, true].map(Command::SetEdgeDocked).to_vec()
    );
}

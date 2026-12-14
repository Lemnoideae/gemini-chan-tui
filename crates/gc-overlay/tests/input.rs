//! Headless tests for the pointer state machine.
use std::time::{Duration, Instant};

use gc_overlay::{
    input::{
        Button, ButtonPress, Cursor, DragContext, Effect, FRAME_TIMEOUT, Input, Target,
        hover_cursor,
    },
    surfaces::Hits,
};
use serde_json::{Value, json};

const SPRITE: (f64, f64) = (100.0, 150.0);
const BUBBLE: (f64, f64) = (50.0, 30.0);
const TOY: (f64, f64) = (100.0, 310.0);

fn hits() -> Hits {
    Hits {
        sprite: Some((32, 86, 220, 220)),
        bubble: Some((8, 10, 268, 76)),
        toy: Some((96, 308, 92, 16)),
    }
}

fn context(margins: (i32, i32)) -> DragContext {
    DragContext {
        anchor: "bottom-right".to_owned(),
        margins,
        size: (284, 330),
        output: Some((1920, 1080)),
        visible_rect: (15, 15, 62, 62),
    }
}

fn press(input: &mut Input, target: Target, button: Button, at: (f64, f64)) -> Vec<Effect> {
    input.press(event(target, button, at, 7, (24, 24)), &json!({}), false)
}

fn event(
    target: Target,
    button: Button,
    at: (f64, f64),
    serial: u32,
    margins: (i32, i32),
) -> ButtonPress {
    ButtonPress {
        target,
        button,
        at,
        serial,
        hits: hits(),
        context: context(margins),
    }
}

fn commands(effects: &[Effect]) -> Vec<Value> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Command(command) => Some(command.clone()),
            _ => None,
        })
        .collect()
}

fn moved(effects: &[Effect]) -> Option<(i32, i32)> {
    effects.iter().find_map(|effect| match effect {
        Effect::Move { margins, .. } => Some(*margins),
        _ => None,
    })
}

#[test]
fn motion_up_to_the_threshold_is_a_tap() {
    let mut input = Input::default();
    press(&mut input, Target::Character, Button::Left, SPRITE);
    assert_eq!(input.motion((103.0, 154.0), Instant::now()), []);
    assert!(!input.is_dragging());
    assert_eq!(
        commands(&input.release(&json!({}))),
        vec![json!({"type":"action","name":"pet"})]
    );
}

#[test]
fn drag_commits_once_per_frame_and_flushes_on_release() {
    let mut input = Input::default();
    let now = Instant::now();
    press(&mut input, Target::Character, Button::Left, SPRITE);
    let first = input.motion((90.0, 140.0), now);
    assert_eq!(commands(&first), vec![json!({"type":"grab_start"})]);
    assert_eq!(moved(&first), Some((34, 34)));
    assert_eq!(input.motion((95.0, 145.0), now), []);
    assert_eq!(input.motion((98.0, 147.0), now), []);
    assert_eq!(moved(&input.frame_done(now)), Some((36, 37)));
    assert_eq!(input.motion((99.0, 149.0), now), []);
    let end = input.release(&json!({}));
    assert_eq!(moved(&end), Some((37, 38)));
    assert_eq!(
        commands(&end),
        vec![
            json!({"type":"grab_end"}),
            json!({"type":"set_config","patch":{"marginX":37,"marginY":38}}),
        ]
    );
    assert_eq!(end.last(), Some(&Effect::DragFinished(Target::Character)));
    assert_eq!(input.frame_deadline(), None);
    assert_eq!(input.frame_done(now), []);
}

#[test]
fn missing_frame_callback_is_released_by_the_timeout() {
    let mut input = Input::default();
    let now = Instant::now();
    press(&mut input, Target::Character, Button::Left, SPRITE);
    input.motion((90.0, 150.0), now);
    input.motion((80.0, 150.0), now);
    assert_eq!(input.frame_deadline(), Some(now + FRAME_TIMEOUT));
    assert_eq!(input.frame_timeout(now + Duration::from_millis(99)), []);
    assert_eq!(
        moved(&input.frame_timeout(now + FRAME_TIMEOUT)),
        Some((54, 24))
    );
}

#[test]
fn clamped_overhang_does_not_move_the_window_back() {
    let mut input = Input::default();
    let now = Instant::now();
    press(&mut input, Target::Character, Button::Left, SPRITE);
    assert_eq!(moved(&input.motion((100.0, 500.0), now)), Some((24, 0)));
    input.frame_done(now);
    // The window moved 24 px, so the offset shrinks to the clamped remainder.
    assert_eq!(moved(&input.motion((100.0, 476.0), now)), None);
    assert_eq!(moved(&input.motion((100.0, 136.0), now)), Some((24, 14)));
}

#[test]
fn ring_drag_persists_its_own_position_and_cancel_keeps_it() {
    for (target, key) in [(Target::Context, "ctxPos"), (Target::Quota, "quotaPos")] {
        let mut input = Input::default();
        press(&mut input, target, Button::Left, (46.0, 46.0));
        let start = input.motion((36.0, 46.0), Instant::now());
        assert_eq!(commands(&start), [] as [Value; 0]);
        let end = input.cancel();
        assert_eq!(
            commands(&end),
            vec![json!({"type":"set_config","patch":{key:{"marginX":34,"marginY":24}}})]
        );
    }
}

#[test]
fn press_over_an_open_menu_only_dismisses_it() {
    let mut input = Input::default();
    let press = event(Target::Character, Button::Left, SPRITE, 1, (24, 24));
    let effects = input.press(press, &json!({}), true);
    assert_eq!(effects, vec![Effect::DismissMenus]);
    assert_eq!(input.release(&json!({})), []);
}

#[test]
fn taps_depend_on_the_hit_box() {
    let click = json!({"ctxRingDisplay":"click"});
    for (at, expected) in [
        (BUBBLE, vec![json!({"type":"pop_bubble"})]),
        (TOY, vec![json!({"type":"action","name":"play_toy"})]),
        (SPRITE, vec![json!({"type":"action","name":"pet"})]),
        ((2.0, 320.0), vec![]),
    ] {
        let mut input = Input::default();
        press(&mut input, Target::Character, Button::Left, at);
        let effects = input.release(&click);
        assert_eq!(commands(&effects), expected);
        assert_eq!(effects.contains(&Effect::ToggleRingReveal), at == SPRITE);
    }
    for target in [Target::Context, Target::Quota] {
        let mut input = Input::default();
        press(&mut input, target, Button::Left, (46.0, 46.0));
        assert_eq!(input.release(&click), vec![Effect::ToggleCard(target)]);
    }
}

#[test]
fn middle_and_right_clicks() {
    let mut input = Input::default();
    for (target, at, config, expected) in [
        (
            Target::Character,
            BUBBLE,
            json!({"showBubble":true}),
            json!({"type":"set_config","patch":{"showBubble":false}}),
        ),
        (
            Target::Character,
            SPRITE,
            json!({}),
            json!({"type":"action","name":"feed"}),
        ),
        (
            Target::Quota,
            (46.0, 46.0),
            json!({}),
            json!({"type":"action","name":"refresh_quota"}),
        ),
        (
            Target::Context,
            (46.0, 46.0),
            json!({"ctxReadout":"tokens"}),
            json!({"type":"set_config","patch":{"ctxReadout":"percent"}}),
        ),
    ] {
        let press = event(target, Button::Middle, at, 1, (0, 0));
        let effects = input.press(press, &config, false);
        assert_eq!(effects.first(), Some(&Effect::DismissMenus));
        assert_eq!(commands(&effects), vec![expected]);
    }
    assert_eq!(
        press(&mut input, Target::Quota, Button::Right, (10.4, 20.6)),
        vec![Effect::OpenMenu {
            target: Target::Quota,
            at: (10, 21),
            serial: 7
        }]
    );
}

#[test]
fn wheel_resizes_within_limits_and_cycles_quota() {
    let mut input = Input::default();
    let scroll = |input: &mut Input, target, at, value, distance, size: i32| {
        commands(&input.scroll(target, at, &hits(), value, distance, &json!({"size":size})))
    };
    let patch = |size: i32| json!({"type":"set_config","patch":{"size":size}});
    let character = Target::Character;
    assert_eq!(
        scroll(&mut input, character, SPRITE, -120, 0.0, 220),
        [patch(240)]
    );
    assert_eq!(
        scroll(&mut input, character, SPRITE, 120, 0.0, 130),
        [patch(120)]
    );
    assert_eq!(
        scroll(&mut input, character, SPRITE, -120, 0.0, 480),
        [] as [Value; 0]
    );
    assert_eq!(
        scroll(&mut input, character, BUBBLE, -120, 0.0, 220),
        [] as [Value; 0]
    );
    assert_eq!(
        scroll(&mut input, character, SPRITE, 0, 7.0, 220),
        [] as [Value; 0]
    );
    assert_eq!(
        scroll(&mut input, character, SPRITE, 0, 8.0, 220),
        [patch(200)]
    );
    assert_eq!(
        scroll(&mut input, Target::Quota, (1.0, 1.0), -120, 0.0, 220),
        [json!({"type":"cycle_quota_pool","delta":-1})]
    );
    assert_eq!(
        scroll(&mut input, Target::Context, (1.0, 1.0), 120, 0.0, 220),
        [] as [Value; 0]
    );
}

#[test]
fn hover_cursor_marks_draggable_and_clickable_areas() {
    let hits = hits();
    assert_eq!(hover_cursor(Target::Character, &hits, SPRITE), Cursor::Grab);
    assert_eq!(
        hover_cursor(Target::Character, &hits, BUBBLE),
        Cursor::Pointer
    );
    assert_eq!(
        hover_cursor(Target::Character, &hits, (0.0, 0.0)),
        Cursor::Default
    );
    assert_eq!(
        hover_cursor(Target::Context, &hits, (1.0, 1.0)),
        Cursor::Pointer
    );
}

#[test]
fn an_open_menu_suppresses_ring_taps_and_yields_to_another_window() {
    let config = json!({});
    let right = |input: &mut Input, target, menu_open| {
        input.press(
            ButtonPress {
                target,
                button: Button::Right,
                at: (10.0, 10.0),
                serial: 1,
                hits: hits(),
                context: context((24, 24)),
            },
            &config,
            menu_open,
        )
    };
    // The previous menu is dismissed before the other window's menu opens.
    let effects = right(&mut Input::default(), Target::Quota, true);
    assert!(matches!(
        effects.as_slice(),
        [
            Effect::DismissMenus,
            Effect::OpenMenu {
                target: Target::Quota,
                ..
            }
        ]
    ));
    for target in [Target::Context, Target::Quota] {
        let mut input = Input::default();
        let pressed = input.press(
            ButtonPress {
                target,
                button: Button::Left,
                at: (40.0, 40.0),
                serial: 2,
                hits: hits(),
                context: context((24, 24)),
            },
            &config,
            true,
        );
        assert!(matches!(pressed.as_slice(), [Effect::DismissMenus]));
        assert!(input.release(&config).is_empty(), "{target:?}");
    }
}

//! Differential checks of zones, gestures and the wheel gate against `src/tui.mjs`.

use gc_tui::{
    gesture::{DragSpan, GestureEffect, MouseGestureController, WheelGate, resolve_mouse_zone},
    input::{MouseButton, MouseEventKind, MouseInputEvent},
    render::chrome::compute_layout,
};
use serde_json::{Value, json};

fn vectors() -> Value {
    serde_json::from_str(include_str!("vectors/gesture.json")).unwrap_or_default()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn int(value: &Value) -> i32 {
    value
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .unwrap_or_default()
}

fn button(value: &Value) -> MouseButton {
    match value.as_str() {
        Some("middle") => MouseButton::Middle,
        Some("right") => MouseButton::Right,
        Some("wheel_up") => MouseButton::WheelUp,
        Some("wheel_down") => MouseButton::WheelDown,
        _ => MouseButton::Left,
    }
}

fn event(value: &Value) -> MouseInputEvent {
    MouseInputEvent {
        button: button(&value["button"]),
        kind: match value["kind"].as_str() {
            Some("press") => MouseEventKind::Press,
            Some("release") => MouseEventKind::Release,
            Some("drag") => MouseEventKind::Drag,
            _ => MouseEventKind::Wheel,
        },
        col: usize::try_from(int(&value["col"])).unwrap_or_default(),
        row: usize::try_from(int(&value["row"])).unwrap_or_default(),
        shift: false,
        alt: false,
        ctrl: false,
    }
}

fn span(kind: &str, s: DragSpan) -> Value {
    json!({"type": kind, "startCol": s.start_col, "startRow": s.start_row,
        "endCol": s.end_col, "endRow": s.end_row})
}

/// The expected output of an event, in the upstream shape.
fn effect(effect: &GestureEffect, source: &Value) -> Value {
    match effect {
        GestureEffect::GrabStart { col, row } => {
            json!({"type":"grab_start","col":col,"row":row})
        }
        GestureEffect::GrabMove { col, row } => json!({"type":"grab_move","col":col,"row":row}),
        GestureEffect::GrabEnd { at: None } => json!({"type":"grab_end"}),
        GestureEffect::GrabEnd {
            at: Some((col, row)),
        } => json!({"type":"grab_end","col":col,"row":row}),
        GestureEffect::SelectStart(s) => span("select_start", *s),
        GestureEffect::SelectMove(s) => span("select_move", *s),
        GestureEffect::SelectEnd(s) => span("select_end", *s),
        GestureEffect::SelectCancel => json!({"type":"select_cancel"}),
        GestureEffect::Click(click) => {
            assert_eq!(click.kind, MouseEventKind::Press);
            let mut echoed = source.clone();
            echoed["kind"] = json!("press");
            assert_eq!(*click, event(&echoed));
            json!({"type":"click","event":echoed})
        }
        GestureEffect::Passthrough(passed) => {
            assert_eq!(*passed, event(source));
            json!({"type":"passthrough","event":source})
        }
    }
}

#[test]
fn zones_match() {
    let data = vectors();
    assert_ne!(list(&data["zones"]), [] as [Value; 0]);
    for case in list(&data["zones"]) {
        let mut layout = compute_layout(int(&case["cols"]), int(&case["rows"]));
        // Upstream has three metric lines; from 20 rows the API estimate takes a fourth.
        if layout.metrics_count == 4 {
            layout.metrics_count = 3;
            layout.bottom_used -= 1;
            layout.sprite_rows += 1;
        }
        for (row, expected) in (0..).zip(list(&case["zones"])) {
            assert_eq!(
                Some(resolve_mouse_zone(row, &layout).as_str()),
                expected.as_str(),
                "row {row} of {case}"
            );
        }
    }
}

#[test]
fn gestures_match() {
    let data = vectors();
    assert_ne!(list(&data["scripts"]), [] as [Value; 0]);
    for (index, script) in list(&data["scripts"]).iter().enumerate() {
        let layout = compute_layout(int(&script["cols"]), int(&script["rows"]));
        let mut controller = MouseGestureController::new();
        for (step, expected) in list(&script["steps"]).iter().enumerate() {
            let source = &expected["event"];
            let effects = if source.is_null() {
                controller.reset()
            } else {
                controller.handle_event(&event(source), &layout)
            };
            let actual: Vec<_> = effects.iter().map(|e| effect(e, source)).collect();
            assert_eq!(
                Value::from(actual),
                expected["out"],
                "script {index} step {step}"
            );
            assert_eq!(Some(controller.phase()), expected["phase"].as_str());
        }
    }
}

#[test]
fn wheel_gate_matches() {
    let data = vectors();
    assert_ne!(list(&data["wheel"]), [] as [Value; 0]);
    for script in list(&data["wheel"]) {
        let mut gate = WheelGate::default();
        for step in list(script) {
            let accepted = gate.accept(
                step["target"].as_str().unwrap_or_default(),
                button(&step["button"]),
                step["now"].as_f64().unwrap_or_default(),
            );
            assert_eq!(Some(accepted), step["out"].as_bool(), "{step}");
        }
    }
}

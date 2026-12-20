//! `input.mjs` parity.
mod common;

use common::{int, list, string};
use gc_tui::{
    input::{
        KittyErrorEvent, MouseButton, MouseEventKind, MouseInputEvent, TerminalInputParser,
        TextEditEvent, TuiAction, parse_key_input, parse_picker_input, parse_terminal_input,
    },
    pose_picker::{Direction, InsertPosition, PosePickerEvent, PosePickerMode},
};
use serde_json::{Value, json};

/// Action names as upstream recorded them: it binds nothing to the API estimate keys.
fn actions(values: &[TuiAction]) -> Value {
    json!(
        values
            .iter()
            .filter(|a| !matches!(
                a,
                TuiAction::CycleApiPeriod | TuiAction::CycleApiProvider | TuiAction::CycleCharacter
            ))
            .map(|a| a.as_str())
            .collect::<Vec<_>>()
    )
}

fn mouse(events: &[MouseInputEvent]) -> Value {
    events
        .iter()
        .map(|event| {
            let button = match event.button {
                MouseButton::Left => "left",
                MouseButton::Middle => "middle",
                MouseButton::Right => "right",
                MouseButton::WheelUp => "wheel_up",
                MouseButton::WheelDown => "wheel_down",
            };
            let kind = match event.kind {
                MouseEventKind::Press => "press",
                MouseEventKind::Release => "release",
                MouseEventKind::Drag => "drag",
                MouseEventKind::Wheel => "wheel",
            };
            json!({
                "type": "mouse", "button": button, "kind": kind,
                "col": event.col, "row": event.row,
                "shift": event.shift, "alt": event.alt, "ctrl": event.ctrl,
            })
        })
        .collect()
}

fn errors(events: &[KittyErrorEvent]) -> Value {
    events
        .iter()
        .map(|e| json!({"imageId": e.image_id, "message": e.message}))
        .collect()
}

fn text(events: &[TextEditEvent]) -> Value {
    events
        .iter()
        .map(|event| match event {
            TextEditEvent::Cancel => json!({"type": "cancel"}),
            TextEditEvent::Quit => json!({"type": "quit"}),
            TextEditEvent::Confirm => json!({"type": "confirm"}),
            TextEditEvent::Backspace => json!({"type": "backspace"}),
            TextEditEvent::Clear => json!({"type": "clear"}),
            TextEditEvent::Insert(text) => json!({"type": "insert", "text": text}),
        })
        .collect()
}

fn direction(direction: Direction) -> &'static str {
    match direction {
        Direction::Up => "up",
        Direction::Down => "down",
        Direction::Left => "left",
        Direction::Right => "right",
    }
}

fn picker(events: &[PosePickerEvent]) -> Value {
    use PosePickerEvent as E;
    events
        .iter()
        .map(|event| match event {
            E::Quit => json!({"type": "quit"}),
            E::Escape => json!({"type": "escape"}),
            E::Confirm => json!({"type": "confirm"}),
            E::SelectIndex { index, confirm } => {
                json!({"type": "select_index", "index": index, "confirm": confirm})
            }
            E::Move(d) => json!({"type": "move", "dir": direction(*d)}),
            E::Cursor(d) => json!({"type": "cursor", "dir": direction(*d)}),
            E::Page(d) => json!({"type": "page", "dir": direction(*d)}),
            E::Jump(d) => {
                let target = if *d == Direction::Up { "top" } else { "bottom" };
                json!({"type": "jump", "target": target})
            }
            E::EnterInsert(position) => {
                let position = match position {
                    InsertPosition::Before => "before",
                    InsertPosition::After => "after",
                    InsertPosition::Start => "start",
                    InsertPosition::End => "end",
                };
                json!({"type": "enter_insert", "position": position})
            }
            E::ToggleOneShotMode => json!({"type": "toggle_oneshot_mode"}),
            E::ClearQuery => json!({"type": "clear_query"}),
            E::Backspace => json!({"type": "backspace"}),
            E::Delete => json!({"type": "delete"}),
            E::Insert(text) => json!({"type": "insert", "text": text}),
        })
        .collect()
}

fn bytes(value: &Value) -> anyhow::Result<Vec<u8>> {
    value.as_array().into_iter().flatten().map(int).collect()
}

fn mode(name: &str) -> PosePickerMode {
    if name == "insert" {
        PosePickerMode::Insert
    } else {
        PosePickerMode::Normal
    }
}

#[test]
fn streams_should_match_node() -> anyhow::Result<()> {
    let vectors: Value = serde_json::from_str(include_str!("vectors/input.json"))?;
    for stream in list(&vectors, "streams")? {
        let name = string(&stream["mode"])?;
        let mut parser = TerminalInputParser::new();
        for (chunk, expected) in list(stream, "chunks")?.iter().zip(list(stream, "out")?) {
            let chunk = bytes(chunk)?;
            let mut actual = match name {
                "key" => {
                    let batch = parser.feed(&chunk);
                    json!({
                        "actions": actions(&batch.actions),
                        "mouseEvents": mouse(&batch.mouse_events),
                        "kittyErrors": errors(&batch.kitty_errors),
                    })
                }
                "text" => {
                    let batch = parser.feed_text(&chunk);
                    json!({
                        "textEvents": text(&batch.text_events),
                        "kittyErrors": errors(&batch.kitty_errors),
                    })
                }
                _ => {
                    let batch = parser.feed_picker(&chunk, mode(name));
                    json!({
                        "pickerEvents": picker(&batch.picker_events),
                        "mouseEvents": mouse(&batch.mouse_events),
                        "kittyErrors": errors(&batch.kitty_errors),
                    })
                }
            };
            actual["pending"] = json!(parser.pending_len());
            assert_eq!(&actual, expected, "{name} {}", stream["chunks"]);
        }
    }
    for case in list(&vectors, "oneShots")? {
        let input = bytes(&case["bytes"])?;
        let terminal = parse_terminal_input(&input);
        assert_eq!(
            json!({
                "actions": actions(&terminal.actions),
                "mouseEvents": mouse(&terminal.mouse_events),
                "kittyErrors": errors(&terminal.kitty_errors),
            }),
            case["terminal"],
            "{input:?}"
        );
        assert_eq!(actions(&parse_key_input(&input)), case["keys"], "{input:?}");
        for name in ["normal", "insert"] {
            let batch = parse_picker_input(&input, mode(name));
            assert_eq!(
                json!({
                    "pickerEvents": picker(&batch.picker_events),
                    "mouseEvents": mouse(&batch.mouse_events),
                    "kittyErrors": errors(&batch.kitty_errors),
                }),
                case[name],
                "{name} {input:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn visibility_shortcuts_should_not_interfere_with_picker_navigation() {
    assert_eq!(
        parse_key_input(b"hH"),
        [TuiAction::ToggleVisibility, TuiAction::ToggleVisibility]
    );
    let batch = TerminalInputParser::new().feed_picker(b"h", PosePickerMode::Normal);
    assert_eq!(
        batch.picker_events,
        [PosePickerEvent::Move(Direction::Left)]
    );
}

#[test]
fn api_estimate_keys_should_be_bound_and_r_left_free() {
    use TuiAction::{CycleApiPeriod, CycleApiProvider};
    assert_eq!(
        parse_key_input(b"vVkKrR"),
        [
            CycleApiPeriod,
            CycleApiPeriod,
            CycleApiProvider,
            CycleApiProvider
        ]
    );
    let batch = TerminalInputParser::new().feed_picker(b"k", PosePickerMode::Normal);
    assert_eq!(batch.picker_events, [PosePickerEvent::Move(Direction::Up)]);
}

#[test]
fn character_key_should_be_bound() {
    assert_eq!(
        parse_key_input(b"cCrR"),
        [TuiAction::CycleCharacter, TuiAction::CycleCharacter]
    );
}

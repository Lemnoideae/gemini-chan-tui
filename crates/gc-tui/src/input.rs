//! Terminal input decoding (`src/input.mjs`).

use crate::pose_picker::{Direction, InsertPosition, PosePickerEvent, PosePickerMode};

const MAX_PENDING_UNITS: usize = 4096;
const MAX_PENDING_CSI_UNITS: usize = 256;

/// Declares [`TuiAction`] together with its JavaScript action names.
macro_rules! actions {
    ($($(#[$doc:meta])* $variant:ident => $name:literal,)*) => {
        /// A semantic action bound to a key.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum TuiAction {
            $($(#[$doc])* $variant,)*
        }

        impl TuiAction {
            /// The action name used by the engine and the JavaScript frontend.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)*
                }
            }
        }
    };
}

actions! {
    /// Hide or show the companion.
    ToggleVisibility => "toggle_visibility",
    /// Pet.
    Pet => "pet",
    /// Poke.
    Poke => "poke",
    /// Feed.
    Feed => "feed",
    /// Open the pose picker.
    OpenPosePicker => "open_pose_picker",
    /// Pin the next pose.
    PinNext => "pin_next",
    /// Pin the previous pose.
    PinPrev => "pin_prev",
    /// Automatic poses.
    Auto => "auto",
    /// Edit the player name.
    EditName => "edit_name",
    /// Next skin.
    CycleSkin => "cycle_skin",
    /// Next language.
    CycleLanguage => "cycle_language",
    /// Next scale.
    CycleScale => "cycle_scale",
    /// Toggle mouse capture.
    ToggleMouse => "toggle_mouse",
    /// Fit the pane.
    SetScaleAuto => "set_scale_auto",
    /// Scale 1x.
    SetScale1x => "set_scale_1x",
    /// Scale 2x.
    SetScale2x => "set_scale_2x",
    /// Scale 3x.
    SetScale3x => "set_scale_3x",
    /// Scale 4x.
    SetScale4x => "set_scale_4x",
    /// Scale 5x.
    SetScale5x => "set_scale_5x",
    /// Scale 6x.
    SetScale6x => "set_scale_6x",
    /// Toggle speech bubbles.
    ToggleBubbles => "toggle_bubbles",
    /// Next character mode: auto, Gemini-chan, Claude-chan.
    CycleCharacter => "cycle_character",
    /// Next quota pool.
    CycleQuotaPool => "cycle_quota_pool",
    /// Refresh the quota.
    RefreshQuota => "refresh_quota",
    /// Switch the API estimate period.
    CycleApiPeriod => "cycle_api_period",
    /// Next API estimate provider.
    CycleApiProvider => "cycle_api_provider",
    /// Next toy.
    CycleToy => "cycle_toy",
    /// Play with the toy.
    PlayToy => "play_toy",
    /// Toggle help.
    ToggleHelp => "toggle_help",
    /// Quit.
    Quit => "quit",
    /// Switch the renderer (Alt+A).
    ToggleRenderer => "toggle_renderer",
    /// Larger sprite (mouse wheel only).
    ScaleUp => "scale_up",
    /// Smaller sprite (mouse wheel only).
    ScaleDown => "scale_down",
}

const fn single_key(ch: char) -> Option<TuiAction> {
    use TuiAction as A;
    Some(match ch {
        'h' | 'H' => A::ToggleVisibility,
        'p' | 'P' | ' ' => A::Pet,
        't' | 'T' => A::Poke,
        'f' | 'F' => A::Feed,
        'm' | 'M' => A::OpenPosePicker,
        ']' => A::PinNext,
        '[' => A::PinPrev,
        'a' | 'A' => A::Auto,
        'n' | 'N' => A::EditName,
        'o' | 'O' => A::CycleSkin,
        'l' | 'L' => A::CycleLanguage,
        's' | 'S' => A::CycleScale,
        'x' | 'X' => A::ToggleMouse,
        '0' => A::SetScaleAuto,
        '1' => A::SetScale1x,
        '2' => A::SetScale2x,
        '3' => A::SetScale3x,
        '4' => A::SetScale4x,
        '5' => A::SetScale5x,
        '6' => A::SetScale6x,
        'b' | 'B' => A::ToggleBubbles,
        'u' | 'U' => A::CycleQuotaPool,
        'g' | 'G' => A::RefreshQuota,
        'v' | 'V' => A::CycleApiPeriod,
        'k' | 'K' => A::CycleApiProvider,
        'w' | 'W' => A::CycleToy,
        'c' | 'C' => A::CycleCharacter,
        'e' | 'E' => A::PlayToy,
        '?' => A::ToggleHelp,
        'q' | 'Q' | '\x03' => A::Quit,
        _ => return None,
    })
}

/// A mouse button or wheel direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    /// Left.
    Left,
    /// Middle.
    Middle,
    /// Right.
    Right,
    /// Wheel up.
    WheelUp,
    /// Wheel down.
    WheelDown,
}

/// What the mouse did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseEventKind {
    /// Button down.
    Press,
    /// Button up.
    Release,
    /// Motion with a button held.
    Drag,
    /// Wheel step.
    Wheel,
}

/// An SGR mouse report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseInputEvent {
    /// Button.
    pub button: MouseButton,
    /// Kind.
    pub kind: MouseEventKind,
    /// 1-based column.
    pub col: usize,
    /// 1-based row.
    pub row: usize,
    /// Shift held.
    pub shift: bool,
    /// Alt held.
    pub alt: bool,
    /// Ctrl held.
    pub ctrl: bool,
}

/// An error reply of the Kitty graphics protocol.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KittyErrorEvent {
    /// Image id, if reported.
    pub image_id: Option<u64>,
    /// Error text.
    pub message: String,
}

/// Cell size in pixels reported by a `CSI 16 t` reply (`ESC [ 6 ; <h> ; <w> t`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellSizeEvent {
    /// Cell width in pixels.
    pub width_px: u32,
    /// Cell height in pixels.
    pub height_px: u32,
}

/// An event of the line editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextEditEvent {
    /// Escape.
    Cancel,
    /// Ctrl-C.
    Quit,
    /// Enter.
    Confirm,
    /// Backspace or delete.
    Backspace,
    /// Ctrl-U.
    Clear,
    /// Typed text.
    Insert(String),
}

/// Result of parsing in command mode.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalInputBatch {
    /// Key actions.
    pub actions: Vec<TuiAction>,
    /// Mouse reports.
    pub mouse_events: Vec<MouseInputEvent>,
    /// Graphics errors.
    pub kitty_errors: Vec<KittyErrorEvent>,
    /// Cell size replies.
    pub cell_sizes: Vec<CellSizeEvent>,
}

/// Result of parsing in text editing mode.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextInputBatch {
    /// Editor events.
    pub text_events: Vec<TextEditEvent>,
    /// Graphics errors.
    pub kitty_errors: Vec<KittyErrorEvent>,
    /// Cell size replies.
    pub cell_sizes: Vec<CellSizeEvent>,
}

/// Result of parsing while the pose picker is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PickerInputBatch {
    /// Picker events.
    pub picker_events: Vec<PosePickerEvent>,
    /// Mouse reports.
    pub mouse_events: Vec<MouseInputEvent>,
    /// Graphics errors.
    pub kitty_errors: Vec<KittyErrorEvent>,
    /// Cell size replies.
    pub cell_sizes: Vec<CellSizeEvent>,
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Length of the leading run of bytes accepted by `accept`.
fn run(bytes: &[u8], accept: impl Fn(u8) -> bool) -> usize {
    bytes.iter().take_while(|&&b| accept(b)).count()
}

/// Outcome of looking for a structured escape sequence.
enum Escape {
    /// Consume this many bytes.
    Consumed(usize),
    /// The sequence is incomplete; keep the rest for the next chunk.
    Pending,
}

#[derive(Default)]
struct Sinks {
    kitty_errors: Vec<KittyErrorEvent>,
    mouse_events: Vec<MouseInputEvent>,
    cell_sizes: Vec<CellSizeEvent>,
}

/// End of the first `ESC \` or `BEL` terminator.
fn string_terminator_end(rest: &str) -> Option<usize> {
    let bel = rest.find('\x07').map(|at| (at, at + 1));
    let st = rest.find("\x1b\\").map(|at| (at, at + 2));
    bel.into_iter().chain(st).min().map(|(_, end)| end)
}

/// A complete Kitty graphics reply: its length and the error it carries.
fn kitty_status(rest: &str) -> Option<(usize, Option<KittyErrorEvent>)> {
    let body = rest.strip_prefix("\x1b_G")?;
    let meta_end = body.find([';', '\x1b', '\x07'])?;
    let tail = body[meta_end..].strip_prefix(';')?;
    let message_end = tail.find(['\x1b', '\x07'])?;
    let after = &tail[message_end..];
    let terminator = if after.starts_with('\x07') {
        1
    } else if after.starts_with("\x1b\\") {
        2
    } else {
        return None;
    };
    let image_id = body[..meta_end]
        .split(',')
        .filter_map(|part| part.strip_prefix("i="))
        .find(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        .map(|id| id.parse().unwrap_or(u64::MAX));
    let message = &tail[..message_end];
    let error = (!message.is_empty() && message != "OK").then(|| KittyErrorEvent {
        image_id,
        message: message.to_owned(),
    });
    let length = "\x1b_G".len() + meta_end + 1 + message_end + terminator;
    Some((length, error))
}

/// A decimal number and its length; only the low 64 bits of huge values matter.
fn number(bytes: &[u8]) -> Option<(u64, usize)> {
    let length = run(bytes, |b| b.is_ascii_digit());
    let value = bytes[..length].iter().fold(0_u64, |value, b| {
        value.wrapping_mul(10).wrapping_add(u64::from(b - b'0'))
    });
    (length > 0).then_some((value, length))
}

/// An SGR mouse report: its length and the event, if it is one we use.
fn sgr_mouse(rest: &str) -> Option<(usize, Option<MouseInputEvent>)> {
    let bytes = rest.as_bytes();
    if !rest.starts_with("\x1b[<") {
        return None;
    }
    let mut at = 3;
    let mut values = [0_u64; 3];
    for (index, value) in values.iter_mut().enumerate() {
        if index > 0 {
            if bytes.get(at) != Some(&b';') {
                return None;
            }
            at += 1;
        }
        let (parsed, length) = number(&bytes[at..])?;
        *value = parsed;
        at += length;
    }
    let pressed = match bytes.get(at)? {
        b'M' => true,
        b'm' => false,
        _ => return None,
    };
    let [code, col, row] = values;
    let plain = match code & 3 {
        0 => Some(MouseButton::Left),
        1 => Some(MouseButton::Middle),
        2 => Some(MouseButton::Right),
        _ => None,
    };
    let button = if code & 32 != 0 {
        plain
            .filter(|_| pressed && code & 64 == 0)
            .map(|button| (button, MouseEventKind::Drag))
    } else if code & 64 != 0 {
        match code & 3 {
            0 => Some(MouseButton::WheelUp),
            1 => Some(MouseButton::WheelDown),
            _ => None,
        }
        .filter(|_| pressed)
        .map(|button| (button, MouseEventKind::Wheel))
    } else {
        let kind = if pressed {
            MouseEventKind::Press
        } else {
            MouseEventKind::Release
        };
        plain.map(|button| (button, kind))
    };
    let cell = |value: u64| usize::try_from(value).unwrap_or(usize::MAX);
    let event = button.map(|(button, kind)| MouseInputEvent {
        button,
        kind,
        col: cell(col),
        row: cell(row),
        shift: code & 4 != 0,
        alt: code & 8 != 0,
        ctrl: code & 16 != 0,
    });
    Some((at + 1, event))
}

/// A `CSI 16 t` reply `ESC [ 6 ; <height> ; <width> t`: its length and the event, if both
/// sizes are positive and fit `u32`.
fn csi_cell_size(rest: &str) -> Option<(usize, Option<CellSizeEvent>)> {
    let bytes = rest.as_bytes();
    let mut at = "\x1b[6;".len();
    if !rest.starts_with("\x1b[6;") {
        return None;
    }
    let (height, length) = number(&bytes[at..])?;
    at += length;
    if bytes.get(at) != Some(&b';') {
        return None;
    }
    at += 1;
    let (width, length) = number(&bytes[at..])?;
    at += length;
    if bytes.get(at) != Some(&b't') {
        return None;
    }
    let event = u32::try_from(width)
        .ok()
        .zip(u32::try_from(height).ok())
        .filter(|&(width_px, height_px)| width_px > 0 && height_px > 0)
        .map(|(width_px, height_px)| CellSizeEvent {
            width_px,
            height_px,
        });
    Some((at + 1, event))
}

/// Length of a complete CSI sequence.
fn csi_len(rest: &str) -> Option<usize> {
    let body = rest.strip_prefix("\x1b[")?.as_bytes();
    let params = run(body, |b| (b'0'..=b'?').contains(&b));
    let end = params + run(&body[params..], |b| (b' '..=b'/').contains(&b));
    body.get(end)
        .is_some_and(|b| (b'@'..=b'~').contains(b))
        .then_some(end + 3)
}

/// Consume an APC, OSC, CSI or SS3 sequence, collecting errors and mouse reports.
///
/// Returns `None` if `rest` starts none of these.
fn structured_escape(rest: &str, allow_pending: bool, sinks: &mut Sinks) -> Option<Escape> {
    let string_command = rest.starts_with("\x1b_") || rest.starts_with("\x1b]");
    if string_command {
        if let Some((length, error)) = kitty_status(rest) {
            sinks.kitty_errors.extend(error);
            return Some(Escape::Consumed(length));
        }
        return Some(match string_terminator_end(&rest[2..]) {
            Some(end) => Escape::Consumed(end + 2),
            None if allow_pending && utf16_len(rest) < MAX_PENDING_UNITS => Escape::Pending,
            None => Escape::Consumed(rest.len()),
        });
    }
    if let Some(body) = rest.strip_prefix("\x1b[") {
        if let Some((length, event)) = sgr_mouse(rest) {
            sinks.mouse_events.extend(event);
            return Some(Escape::Consumed(length));
        }
        if let Some((length, event)) = csi_cell_size(rest) {
            sinks.cell_sizes.extend(event);
            return Some(Escape::Consumed(length));
        }
        if let Some(length) = csi_len(rest) {
            return Some(Escape::Consumed(length));
        }
        let incomplete = body.bytes().all(|b| (b' '..=b'?').contains(&b));
        return Some(
            if allow_pending && incomplete && utf16_len(rest) < MAX_PENDING_CSI_UNITS {
                Escape::Pending
            } else {
                Escape::Consumed(2)
            },
        );
    }
    let body = rest.strip_prefix("\x1bO")?;
    Some(
        if body
            .bytes()
            .next()
            .is_some_and(|b| (b'@'..=b'~').contains(&b))
        {
            Escape::Consumed(3)
        } else if allow_pending && body.is_empty() {
            Escape::Pending
        } else {
            Escape::Consumed(2)
        },
    )
}

/// Length of a Kitty CSI-u Alt+A report.
fn kitty_alt_a(rest: &str) -> Option<usize> {
    let body = rest.strip_prefix("\x1b[")?;
    let body = body
        .strip_prefix("97;")
        .or_else(|| body.strip_prefix("65;"))?;
    let body = body.strip_prefix('3').or_else(|| body.strip_prefix("11"))?;
    let body = body
        .strip_prefix(";97")
        .or_else(|| body.strip_prefix(";65"))
        .unwrap_or(body);
    body.strip_prefix('u').map(|tail| rest.len() - tail.len())
}

fn is_alt_a(rest: &str) -> bool {
    rest.starts_with("\x1ba") || rest.starts_with("\x1bA")
}

type Parsed<T> = (T, String);

fn parse_command(input: &str, allow_pending: bool) -> Parsed<TerminalInputBatch> {
    let mut actions = Vec::new();
    let mut sinks = Sinks::default();
    let mut pending = String::new();
    let mut rest = input;
    while let Some(ch) = rest.chars().next() {
        if is_alt_a(rest) {
            actions.push(TuiAction::ToggleRenderer);
            rest = &rest[2..];
            continue;
        }
        if let Some(length) = kitty_alt_a(rest) {
            actions.push(TuiAction::ToggleRenderer);
            rest = &rest[length..];
            continue;
        }
        match structured_escape(rest, allow_pending, &mut sinks) {
            Some(Escape::Consumed(length)) => {
                rest = &rest[length..];
                continue;
            }
            Some(Escape::Pending) => {
                rest.clone_into(&mut pending);
                break;
            }
            None => {}
        }
        if ch == '\x1b' {
            if allow_pending && rest.len() == 1 {
                rest.clone_into(&mut pending);
                break;
            }
            // A bare escape or an unknown two-character sequence.
            let next = rest[1..].chars().next().filter(|&next| next != '\x1b');
            rest = &rest[1 + next.map_or(0, char::len_utf8)..];
            continue;
        }
        actions.extend(single_key(ch));
        rest = &rest[ch.len_utf8()..];
    }
    let batch = TerminalInputBatch {
        actions,
        mouse_events: sinks.mouse_events,
        kitty_errors: sinks.kitty_errors,
        cell_sizes: sinks.cell_sizes,
    };
    (batch, pending)
}

/// Split off the leading printable text.
fn printable(rest: &str) -> (&str, &str) {
    let end = rest
        .find(|c: char| c < ' ' || c == '\x7f')
        .unwrap_or(rest.len());
    rest.split_at(end)
}

fn parse_text(input: &str, allow_pending: bool) -> Parsed<TextInputBatch> {
    let mut text_events = Vec::new();
    let mut sinks = Sinks::default();
    let mut pending = String::new();
    let mut rest = input;
    while let Some(ch) = rest.chars().next() {
        let mut length = ch.len_utf8();
        match ch {
            '\x1b' => match structured_escape(rest, allow_pending, &mut sinks) {
                Some(Escape::Consumed(consumed)) => length = consumed,
                Some(Escape::Pending) => {
                    rest.clone_into(&mut pending);
                    break;
                }
                None => text_events.push(TextEditEvent::Cancel),
            },
            '\x03' => text_events.push(TextEditEvent::Quit),
            '\r' | '\n' => {
                text_events.push(TextEditEvent::Confirm);
                if rest.starts_with("\r\n") {
                    length = 2;
                }
            }
            '\x7f' | '\x08' => text_events.push(TextEditEvent::Backspace),
            '\x15' => text_events.push(TextEditEvent::Clear),
            _ if ch < ' ' => {}
            _ => {
                let (text, _) = printable(rest);
                text_events.push(TextEditEvent::Insert(text.to_owned()));
                length = text.len();
            }
        }
        rest = &rest[length..];
    }
    let batch = TextInputBatch {
        text_events,
        kitty_errors: sinks.kitty_errors,
        cell_sizes: sinks.cell_sizes,
    };
    (batch, pending)
}

/// Arrow, navigation and CSI-u keys of the picker: the length and the event.
fn picker_key(rest: &str, mode: PosePickerMode) -> Option<(usize, Option<PosePickerEvent>)> {
    use PosePickerEvent as E;
    let body = rest.strip_prefix('\x1b')?;
    let normal = mode == PosePickerMode::Normal;
    let consumed = |tail: &str| rest.len() - tail.len();

    let arrow = body
        .strip_prefix('[')
        .map(|tail| {
            tail.strip_prefix("1;")
                .and_then(|params| {
                    let length = run(params.as_bytes(), |b| b.is_ascii_digit() || b == b':');
                    (length > 0).then(|| &params[length..])
                })
                .unwrap_or(tail)
        })
        .or_else(|| body.strip_prefix('O'));
    if let Some(tail) = arrow {
        let direction = match tail.bytes().next() {
            Some(b'A') => Some(Direction::Up),
            Some(b'B') => Some(Direction::Down),
            Some(b'C') => Some(Direction::Right),
            Some(b'D') => Some(Direction::Left),
            _ => None,
        };
        if let Some(direction) = direction {
            let horizontal = matches!(direction, Direction::Left | Direction::Right);
            let event = if !normal && horizontal {
                E::Cursor(direction)
            } else {
                E::Move(direction)
            };
            return Some((consumed(&tail[1..]), Some(event)));
        }
    }

    let jump = |target| normal.then_some(E::Jump(target));
    for (keys, event) in [
        (["[H", "OH", "[1~"], jump(Direction::Up)),
        (["[F", "OF", "[4~"], jump(Direction::Down)),
        (["[3~", "[3~", "[3~"], Some(E::Delete)),
        (["[5~", "[5~", "[5~"], Some(E::Page(Direction::Up))),
        (["[6~", "[6~", "[6~"], Some(E::Page(Direction::Down))),
    ] {
        if let Some(tail) = keys.iter().find_map(|key| body.strip_prefix(key)) {
            return Some((consumed(tail), event));
        }
    }

    let csi = body.strip_prefix('[')?;
    let (code, tail) = csi.split_at(run(csi.as_bytes(), |b| b.is_ascii_digit()));
    let event = match code {
        "27" => E::Escape,
        "13" => E::Confirm,
        "9" => E::ToggleOneShotMode,
        "127" if normal => E::ClearQuery,
        "127" => E::Backspace,
        _ => return None,
    };
    let tail = tail
        .strip_prefix(';')
        .and_then(|params| {
            let length = run(params.as_bytes(), |b| b.is_ascii_digit() || b == b':');
            (length > 0).then(|| &params[length..])
        })
        .unwrap_or(tail);
    let tail = tail.strip_prefix('u')?;
    Some((consumed(tail), Some(event)))
}

fn picker_normal_key(ch: char) -> Option<PosePickerEvent> {
    use PosePickerEvent as E;
    Some(match ch {
        'h' => E::Move(Direction::Left),
        'j' => E::Move(Direction::Down),
        'k' => E::Move(Direction::Up),
        'l' => E::Move(Direction::Right),
        'i' => E::EnterInsert(InsertPosition::Before),
        'a' => E::EnterInsert(InsertPosition::After),
        'I' => E::EnterInsert(InsertPosition::Start),
        'A' | '/' => E::EnterInsert(InsertPosition::End),
        'g' => E::Jump(Direction::Up),
        'G' => E::Jump(Direction::Down),
        ' ' => E::ToggleOneShotMode,
        'q' | 'm' | 'M' => E::Escape,
        _ => return None,
    })
}

fn parse_picker(
    input: &str,
    mode: PosePickerMode,
    allow_pending: bool,
) -> Parsed<PickerInputBatch> {
    use PosePickerEvent as E;
    let normal = mode == PosePickerMode::Normal;
    let mut events = Vec::new();
    let mut sinks = Sinks::default();
    let mut pending = String::new();
    let mut rest = input;
    while let Some(ch) = rest.chars().next() {
        let mut length = ch.len_utf8();
        match ch {
            '\x1b' => {
                if let Some((consumed, event)) = picker_key(rest, mode) {
                    events.extend(event);
                    length = consumed;
                } else if is_alt_a(rest) {
                    length = 2;
                } else {
                    match structured_escape(rest, allow_pending, &mut sinks) {
                        Some(Escape::Consumed(consumed)) => length = consumed,
                        Some(Escape::Pending) => {
                            rest.clone_into(&mut pending);
                            break;
                        }
                        None => events.push(E::Escape),
                    }
                }
            }
            '\x03' => events.push(E::Quit),
            '\r' | '\n' => {
                events.push(E::Confirm);
                if rest.starts_with("\r\n") {
                    length = 2;
                }
            }
            '\t' => events.push(E::ToggleOneShotMode),
            '\x15' => events.push(E::ClearQuery),
            '\x7f' | '\x08' => events.push(if normal { E::ClearQuery } else { E::Backspace }),
            _ if normal => events.extend(picker_normal_key(ch)),
            _ if ch >= ' ' => {
                let (text, _) = printable(rest);
                events.push(E::Insert(text.to_owned()));
                length = text.len();
            }
            _ => {}
        }
        rest = &rest[length..];
    }
    let batch = PickerInputBatch {
        picker_events: events,
        mouse_events: sinks.mouse_events,
        kitty_errors: sinks.kitty_errors,
        cell_sizes: sinks.cell_sizes,
    };
    (batch, pending)
}

/// Stateful parser that joins UTF-8 characters and escape sequences split across reads.
#[derive(Debug, Default)]
pub struct TerminalInputParser {
    partial_utf8: Vec<u8>,
    pending_buffer: String,
}

impl TerminalInputParser {
    /// An empty parser.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The pending text followed by the newly decoded characters.
    fn combine(&mut self, chunk: &[u8]) -> String {
        let mut text = std::mem::take(&mut self.pending_buffer);
        let mut bytes = std::mem::take(&mut self.partial_utf8);
        bytes.extend_from_slice(chunk);
        let mut chunks = bytes.utf8_chunks().peekable();
        while let Some(part) = chunks.next() {
            text.push_str(part.valid());
            let invalid = part.invalid();
            if invalid.is_empty() {
                continue;
            }
            let incomplete = chunks.peek().is_none()
                && std::str::from_utf8(invalid).is_err_and(|error| error.error_len().is_none());
            if incomplete {
                self.partial_utf8.extend_from_slice(invalid);
            } else {
                text.push('\u{fffd}');
            }
        }
        text
    }

    /// Parse in command mode.
    pub fn feed(&mut self, chunk: &[u8]) -> TerminalInputBatch {
        let input = self.combine(chunk);
        let (batch, pending) = parse_command(&input, true);
        self.pending_buffer = pending;
        batch
    }

    /// Parse in text editing mode.
    pub fn feed_text(&mut self, chunk: &[u8]) -> TextInputBatch {
        let input = self.combine(chunk);
        let (batch, pending) = parse_text(&input, true);
        self.pending_buffer = pending;
        batch
    }

    /// Parse while the pose picker is open.
    pub fn feed_picker(&mut self, chunk: &[u8], mode: PosePickerMode) -> PickerInputBatch {
        let input = self.combine(chunk);
        let (batch, pending) = parse_picker(&input, mode, true);
        self.pending_buffer = pending;
        batch
    }

    /// Length of the held escape sequence, in UTF-16 units as in JavaScript.
    #[must_use]
    pub fn pending_len(&self) -> usize {
        utf16_len(&self.pending_buffer)
    }
}

/// Parse one complete chunk in command mode.
#[must_use]
pub fn parse_terminal_input(chunk: &[u8]) -> TerminalInputBatch {
    parse_command(&String::from_utf8_lossy(chunk), false).0
}

/// The key actions of one complete chunk.
#[must_use]
pub fn parse_key_input(chunk: &[u8]) -> Vec<TuiAction> {
    parse_terminal_input(chunk).actions
}

/// Parse one complete chunk while the pose picker is open.
#[must_use]
pub fn parse_picker_input(chunk: &[u8], mode: PosePickerMode) -> PickerInputBatch {
    parse_picker(&String::from_utf8_lossy(chunk), mode, false).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pose_picker::PosePickerEvent as E;

    const REPLY: &[u8] = b"\x1b[6;28;13t";
    const CELL: CellSizeEvent = CellSizeEvent {
        width_px: 13,
        height_px: 28,
    };

    #[test]
    fn a_reply_reads_height_first_then_width() {
        let batch = parse_terminal_input(REPLY);
        assert_eq!(batch.cell_sizes, [CELL]);
        assert_eq!(batch.cell_sizes[0].width_px, 13);
        assert_eq!(batch.cell_sizes[0].height_px, 28);
        assert_eq!(batch.actions, Vec::new());
    }

    #[test]
    fn a_split_reply_is_held_until_complete() {
        let mut parser = TerminalInputParser::new();
        let mut sizes = Vec::new();
        for byte in REPLY {
            let batch = parser.feed(&[*byte]);
            assert!(batch.actions.is_empty(), "{byte}");
            sizes.extend(batch.cell_sizes);
        }
        assert_eq!(sizes, [CELL]);
        assert_eq!(parser.pending_len(), 0);
    }

    /// A lone `ESC` is a cancel in the text and picker modes, so those hold from `ESC [`.
    #[test]
    fn a_split_reply_is_held_in_text_and_picker_modes() {
        let (head, tail) = REPLY.split_at(2);
        let mut text = TerminalInputParser::new();
        let mut events = text.feed_text(head).text_events;
        let mut sizes = Vec::new();
        for byte in tail {
            let batch = text.feed_text(&[*byte]);
            events.extend(batch.text_events);
            sizes.extend(batch.cell_sizes);
        }
        assert_eq!(events, Vec::new());
        assert_eq!(sizes, [CELL]);

        let mut picker = TerminalInputParser::new();
        let mut events = picker
            .feed_picker(head, PosePickerMode::Normal)
            .picker_events;
        let mut sizes = Vec::new();
        for byte in tail {
            let batch = picker.feed_picker(&[*byte], PosePickerMode::Normal);
            events.extend(batch.picker_events);
            sizes.extend(batch.cell_sizes);
        }
        assert_eq!(events, Vec::new());
        assert_eq!(sizes, [CELL]);
        assert_eq!(picker.pending_len(), 0);
    }

    #[test]
    fn invalid_sizes_are_consumed_without_events() {
        for reply in [
            &b"\x1b[6;0;13t"[..],
            b"\x1b[6;28;0t",
            b"\x1b[6;999999999999;13t",
            b"\x1b[6;28;999999999999t",
        ] {
            let mut parser = TerminalInputParser::new();
            let batch = parser.feed(reply);
            assert!(batch.cell_sizes.is_empty(), "{reply:?}");
            assert!(batch.actions.is_empty(), "{reply:?}");
            assert_eq!(parser.pending_len(), 0, "{reply:?}");
            let followed = parser.feed(&[reply, b"f"].concat());
            assert_eq!(followed.actions, [TuiAction::Feed], "{reply:?}");
        }
    }

    #[test]
    fn other_sixth_csi_sequences_are_not_cell_sizes() {
        let batch = parse_terminal_input(b"\x1b[6;5~\x1b[6~p");
        assert_eq!(batch.cell_sizes, Vec::new());
        assert_eq!(batch.actions, [TuiAction::Pet]);
    }

    #[test]
    fn command_mode_keeps_surrounding_keys() {
        let batch = TerminalInputParser::new().feed(b"p\x1b[6;28;13tf");
        assert_eq!(batch.actions, [TuiAction::Pet, TuiAction::Feed]);
        assert_eq!(batch.cell_sizes, [CELL]);
    }

    #[test]
    fn text_mode_does_not_cancel() {
        let batch = TerminalInputParser::new().feed_text(b"a\x1b[6;28;13tb");
        assert_eq!(
            batch.text_events,
            [
                TextEditEvent::Insert("a".to_owned()),
                TextEditEvent::Insert("b".to_owned())
            ]
        );
        assert_eq!(batch.cell_sizes, [CELL]);
    }

    #[test]
    fn picker_modes_do_not_escape() {
        let normal =
            TerminalInputParser::new().feed_picker(b"j\x1b[6;28;13tk", PosePickerMode::Normal);
        assert_eq!(
            normal.picker_events,
            [E::Move(Direction::Down), E::Move(Direction::Up)]
        );
        assert_eq!(normal.cell_sizes, [CELL]);

        let insert =
            TerminalInputParser::new().feed_picker(b"a\x1b[6;28;13tb", PosePickerMode::Insert);
        assert_eq!(
            insert.picker_events,
            [E::Insert("a".to_owned()), E::Insert("b".to_owned())]
        );
        assert_eq!(insert.cell_sizes, [CELL]);
    }
}

//! Mouse zones, the left-button gesture machine and the wheel cooldown (`src/tui.mjs:27-111`).

use crate::{
    input::{MouseButton, MouseEventKind, MouseInputEvent},
    render::chrome::TuiLayout,
};

/// The part of the screen under a pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseZone {
    /// First row.
    Header,
    /// Speech bubble rows.
    Bubble,
    /// Sprite pane.
    Sprite,
    /// Context, quota and model rows.
    Metrics,
    /// Key hint row.
    Footer,
    /// Anything else.
    None,
}

impl MouseZone {
    /// The upstream name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Header => "header",
            Self::Bubble => "bubble",
            Self::Sprite => "sprite",
            Self::Metrics => "metrics",
            Self::Footer => "footer",
            Self::None => "none",
        }
    }
}

/// The zone of a 1-based terminal row.
#[must_use]
pub fn resolve_mouse_zone(row_1based: i32, layout: &TuiLayout) -> MouseZone {
    let row = i64::from(row_1based);
    let number = |value: usize| i64::try_from(value).unwrap_or(i64::MAX);
    let top = number(layout.sprite_start_row);
    let bottom = top.saturating_add(number(layout.sprite_rows));
    let footer = bottom.saturating_add(number(layout.metrics_count));
    if row == 1 {
        MouseZone::Header
    } else if layout.show_bubble && (2..=5).contains(&row) {
        MouseZone::Bubble
    } else if row >= top && row < bottom {
        MouseZone::Sprite
    } else if layout.metrics_count >= 1 && row >= bottom && row < footer {
        MouseZone::Metrics
    } else if layout.show_footer && row == footer {
        MouseZone::Footer
    } else {
        MouseZone::None
    }
}

/// The two ends of a drag selection, in the order dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DragSpan {
    /// Column of the press.
    pub start_col: usize,
    /// Row of the press.
    pub start_row: usize,
    /// Column of the last drag.
    pub end_col: usize,
    /// Row of the last drag.
    pub end_row: usize,
}

/// What a pointer event means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GestureEffect {
    /// The sprite was picked up.
    GrabStart {
        /// Pointer column.
        col: usize,
        /// Pointer row.
        row: usize,
    },
    /// The held sprite moved.
    GrabMove {
        /// Pointer column.
        col: usize,
        /// Pointer row.
        row: usize,
    },
    /// The sprite was dropped; `None` when the gesture was reset.
    GrabEnd {
        /// Release position as `(col, row)`.
        at: Option<(usize, usize)>,
    },
    /// Text selection began.
    SelectStart(DragSpan),
    /// Text selection changed.
    SelectMove(DragSpan),
    /// Text selection finished.
    SelectEnd(DragSpan),
    /// Text selection was abandoned.
    SelectCancel,
    /// A press and release without motion; carries the event as a press.
    Click(MouseInputEvent),
    /// Wheel, right or middle input, handled by the caller.
    Passthrough(MouseInputEvent),
}

#[derive(Debug, Clone, Copy, Default)]
enum Phase {
    #[default]
    Idle,
    Pending {
        zone: MouseZone,
        col: usize,
        row: usize,
    },
    Grabbing,
    Selecting(DragSpan),
}

/// `createMouseGestureController`.
#[derive(Debug, Default)]
pub struct MouseGestureController {
    phase: Phase,
}

impl MouseGestureController {
    /// An idle controller.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The upstream phase name.
    #[must_use]
    pub const fn phase(&self) -> &'static str {
        match self.phase {
            Phase::Idle => "idle",
            Phase::Pending { .. } => "pending",
            Phase::Grabbing => "grabbing",
            Phase::Selecting(_) => "selecting",
        }
    }

    /// Abandon the active gesture.
    pub fn reset(&mut self) -> Vec<GestureEffect> {
        match std::mem::take(&mut self.phase) {
            Phase::Grabbing => vec![GestureEffect::GrabEnd { at: None }],
            Phase::Selecting(_) => vec![GestureEffect::SelectCancel],
            Phase::Idle | Phase::Pending { .. } => Vec::new(),
        }
    }

    /// Feed one pointer event.
    pub fn handle_event(
        &mut self,
        event: &MouseInputEvent,
        layout: &TuiLayout,
    ) -> Vec<GestureEffect> {
        let (col, row) = (event.col, event.row);
        let left = event.button == MouseButton::Left;
        match event.kind {
            MouseEventKind::Press if left => {
                let effects = self.reset();
                let zone = resolve_mouse_zone(i32::try_from(row).unwrap_or(i32::MAX), layout);
                self.phase = Phase::Pending { zone, col, row };
                effects
            }
            MouseEventKind::Drag if left => self.drag(col, row),
            MouseEventKind::Release if left => match std::mem::take(&mut self.phase) {
                Phase::Idle => Vec::new(),
                Phase::Pending { .. } => vec![GestureEffect::Click(MouseInputEvent {
                    kind: MouseEventKind::Press,
                    ..*event
                })],
                Phase::Grabbing => vec![GestureEffect::GrabEnd {
                    at: Some((col, row)),
                }],
                Phase::Selecting(span) => vec![GestureEffect::SelectEnd(span)],
            },
            MouseEventKind::Wheel => vec![GestureEffect::Passthrough(*event)],
            MouseEventKind::Press
                if matches!(event.button, MouseButton::Right | MouseButton::Middle) =>
            {
                vec![GestureEffect::Passthrough(*event)]
            }
            _ => Vec::new(),
        }
    }

    fn drag(&mut self, col: usize, row: usize) -> Vec<GestureEffect> {
        match self.phase {
            Phase::Idle => Vec::new(),
            Phase::Pending {
                zone,
                col: start_col,
                row: start_row,
            } => {
                if (start_col, start_row) == (col, row) {
                    Vec::new()
                } else if zone == MouseZone::Sprite {
                    self.phase = Phase::Grabbing;
                    vec![GestureEffect::GrabStart { col, row }]
                } else if zone == MouseZone::None {
                    self.phase = Phase::Idle;
                    Vec::new()
                } else {
                    let span = DragSpan {
                        start_col,
                        start_row,
                        end_col: col,
                        end_row: row,
                    };
                    self.phase = Phase::Selecting(span);
                    vec![GestureEffect::SelectStart(span)]
                }
            }
            Phase::Grabbing => vec![GestureEffect::GrabMove { col, row }],
            Phase::Selecting(mut span) => {
                (span.end_col, span.end_row) = (col, row);
                self.phase = Phase::Selecting(span);
                vec![GestureEffect::SelectMove(span)]
            }
        }
    }
}

/// Default quiet time of [`WheelGate`], in milliseconds.
pub const WHEEL_QUIET_MS: f64 = 150.0;

/// `createWheelGate`: drops a wheel step that follows the same step too closely. Every step,
/// accepted or not, restarts the quiet time.
#[derive(Debug)]
pub struct WheelGate {
    quiet_ms: f64,
    last: Option<(String, MouseButton, f64)>,
}

impl Default for WheelGate {
    fn default() -> Self {
        Self::new(WHEEL_QUIET_MS)
    }
}

impl WheelGate {
    /// A gate with the given quiet time.
    #[must_use]
    pub const fn new(quiet_ms: f64) -> Self {
        Self {
            quiet_ms,
            last: None,
        }
    }

    /// Whether the step should act.
    pub fn accept(&mut self, target: &str, button: MouseButton, now: f64) -> bool {
        let suppressed = self.last.as_ref().is_some_and(|(key, previous, at)| {
            key == target && *previous == button && now - at < self.quiet_ms
        });
        self.last = Some((target.to_owned(), button, now));
        !suppressed
    }
}

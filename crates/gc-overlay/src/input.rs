//! Compositor-independent pointer handling for the three overlay windows.
//!
//! Positions are surface-local, like `GtkGestureDrag` offsets: once a layer has
//! moved, the offset from the press point is the motion still to be applied.
//! Margin changes are limited to one per presented frame.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::geometry::{apply_clamped_drag_delta, clamp_overlay_margins, clamp_ring_margins};
use crate::surfaces::{Hits, Rect};

/// A press that moves at most this far is a tap.
pub const DRAG_THRESHOLD: f64 = 5.0;
/// Apply further motion if no frame callback arrives within this time.
pub const FRAME_TIMEOUT: Duration = Duration::from_millis(100);
/// `wl_pointer` axis units of one wheel notch (`value120`).
const WHEEL_STEP_120: i32 = 120;
/// Continuous scroll distance treated as one notch.
const WHEEL_STEP_PX: f64 = 15.0;

/// Which overlay window receives an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Character window.
    Character,
    /// Context ring window.
    Context,
    /// Quota ring window.
    Quota,
}

impl Target {
    /// Index used by `LayoutOptions::drag_margins`.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Character => 0,
            Self::Context => 1,
            Self::Quota => 2,
        }
    }
}

/// Pointer buttons with a meaning for the overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// Tap and drag.
    Left,
    /// Secondary actions.
    Middle,
    /// Context menu.
    Right,
}

impl Button {
    /// Map an evdev button code.
    #[must_use]
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            0x110 => Some(Self::Left),
            0x111 => Some(Self::Right),
            0x112 => Some(Self::Middle),
            _ => None,
        }
    }
}

/// Cursor requested for the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cursor {
    /// Arrow.
    Default,
    /// Clickable element.
    Pointer,
    /// Draggable element.
    Grab,
    /// Active drag.
    Grabbing,
}

/// Work the event loop must carry out.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Close any open context menu.
    DismissMenus,
    /// A bridge command for `Command::from_json`.
    Command(Value),
    /// Toggle the reveal state of `click` mode rings.
    ToggleRingReveal,
    /// Toggle a ring's detail card.
    ToggleCard(Target),
    /// Open the context menu at a surface-local point.
    OpenMenu {
        /// Window that was clicked.
        target: Target,
        /// Surface-local position.
        at: (i32, i32),
        /// Serial of the press.
        serial: u32,
    },
    /// Move a window while dragging. Request a frame callback before committing.
    Move {
        /// Dragged window.
        target: Target,
        /// New anchor margins.
        margins: (i32, i32),
    },
    /// A drag ended; drop the live margin override once the new config is applied.
    DragFinished(Target),
}

/// Window geometry captured when a button goes down.
#[derive(Debug, Clone, PartialEq)]
pub struct DragContext {
    /// Configured anchor name.
    pub anchor: String,
    /// Current anchor margins.
    pub margins: (i32, i32),
    /// Logical window size.
    pub size: (i32, i32),
    /// Logical output size.
    pub output: Option<(i32, i32)>,
    /// Visible ring rectangle; unused for the character.
    pub visible_rect: Rect,
}

/// A button going down on a window, with the geometry at that moment.
#[derive(Debug)]
pub struct ButtonPress {
    /// Pressed window.
    pub target: Target,
    /// Pressed button.
    pub button: Button,
    /// Surface-local position.
    pub at: (f64, f64),
    /// Serial of the press.
    pub serial: u32,
    /// Character hit boxes.
    pub hits: Hits,
    /// Window geometry used by a drag.
    pub context: DragContext,
}

#[derive(Debug)]
struct Press {
    target: Target,
    start: (f64, f64),
    hits: Hits,
    context: DragContext,
    margins: (f64, f64),
    residual: (f64, f64),
    pending: Option<(f64, f64)>,
    dragging: bool,
    suppressed: bool,
}

/// Pointer state machine shared by all overlay windows.
#[derive(Debug, Default)]
pub struct Input {
    press: Option<Press>,
    /// Time of the margin commit still waiting for its frame callback.
    in_flight: Option<Instant>,
    wheel120: i32,
    wheel_px: f64,
}

/// Whether a point lies inside a logical rectangle.
#[must_use]
pub fn contains(rect: Option<Rect>, (x, y): (f64, f64)) -> bool {
    rect.is_some_and(|(left, top, width, height)| {
        f64::from(left) <= x
            && x < f64::from(left + width)
            && f64::from(top) <= y
            && y < f64::from(top + height)
    })
}

/// Cursor shown while hovering without a button held.
#[must_use]
pub fn hover_cursor(target: Target, hits: &Hits, at: (f64, f64)) -> Cursor {
    match target {
        Target::Context | Target::Quota => Cursor::Pointer,
        Target::Character if contains(hits.bubble, at) || contains(hits.toy, at) => Cursor::Pointer,
        Target::Character if contains(hits.sprite, at) => Cursor::Grab,
        Target::Character => Cursor::Default,
    }
}

fn config_patch(patch: &Value) -> Effect {
    Effect::Command(json!({"type": "set_config", "patch": patch}))
}

fn action(name: &str) -> Effect {
    Effect::Command(json!({"type": "action", "name": name}))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "surface coordinates and clamped margins are bounded by the output size"
)]
fn integer(value: f64) -> i32 {
    value.round_ties_even() as i32
}

impl Press {
    /// Apply one drag offset and return the new margins if they changed.
    fn apply(&mut self, offset: (f64, f64)) -> Option<(i32, i32)> {
        let context = &self.context;
        let target = self.target;
        let before = self.margins;
        let mut next = before;
        self.residual =
            apply_clamped_drag_delta(before, self.residual, offset, &context.anchor, |x, y| {
                next = match target {
                    Target::Character => {
                        clamp_overlay_margins((x, y), &context.anchor, context.size, context.output)
                    }
                    Target::Context | Target::Quota => clamp_ring_margins(
                        (x, y),
                        &context.anchor,
                        context.size,
                        context.visible_rect,
                        context.output,
                    ),
                };
                next
            });
        self.margins = next;
        let margins = (integer(next.0), integer(next.1));
        (margins != (integer(before.0), integer(before.1))).then_some(margins)
    }
}

impl Input {
    /// Whether a drag is in progress.
    #[must_use]
    pub fn is_dragging(&self) -> bool {
        self.press.as_ref().is_some_and(|press| press.dragging)
    }

    /// Handle a button press. A press while a menu is open only dismisses it.
    pub fn press(&mut self, event: ButtonPress, config: &Value, menu_open: bool) -> Vec<Effect> {
        let ButtonPress {
            target,
            button,
            at,
            serial,
            hits,
            context,
        } = event;
        let mut effects = Vec::new();
        if menu_open {
            effects.push(Effect::DismissMenus);
        }
        match button {
            Button::Left => {
                let margins = (f64::from(context.margins.0), f64::from(context.margins.1));
                self.in_flight = None;
                self.press = Some(Press {
                    target,
                    start: at,
                    hits,
                    context,
                    margins,
                    residual: (0.0, 0.0),
                    pending: None,
                    dragging: false,
                    suppressed: menu_open,
                });
            }
            Button::Middle => effects.extend(middle(target, &hits, at, config)),
            Button::Right => effects.push(Effect::OpenMenu {
                target,
                at: (integer(at.0), integer(at.1)),
                serial,
            }),
        }
        effects
    }

    /// Handle pointer motion on the pressed window.
    pub fn motion(&mut self, at: (f64, f64), now: Instant) -> Vec<Effect> {
        let mut effects = Vec::new();
        let Some(press) = &mut self.press else {
            return effects;
        };
        let offset = (at.0 - press.start.0, at.1 - press.start.1);
        if !press.dragging {
            if offset.0.hypot(offset.1) <= DRAG_THRESHOLD {
                return effects;
            }
            press.dragging = true;
            if press.target == Target::Character {
                effects.push(Effect::Command(json!({"type": "grab_start"})));
            }
        }
        if self.in_flight.is_some() {
            press.pending = Some(offset);
        } else if let Some(margins) = press.apply(offset) {
            self.in_flight = Some(now);
            effects.push(Effect::Move {
                target: press.target,
                margins,
            });
        }
        effects
    }

    /// The compositor presented the last margin commit.
    pub fn frame_done(&mut self, now: Instant) -> Vec<Effect> {
        self.in_flight = None;
        let Some(press) = &mut self.press else {
            return Vec::new();
        };
        let Some(margins) = press.pending.take().and_then(|offset| press.apply(offset)) else {
            return Vec::new();
        };
        self.in_flight = Some(now);
        vec![Effect::Move {
            target: press.target,
            margins,
        }]
    }

    /// When to call [`Self::frame_timeout`] if no frame callback arrives.
    #[must_use]
    pub fn frame_deadline(&self) -> Option<Instant> {
        self.in_flight.map(|at| at + FRAME_TIMEOUT)
    }

    /// Release the frame gate after [`FRAME_TIMEOUT`], e.g. for a hidden surface.
    pub fn frame_timeout(&mut self, now: Instant) -> Vec<Effect> {
        if self
            .frame_deadline()
            .is_some_and(|deadline| now >= deadline)
        {
            self.frame_done(now)
        } else {
            Vec::new()
        }
    }

    /// Release the left button: finish a drag or perform a tap.
    pub fn release(&mut self, config: &Value) -> Vec<Effect> {
        let Some(mut press) = self.press.take() else {
            return Vec::new();
        };
        self.in_flight = None;
        if press.dragging {
            return finish(&mut press);
        }
        if press.suppressed {
            return Vec::new();
        }
        tap(&press, config)
    }

    /// Abandon the current press, keeping the position reached by a drag.
    pub fn cancel(&mut self) -> Vec<Effect> {
        self.in_flight = None;
        match self.press.take() {
            Some(mut press) if press.dragging => finish(&mut press),
            _ => Vec::new(),
        }
    }

    /// Handle vertical scrolling; `value120` is preferred over `distance`.
    pub fn scroll(
        &mut self,
        target: Target,
        at: (f64, f64),
        hits: &Hits,
        value120: i32,
        distance: f64,
        config: &Value,
    ) -> Vec<Effect> {
        let steps = if value120 == 0 {
            self.wheel_px += distance;
            let steps = integer((self.wheel_px / WHEEL_STEP_PX).trunc());
            self.wheel_px -= f64::from(steps) * WHEEL_STEP_PX;
            steps
        } else {
            self.wheel120 = self.wheel120.saturating_add(value120);
            let steps = self.wheel120 / WHEEL_STEP_120;
            self.wheel120 %= WHEEL_STEP_120;
            steps
        };
        if steps == 0 {
            return Vec::new();
        }
        match target {
            Target::Character if contains(hits.sprite, at) => {
                let size = config["size"].as_f64().map_or(220, integer);
                let next = size
                    .saturating_sub(steps.saturating_mul(20))
                    .clamp(120, 480);
                if next == size {
                    Vec::new()
                } else {
                    vec![config_patch(&json!({"size": next}))]
                }
            }
            Target::Quota => {
                vec![Effect::Command(
                    json!({"type": "cycle_quota_pool", "delta": steps.signum()}),
                )]
            }
            Target::Character | Target::Context => Vec::new(),
        }
    }
}

fn finish(press: &mut Press) -> Vec<Effect> {
    let mut effects = Vec::new();
    if let Some(margins) = press.pending.take().and_then(|offset| press.apply(offset)) {
        effects.push(Effect::Move {
            target: press.target,
            margins,
        });
    }
    let margins = json!({
        "marginX": integer(press.margins.0),
        "marginY": integer(press.margins.1),
    });
    match press.target {
        Target::Character => {
            effects.push(Effect::Command(json!({"type": "grab_end"})));
            effects.push(config_patch(&margins));
        }
        Target::Context => effects.push(config_patch(&json!({"ctxPos": margins}))),
        Target::Quota => effects.push(config_patch(&json!({"quotaPos": margins}))),
    }
    effects.push(Effect::DragFinished(press.target));
    effects
}

fn tap(press: &Press, config: &Value) -> Vec<Effect> {
    let at = press.start;
    let hits = &press.hits;
    match press.target {
        Target::Character if contains(hits.bubble, at) => {
            vec![Effect::Command(json!({"type": "pop_bubble"}))]
        }
        Target::Character if contains(hits.toy, at) => vec![action("play_toy")],
        Target::Character if contains(hits.sprite, at) => {
            let click = |key| config[key] == "click";
            let mut effects = Vec::new();
            if click("ctxRingDisplay") || click("quotaRingDisplay") {
                effects.push(Effect::ToggleRingReveal);
            }
            effects.push(action("pet"));
            effects
        }
        Target::Character => Vec::new(),
        Target::Context | Target::Quota => vec![Effect::ToggleCard(press.target)],
    }
}

fn middle(target: Target, hits: &Hits, at: (f64, f64), config: &Value) -> Vec<Effect> {
    let mut effects = vec![Effect::DismissMenus];
    match target {
        Target::Character if contains(hits.bubble, at) => {
            let shown = config["showBubble"].as_bool().unwrap_or(true);
            effects.push(config_patch(&json!({"showBubble": !shown})));
        }
        Target::Character if contains(hits.sprite, at) => effects.push(action("feed")),
        Target::Character => {}
        Target::Quota => effects.push(action("refresh_quota")),
        Target::Context => {
            let next = if config["ctxReadout"].as_str().unwrap_or("percent") == "percent" {
                "tokens"
            } else {
                "percent"
            };
            effects.push(config_patch(&json!({"ctxReadout": next})));
        }
    }
    effects
}

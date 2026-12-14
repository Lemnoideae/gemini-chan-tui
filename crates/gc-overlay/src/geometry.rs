//! Headless overlay geometry, using the Python reference's round-to-even arithmetic.

/// Bubble top padding.
pub const BUBBLE_TOP_PAD: i32 = 10;
/// Bubble height.
pub const BUBBLE_H: i32 = 66;
/// Sprite top offset.
pub const SPRITE_TOP: i32 = 86;
/// Bottom padding.
pub const BOTTOM_PAD: i32 = 24;
/// Ring shadow padding.
pub const RING_SHADOW_PAD: i32 = 10;
/// Ring badge size.
pub const RING_BADGE: i32 = 76;
/// Ring cell size.
pub const RING_CELL: i32 = 92;
/// Ring circle inset.
pub const RING_CIRCLE_INSET: i32 = 7;
/// Ring card width.
pub const RING_CARD_W: i32 = 232;
/// Ring card gap.
pub const RING_CARD_GAP: i32 = 8;
/// Distance to the desktop edge considered docked.
pub const EDGE_DOCK_TOLERANCE: i32 = 4;

/// Width of the character surface for a sprite width.
#[must_use]
pub const fn overlay_width(sprite_width: i32) -> i32 {
    if sprite_width + 24 > 284 {
        sprite_width + 24
    } else {
        284
    }
}
/// Height of the character surface for a sprite size.
#[must_use]
pub const fn overlay_height(size: i32) -> i32 {
    size + SPRITE_TOP + BOTTOM_PAD
}
/// Bubble rectangle `(x, y, width, height)`.
#[must_use]
pub fn bubble_rect(width: i32) -> (i32, i32, i32, i32) {
    let w = (width - 16).min(268);
    ((width - w).div_euclid(2), BUBBLE_TOP_PAD, w, BUBBLE_H)
}
/// Bounding rectangle of the visible ring and optional card.
#[must_use]
pub fn ring_visible_rect(
    ring: (i32, i32, i32, i32),
    card: Option<(i32, i32, i32, i32)>,
) -> (i32, i32, i32, i32) {
    let (rx, ry, rw, rh) = ring;
    let (x0, y0, x1, y1) = (
        rx + RING_CIRCLE_INSET,
        ry + RING_CIRCLE_INSET,
        rx + rw - RING_CIRCLE_INSET,
        ry + rh - RING_CIRCLE_INSET,
    );
    if let Some((x, y, w, h)) = card {
        let a = x0.min(x);
        let b = y0.min(y);
        (a, b, x1.max(x + w) - a, y1.max(y + h) - b)
    } else {
        (x0, y0, x1 - x0, y1 - y0)
    }
}

fn clamp(value: f64, min: i32, max: Option<i32>) -> f64 {
    let value = value.round_ties_even().max(f64::from(min));
    max.map_or(value, |m| value.min(f64::from(m.max(min))))
}
/// Clamp character margins against the bubble and screen boundaries.
#[must_use]
pub fn clamp_overlay_margins(
    margins: (f64, f64),
    anchor: &str,
    size: (i32, i32),
    monitor: Option<(i32, i32)>,
) -> (f64, f64) {
    let (w, h) = size;
    let (bx, by, bw, _) = bubble_rect(w);
    let (min_x, max_x) = if anchor.ends_with("right") {
        (-(w - bx - bw), monitor.map(|m| m.0 - (w - bx)))
    } else {
        (-bx, monitor.map(|m| m.0 - bx - bw))
    };
    let (min_y, max_y) = if anchor.starts_with("top") {
        (-by, monitor.map(|m| m.1 - h))
    } else {
        (0, monitor.map(|m| m.1 - (h - by)))
    };
    (
        clamp(margins.0, min_x, max_x),
        clamp(margins.1, min_y, max_y),
    )
}
/// Clamp ring margins using the visible badge/card rectangle.
#[must_use]
pub fn clamp_ring_margins(
    margins: (f64, f64),
    anchor: &str,
    size: (i32, i32),
    rect: (i32, i32, i32, i32),
    monitor: Option<(i32, i32)>,
) -> (f64, f64) {
    let (w, h) = size;
    let (x, y, rw, rh) = rect;
    let (min_x, max_x) = if anchor.ends_with("right") {
        (-(w - x - rw), monitor.map(|m| m.0 - (w - x)))
    } else {
        (-x, monitor.map(|m| m.0 - x - rw))
    };
    let (min_y, max_y) = if anchor.starts_with("top") {
        (-y, monitor.map(|m| m.1 - y - rh))
    } else {
        (-(h - y - rh), monitor.map(|m| m.1 - (h - y)))
    };
    (
        clamp(margins.0, min_x, max_x),
        clamp(margins.1, min_y, max_y),
    )
}
/// Apply a drag update with the Python clamped residual semantics.
#[expect(
    clippy::float_cmp,
    reason = "exact equality matches Python's clamping test"
)]
pub fn apply_clamped_drag_delta(
    current: (f64, f64),
    residual: (f64, f64),
    delta: (f64, f64),
    anchor: &str,
    set_margins: impl FnOnce(f64, f64) -> (f64, f64),
) -> (f64, f64) {
    let sx = if anchor.ends_with("right") { -1.0 } else { 1.0 };
    let sy = if anchor.starts_with("bottom") {
        -1.0
    } else {
        1.0
    };
    let dx = (current.0 + sx * (delta.0 - residual.0)).round_ties_even();
    let dy = (current.1 + sy * (delta.1 - residual.1)).round_ties_even();
    let next = set_margins(dx, dy);
    (
        if next.0 == dx {
            0.0
        } else {
            delta.0 - sx * (next.0 - current.0)
        },
        if next.1 == dy {
            0.0
        } else {
            delta.1 - sy * (next.1 - current.1)
        },
    )
}
/// Return docking status and the local x-coordinate of the desktop right edge.
#[must_use]
pub fn right_edge_metrics(
    margin_x: i32,
    anchor: &str,
    width: i32,
    monitor: Option<(i32, i32)>,
    tolerance: i32,
) -> (bool, Option<i32>) {
    let (x, _, w, _) = bubble_rect(width);
    if anchor.ends_with("right") {
        (
            margin_x + width - x - w <= tolerance,
            Some(width + margin_x),
        )
    } else if let Some((mw, _)) = monitor {
        (mw - (margin_x + x + w) <= tolerance, Some(mw - margin_x))
    } else {
        (false, None)
    }
}
/// Default character-relative ring margins.
#[must_use]
pub fn default_ring_margins(
    kind: &str,
    character: (f64, f64),
    char_width: i32,
    ring_width: i32,
) -> (f64, f64) {
    (
        (character.0
            + f64::from(char_width + 10 + if kind == "quota" { ring_width + 10 } else { 0 }))
        .round_ties_even()
        .max(0.0),
        (character.1 + 8.0).round_ties_even().max(0.0),
    )
}

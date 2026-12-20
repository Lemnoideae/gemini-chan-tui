//! Context and quota ring badges and their expandable detail cards.

use std::{cell::RefCell, rc::Rc};

use gc_engine::sources::api_value::format_usd;
use serde_json::Value;
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LinearGradient, Paint, Path, PathBuilder, Pixmap,
    Point, Rect, SpreadMode, Stroke, Transform,
};

use crate::geometry::{RING_BADGE, RING_CARD_GAP, RING_CARD_W, RING_CELL, RING_SHADOW_PAD};
use crate::render;
use crate::shadow;
use crate::text::{TextRenderer, TextStyle};

/// Which independently rendered ring is displayed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingKind {
    /// Context consumption.
    Context,
    /// Quota consumption.
    Quota,
}

/// Stable projection of the snapshot fields that affect one ring.
#[derive(Debug, Clone, PartialEq)]
pub struct RingDrawKey {
    card_open: bool,
    anchor: String,
    shadow: String,
    scale: u32,
    content: RingContent,
    /// Provider, period, the two row labels and the shown estimate's fields.
    api: Box<[Value; 9]>,
}

/// The API estimate shown by a ring's card: the conversation on CTX, the cycle on Quota.
fn api_estimate(snapshot: &Value, kind: RingKind) -> Option<&Value> {
    let key = match kind {
        RingKind::Context => "conversation",
        RingKind::Quota => "cycle",
    };
    Some(&snapshot["apiValue"][key]).filter(|v| v.is_object())
}

fn api_key(snapshot: &Value, kind: RingKind) -> Box<[Value; 9]> {
    let api = &snapshot["apiValue"];
    let shown = api_estimate(snapshot, kind).unwrap_or(&Value::Null);
    let labels = &snapshot["labels"];
    Box::new([
        field(api, "provider"),
        field(api, "period"),
        field(labels, "apiSaved"),
        field(labels, "apiCacheHits"),
        field(shown, "costUsd"),
        field(shown, "savingsUsd"),
        field(shown, "hitRate"),
        field(shown, "unpricedCalls"),
        field(shown, "name"),
    ])
}

#[derive(Debug, Clone, PartialEq)]
enum RingContent {
    Context {
        readout: String,
        /// Availability, numbers and texts exactly as the snapshot holds them.
        fields: Box<[Value; 10]>,
    },
    Quota {
        /// Low flag, selected identifier and percentage, the two labels, and the
        /// selected provider, meter and fraction.
        fields: Box<[Value; 8]>,
        /// Identifier, percentage, fraction, countdown, provider and meter of every pool.
        pools: Vec<[Value; 6]>,
    },
}

fn field(value: &Value, name: &str) -> Value {
    value.get(name).cloned().unwrap_or(Value::Null)
}
fn str_field<'a>(value: &'a Value, name: &str, fallback: &'a str) -> &'a str {
    value.get(name).and_then(Value::as_str).unwrap_or(fallback)
}
fn bool_field(value: &Value, name: &str, default: bool) -> bool {
    value.get(name).and_then(Value::as_bool).unwrap_or(default)
}
fn number(value: &Value, name: &str) -> Option<f64> {
    value
        .get(name)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
}

impl RingDrawKey {
    /// Compute the draw key, excluding unrelated snapshot fields.
    #[must_use]
    pub fn new(snapshot: &Value, kind: RingKind, card_open: bool, scale: f32) -> Self {
        let cfg = &snapshot["overlayConfig"];
        let labels = &snapshot["labels"];
        let content = match kind {
            RingKind::Context => {
                let context = &snapshot["context"];
                RingContent::Context {
                    readout: str_field(cfg, "ctxReadout", "percent").to_owned(),
                    fields: Box::new([
                        field(context, "available"),
                        field(context, "percent"),
                        field(context, "usedText"),
                        field(context, "limitText"),
                        field(context, "cacheHitPct"),
                        field(snapshot, "modelName"),
                        field(context, "modelName"),
                        field(labels, "ctxCardTitle"),
                        field(labels, "noData"),
                        field(labels, "cacheHit"),
                    ]),
                }
            }
            RingKind::Quota => {
                let quota = &snapshot["quota"];
                let selected = &quota["selected"];
                RingContent::Quota {
                    fields: Box::new([
                        field(quota, "lowQuota"),
                        field(selected, "id"),
                        field(selected, "percent"),
                        field(labels, "quotaCardTitle"),
                        field(labels, "noData"),
                        field(selected, "provider"),
                        field(selected, "meter"),
                        field(selected, "fraction"),
                    ]),
                    pools: quota
                        .get("pools")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .map(|p| {
                            [
                                "id",
                                "percent",
                                "fraction",
                                "countdown",
                                "provider",
                                "meter",
                            ]
                            .map(|name| field(p, name))
                        })
                        .collect(),
                }
            }
        };
        Self {
            card_open,
            anchor: str_field(cfg, "anchor", "bottom-right").to_owned(),
            shadow: str_field(cfg, "shadow", "medium").to_owned(),
            scale: scale.to_bits(),
            content,
            api: api_key(snapshot, kind),
        }
    }
}

/// Cached offscreen ring renderer. Repeated identical keys do not reshape or repaint.
pub struct RingRenderer {
    text: Rc<RefCell<TextRenderer>>,
    cached: [Option<(RingDrawKey, Option<Pixmap>)>; 2],
    generation: u64,
}

impl RingRenderer {
    /// Create a renderer with family-limited text loading.
    ///
    /// # Errors
    /// Returns an error if the initial font cannot be loaded.
    pub fn new() -> std::io::Result<Self> {
        Ok(Self::with_text(Rc::new(RefCell::new(TextRenderer::new()?))))
    }
    /// Create a ring renderer sharing an already loaded font system.
    #[must_use]
    pub fn with_text(text: Rc<RefCell<TextRenderer>>) -> Self {
        Self {
            text,
            cached: [None, None],
            generation: 0,
        }
    }
    /// Free the pixel storage once it has been uploaded; the next render repaints.
    pub fn release_pixmaps(&mut self) {
        for (_, pixmap) in self.cached.iter_mut().flatten() {
            *pixmap = None;
        }
    }
    /// Number of actual repaints since creation.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }
    /// Render or retrieve the cached ring. Returns `None` for invalid scale or allocation failure.
    pub fn render(
        &mut self,
        snapshot: &Value,
        kind: RingKind,
        card_open: bool,
        scale: f32,
    ) -> Option<&Pixmap> {
        let key = RingDrawKey::new(snapshot, kind, card_open, scale);
        let slot = match kind {
            RingKind::Context => 0,
            RingKind::Quota => 1,
        };
        if self.cached[slot]
            .as_ref()
            .is_none_or(|(previous, pixmap)| *previous != key || pixmap.is_none())
        {
            let (width, height, ring, card) = geometry(snapshot, kind, card_open);
            let mut pixmap = render::pixmap(width, height, scale)?;
            let mut renderer = self.text.borrow_mut();
            draw_badge(
                &mut renderer,
                &mut pixmap,
                snapshot,
                kind,
                (ring.0 + 38.0, ring.1 + 38.0),
                scale,
            );
            if let Some(card) = card {
                draw_card(&mut renderer, &mut pixmap, snapshot, kind, card, scale);
            }
            drop(renderer);
            self.cached[slot] = Some((key, Some(pixmap)));
            self.generation = self.generation.saturating_add(1);
        }
        self.cached[slot]
            .as_ref()
            .and_then(|(_, pixmap)| pixmap.as_ref())
    }
}

/// Logical dimensions and input-sensitive ring/card rectangles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RingGeometry {
    /// Logical surface width.
    pub width: i32,
    /// Logical surface height.
    pub height: i32,
    /// Ring input rectangle `(x, y, width, height)`.
    pub ring: (i32, i32, i32, i32),
    /// Optional card input rectangle `(x, y, width, height)`.
    pub card: Option<(i32, i32, i32, i32)>,
}

/// Height of the API estimate rows.
fn api_height(rows: &[String]) -> i32 {
    i32::try_from(rows.len()).map_or(0, |count| count * 16 + 4)
}

/// Calculate ring geometry using the same anchor and quota-row rules as the legacy overlay.
#[must_use]
pub fn ring_geometry(snapshot: &Value, kind: RingKind, open: bool) -> RingGeometry {
    let count = snapshot["quota"]["pools"].as_array().map_or(0, Vec::len);
    let card_height = if kind == RingKind::Context {
        150
    } else {
        (52_i32.saturating_add(i32::try_from(count).unwrap_or(i32::MAX).saturating_mul(42)))
            .max(100)
    };
    // The context card has spare room below its last row.
    let spare = if kind == RingKind::Context { 24 } else { 0 };
    let api_height = api_rows(snapshot, kind).map_or(0, |rows| api_height(&rows) - spare);
    let card_height = card_height.saturating_add(api_height);
    let (width, height) = if open {
        (
            RING_CARD_W + 2 * RING_SHADOW_PAD,
            RING_CELL
                .saturating_add(RING_CARD_GAP)
                .saturating_add(card_height)
                .saturating_add(RING_SHADOW_PAD),
        )
    } else {
        (RING_CELL, RING_CELL)
    };
    let anchor = str_field(&snapshot["overlayConfig"], "anchor", "bottom-right");
    let inset = (RING_CELL - RING_BADGE) / 2;
    let x = if anchor.ends_with("right") {
        width - RING_CELL + inset
    } else {
        inset
    };
    let y = if anchor.starts_with("bottom") {
        height - RING_CELL + inset
    } else {
        inset
    };
    let ring = (x, y, RING_BADGE, RING_BADGE);
    let card = open.then_some((
        RING_SHADOW_PAD,
        if anchor.starts_with("bottom") {
            RING_SHADOW_PAD
        } else {
            RING_CELL + RING_CARD_GAP
        },
        RING_CARD_W,
        card_height,
    ));
    RingGeometry {
        width,
        height,
        ring,
        card,
    }
}

type BoxRect = (f32, f32, f32, f32);
#[expect(
    clippy::cast_precision_loss,
    reason = "ring geometry uses bounded logical pixel dimensions"
)]
fn geometry(snapshot: &Value, kind: RingKind, open: bool) -> (i32, i32, BoxRect, Option<BoxRect>) {
    let geometry = ring_geometry(snapshot, kind, open);
    let as_f32 = |(x, y, w, h): (i32, i32, i32, i32)| (x as f32, y as f32, w as f32, h as f32);
    (
        geometry.width,
        geometry.height,
        as_f32(geometry.ring),
        geometry.card.map(as_f32),
    )
}

fn text(
    renderer: &mut TextRenderer,
    pixmap: &mut Pixmap,
    value: &str,
    xy: (f32, f32),
    spec: (f32, f32, bool, u16),
    rgba: [u8; 4],
    scale: f32,
) {
    render::text(
        renderer,
        pixmap,
        value,
        xy,
        TextStyle {
            width: spec.0,
            size: spec.1,
            center: spec.2,
            weight: spec.3,
            lines: 1,
            scale,
        },
        rgba,
    );
}

fn percent_label(percent: Option<f64>) -> String {
    percent.map_or_else(|| "–".into(), |p| format!("{:.0}%", p.clamp(0.0, 100.0)))
}

type Stops = &'static [(f32, [u8; 3])];

const GEMINI_STOPS: Stops = &[
    (0.0, [0x42, 0x85, 0xf4]),
    (0.25, [0x88, 0x71, 0xef]),
    (0.48, [0xed, 0x58, 0x56]),
    (0.70, [0xfb, 0xbc, 0x04]),
    (1.0, [0x34, 0xb5, 0x78]),
];
const CLAUDE_STOPS: Stops = &[(0.0, [0xea, 0xa1, 0x7c]), (1.0, [0xdf, 0x88, 0x75])];
const LOW_STOPS: Stops = &[(0.0, [0xbe, 0x39, 0x4e]), (1.0, [0xf4, 0x7f, 0x7e])];
const PLAIN_STOPS: Stops = &[(0.0, [0x8a, 0xb5, 0xf7]), (1.0, [0x8a, 0xb5, 0xf7])];
/// Percentage below which the red override replaces the provider color.
const LOW_PERCENT: f64 = 20.0;

fn pool_stops(pool: &Value, percent: Option<f64>, low: bool) -> Stops {
    // The unrounded fraction decides, as upstream does; 19.6% is low although it reads 20%.
    let exact = number(pool, "fraction").map(|f| f * 100.0).or(percent);
    if low || exact.is_some_and(|p| p < LOW_PERCENT) {
        return LOW_STOPS;
    }
    match pool.get("provider").and_then(Value::as_str) {
        Some("gemini") => GEMINI_STOPS,
        Some("claude") => CLAUDE_STOPS,
        _ => PLAIN_STOPS,
    }
}

/// A horizontal gradient over `left..right` in logical pixels.
fn gradient(stops: Stops, left: f32, right: f32) -> Paint<'static> {
    let solid = |[r, g, b]: [u8; 3]| Color::from_rgba8(r, g, b, 255);
    let mut paint = Paint::default();
    paint.set_color(solid(stops[0].1));
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(left, 0.0),
        Point::from_xy(right, 0.0),
        stops
            .iter()
            .map(|(at, rgb)| GradientStop::new(*at, solid(*rgb)))
            .collect(),
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        paint.shader = shader;
    }
    paint
}

/// Segment count of a pool's meter; `0` for a continuous bar.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is clamped to 0..=20 first"
)]
fn segment_count(pool: &Value) -> u16 {
    number(&pool["meter"], "segments")
        .filter(|n| *n >= 2.0)
        .map_or(0, |n| n.min(20.0) as u16)
}

/// Today's floor, only when it lies strictly inside the bar.
#[expect(clippy::cast_possible_truncation, reason = "the value is inside 0..1")]
fn floor_mark(pool: &Value) -> Option<f32> {
    number(&pool["meter"], "expected")
        .filter(|e| *e > 0.0 && *e < 1.0)
        .map(|e| e as f32)
}

fn segment_gap(segments: u16) -> f32 {
    if segments <= 10 { 2.0 } else { 1.0 }
}

/// Open arc of `radius` from `start` to `end`, as fractions of a clockwise turn from the top.
fn arc_span(center: (f32, f32), radius: f32, start: f32, end: f32) -> Option<Path> {
    let mut path = PathBuilder::new();
    for index in 0_u16..=32 {
        let turn = start + (end - start) * f32::from(index) / 32.0;
        let (x, y) = polar(center, radius, turn);
        if index == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    path.finish()
}

fn polar((cx, cy): (f32, f32), radius: f32, turn: f32) -> (f32, f32) {
    let angle = turn * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    (cx + radius * angle.cos(), cy + radius * angle.sin())
}

fn stroke_with(pixmap: &mut Pixmap, path: &Path, paint: &Paint<'_>, round: bool, scale: f32) {
    let stroke = Stroke {
        width: 5.0,
        line_cap: if round { LineCap::Round } else { LineCap::Butt },
        ..Stroke::default()
    };
    let transform = Transform::from_scale(scale, scale);
    pixmap.stroke_path(path, paint, &stroke, transform, None);
}

/// A thin radial mark across the ring at today's floor.
fn draw_floor_mark(pixmap: &mut Pixmap, center: (f32, f32), expected: f32, scale: f32) {
    let (from, to) = (polar(center, 23.0, expected), polar(center, 31.0, expected));
    let mut mark = PathBuilder::new();
    mark.move_to(from.0, from.1);
    mark.line_to(to.0, to.1);
    if let Some(path) = mark.finish() {
        let white = render::color([1.0, 1.0, 1.0], 1.0);
        render::stroke(pixmap, &path, white, 1.5, false, scale);
    }
}

/// Track and value arc of the badge, cut into radial blocks when segmented.
fn draw_ring_arc(
    pixmap: &mut Pixmap,
    center: (f32, f32),
    fraction: f32,
    segments: u16,
    paint: &Paint<'_>,
    scale: f32,
) {
    const RADIUS: f32 = 27.0;
    let mut track = Paint::default();
    track.set_color(render::color([0.27, 0.30, 0.36], 1.0));
    if segments < 2 {
        if let Some(path) = render::circle(center.0, center.1, RADIUS) {
            stroke_with(pixmap, &path, &track, true, scale);
        }
        if fraction > 0.0
            && let Some(path) = render::arc(center.0, center.1, RADIUS, fraction * 100.0)
        {
            stroke_with(pixmap, &path, paint, true, scale);
        }
        return;
    }
    let half_gap = segment_gap(segments) / 2.0 / (std::f32::consts::TAU * RADIUS);
    for index in 0..segments {
        let start = f32::from(index) / f32::from(segments) + half_gap;
        let end = f32::from(index + 1) / f32::from(segments) - half_gap;
        if let Some(path) = arc_span(center, RADIUS, start, end) {
            stroke_with(pixmap, &path, &track, false, scale);
        }
        if fraction > start
            && let Some(path) = arc_span(center, RADIUS, start, end.min(fraction))
        {
            stroke_with(pixmap, &path, paint, false, scale);
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "percent is clamped to 0..=100 before rendering"
)]
fn draw_badge(
    renderer: &mut TextRenderer,
    pixmap: &mut Pixmap,
    snapshot: &Value,
    kind: RingKind,
    center: (f32, f32),
    scale: f32,
) {
    let (cx, cy) = center;
    let cfg = &snapshot["overlayConfig"];
    let context = &snapshot["context"];
    let quota = &snapshot["quota"];
    let available = bool_field(context, "available", false);
    let percent = match kind {
        RingKind::Context if available => number(context, "percent"),
        RingKind::Quota => number(&quota["selected"], "percent"),
        RingKind::Context => None,
    };
    let selected = &quota["selected"];
    let low = bool_field(quota, "lowQuota", false);
    let stops = match kind {
        RingKind::Context => &[(0.0, [0x8c, 0xe3, 0xe6]), (1.0, [0x8c, 0xe3, 0xe6])][..],
        RingKind::Quota => pool_stops(selected, percent, low),
    };
    let paint = gradient(stops, cx - 29.5, cx + 29.5);
    let (segments, floor) = match kind {
        RingKind::Context => (0, None),
        RingKind::Quota => (segment_count(selected), floor_mark(selected)),
    };
    let shadow = shadow::preset(str_field(cfg, "shadow", "medium"));
    shadow::draw_circle_shadow(
        pixmap,
        center,
        31.0,
        shadow,
        Transform::from_scale(scale, scale),
    );
    if let Some(path) = render::circle(cx, cy, 31.0) {
        render::fill(
            pixmap,
            &path,
            render::color([22.0 / 255.0, 26.0 / 255.0, 35.0 / 255.0], 1.0),
            scale,
        );
        render::stroke(
            pixmap,
            &path,
            render::color([75.0 / 255.0, 82.0 / 255.0, 101.0 / 255.0], 1.0),
            1.0,
            false,
            scale,
        );
    }
    let fraction = percent.map_or(0.0, |p| (p.clamp(0.0, 100.0) / 100.0) as f32);
    draw_ring_arc(pixmap, center, fraction, segments, &paint, scale);
    if segments < 2
        && let Some(path) = render::circle(cx, cy - 27.0, 2.5)
    {
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::from_scale(scale, scale),
            None,
        );
    }
    if let Some(expected) = floor {
        draw_floor_mark(pixmap, center, expected, scale);
    }
    let label = percent_label(percent);
    let value = if kind == RingKind::Context
        && available
        && str_field(cfg, "ctxReadout", "percent") == "tokens"
    {
        context
            .get("usedText")
            .and_then(Value::as_str)
            .unwrap_or(&label)
    } else {
        &label
    };
    text(
        renderer,
        pixmap,
        value,
        (cx - 25.0, cy - 14.0),
        (50.0, 14.0, true, 700),
        [242, 247, 252, 255],
        scale,
    );
    text(
        renderer,
        pixmap,
        if kind == RingKind::Context {
            "CTX"
        } else {
            "Quota"
        },
        (cx - 25.0, cy + 3.0),
        (50.0, 9.5, true, 400),
        [179, 189, 204, 255],
        scale,
    );
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "percentage is clamped to valid drawing range"
)]
fn progress(
    pixmap: &mut Pixmap,
    xy: (f32, f32),
    width: f32,
    percent: Option<f64>,
    segments: u16,
    paint: &Paint<'_>,
    scale: f32,
) {
    let value = percent.unwrap_or(0.0).clamp(0.0, 100.0) as f32;
    let filled = xy.0 + width * value / 100.0;
    let count = segments.max(1);
    let gap = if segments < 2 {
        0.0
    } else {
        segment_gap(segments)
    };
    let step = width / f32::from(count);
    for index in 0..count {
        let left = xy.0 + step * f32::from(index) + if index > 0 { gap / 2.0 } else { 0.0 };
        let right =
            xy.0 + step * f32::from(index + 1) - if index + 1 < count { gap / 2.0 } else { 0.0 };
        if let Some(path) = render::rect(left, xy.1, right - left, 4.0) {
            render::fill(pixmap, &path, render::color([0.25, 0.28, 0.34], 1.0), scale);
        }
        if let Some(path) = render::rect(left, xy.1, right.min(filled) - left, 4.0) {
            pixmap.fill_path(
                &path,
                paint,
                FillRule::Winding,
                Transform::from_scale(scale, scale),
                None,
            );
        }
    }
}

fn draw_card(
    renderer: &mut TextRenderer,
    pixmap: &mut Pixmap,
    snapshot: &Value,
    kind: RingKind,
    area: BoxRect,
    scale: f32,
) {
    let (x, y, width, height) = area;
    let cfg = &snapshot["overlayConfig"];
    let labels = &snapshot["labels"];
    if let Some(rect) = Rect::from_xywh(x + 1.0, y + 1.0, width - 2.0, height - 2.0) {
        shadow::draw_rounded_shadow(
            pixmap,
            rect,
            12.0,
            shadow::preset(str_field(cfg, "shadow", "medium")),
            Transform::from_scale(scale, scale),
        );
    }
    if let Some(path) = render::rounded(x + 1.0, y + 1.0, width - 2.0, height - 2.0, 12.0) {
        render::fill(pixmap, &path, render::color([0.09, 0.11, 0.15], 1.0), scale);
        render::stroke(
            pixmap,
            &path,
            render::color([0.29, 0.32, 0.39], 1.0),
            1.0,
            false,
            scale,
        );
    }
    let title = if kind == RingKind::Context {
        str_field(labels, "ctxCardTitle", "Context")
    } else {
        str_field(labels, "quotaCardTitle", "Quota")
    };
    text(
        renderer,
        pixmap,
        title,
        (x + 12.0, y + 8.0),
        (width - 24.0, 13.0, false, 700),
        [242, 247, 252, 255],
        scale,
    );
    if kind == RingKind::Context {
        draw_context_rows(renderer, pixmap, snapshot, area, scale);
    } else {
        draw_quota_rows(renderer, pixmap, &snapshot["quota"], labels, area, scale);
    }
    draw_api_rows(renderer, pixmap, snapshot, kind, area, scale);
}

/// The API estimate rows: cost, then savings with the cache hit rate, then any unpriced calls.
#[must_use]
pub fn api_rows(snapshot: &Value, kind: RingKind) -> Option<Vec<String>> {
    let estimate = api_estimate(snapshot, kind)?;
    let labels = &snapshot["labels"];
    let mut cost = format!("API {}", format_usd(number(estimate, "costUsd")));
    if kind == RingKind::Quota {
        cost = format!("{} · {cost}", str_field(estimate, "name", ""));
    }
    let saved = str_field(labels, "apiSaved", "Saved {amount}")
        .replace("{amount}", &format_usd(number(estimate, "savingsUsd")));
    let hits = str_field(labels, "apiCacheHits", "Cache hits");
    let rate =
        number(estimate, "hitRate").map_or_else(|| "–".into(), |r| format!("{:.0}%", r * 100.0));
    let mut rows = vec![cost, format!("{saved} · {hits} {rate}")];
    let unpriced = estimate["unpricedCalls"].as_u64().unwrap_or(0);
    if unpriced > 0 {
        rows.push(format!("+{unpriced} unpriced"));
    }
    Some(rows)
}

/// Draw the API estimate rows in the space reserved at the bottom of the card.
#[expect(
    clippy::cast_precision_loss,
    reason = "at most three rows of fixed height"
)]
fn draw_api_rows(
    renderer: &mut TextRenderer,
    pixmap: &mut Pixmap,
    snapshot: &Value,
    kind: RingKind,
    area: BoxRect,
    scale: f32,
) {
    let Some(rows) = api_rows(snapshot, kind) else {
        return;
    };
    let (x, y, width, height) = area;
    let top = y + height - api_height(&rows) as f32 - 6.0;
    for (row, offset) in rows.iter().zip([0.0, 16.0, 32.0]) {
        text(
            renderer,
            pixmap,
            row,
            (x + 12.0, top + offset),
            (width - 24.0, 10.0, false, 400),
            [242, 247, 252, 255],
            scale,
        );
    }
}

fn draw_context_rows(
    renderer: &mut TextRenderer,
    pixmap: &mut Pixmap,
    snapshot: &Value,
    area: BoxRect,
    scale: f32,
) {
    let (x, y, width, _) = area;
    let context = &snapshot["context"];
    let labels = &snapshot["labels"];
    if !bool_field(context, "available", false) {
        text(
            renderer,
            pixmap,
            str_field(labels, "noData", "No data"),
            (x + 12.0, y + 36.0),
            (width - 24.0, 11.0, false, 400),
            [242, 247, 252, 255],
            scale,
        );
        return;
    }
    let model = snapshot
        .get("modelName")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| str_field(context, "modelName", ""));
    text(
        renderer,
        pixmap,
        model,
        (x + 12.0, y + 32.0),
        (width - 24.0, 11.0, false, 400),
        [242, 247, 252, 255],
        scale,
    );
    let usage = format!(
        "{} / {}",
        str_field(context, "usedText", "?"),
        str_field(context, "limitText", "?")
    );
    text(
        renderer,
        pixmap,
        &usage,
        (x + 12.0, y + 55.0),
        (width - 24.0, 11.0, false, 400),
        [242, 247, 252, 255],
        scale,
    );
    let pct = number(context, "percent");
    let paint = gradient(PLAIN_STOPS, x + 12.0, x + width - 12.0);
    progress(
        pixmap,
        (x + 12.0, y + 78.0),
        width - 24.0,
        pct,
        0,
        &paint,
        scale,
    );
    if let Some(pct) = pct {
        text(
            renderer,
            pixmap,
            &format!("{pct:.0}%"),
            (x + width - 60.0, y + 86.0),
            (48.0, 9.0, true, 400),
            [138, 181, 247, 255],
            scale,
        );
    }
    if let Some(hit) = context.get("cacheHitPct").filter(|v| !v.is_null()) {
        let text_value = format!("{}: {}%", str_field(labels, "cacheHit", "Cache"), hit);
        text(
            renderer,
            pixmap,
            &text_value,
            (x + 12.0, y + 96.0),
            (width - 24.0, 10.0, false, 400),
            [138, 181, 247, 255],
            scale,
        );
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "pool counts are bounded by display size"
)]
fn draw_quota_rows(
    renderer: &mut TextRenderer,
    pixmap: &mut Pixmap,
    quota: &Value,
    labels: &Value,
    area: BoxRect,
    scale: f32,
) {
    let (x, y, width, _) = area;
    let pools = quota.get("pools").and_then(Value::as_array);
    if pools.is_none_or(Vec::is_empty) {
        text(
            renderer,
            pixmap,
            str_field(labels, "noData", "No data"),
            (x + 12.0, y + 36.0),
            (width - 24.0, 11.0, false, 400),
            [242, 247, 252, 255],
            scale,
        );
        return;
    }
    let selected = quota["selected"].get("id");
    for (i, pool) in pools.into_iter().flatten().enumerate() {
        let py = y + 34.0 + i as f32 * 42.0;
        let pct = number(pool, "percent");
        let value = format!(
            "{}  {}",
            str_field(pool, "id", ""),
            pct.map_or_else(|| "–".into(), |p| format!("{p:.0}%"))
        );
        // A faint sub-card keeps each pool's three lines together.
        if let Some(path) = render::rounded(x + 7.0, py - 3.0, width - 14.0, 40.0, 6.0) {
            let shade = render::color([0.13, 0.15, 0.20], 1.0);
            render::fill(pixmap, &path, shade, scale);
        }
        let color = if pool.get("id") == selected {
            [138, 181, 247, 255]
        } else {
            [230, 235, 242, 255]
        };
        text(
            renderer,
            pixmap,
            &value,
            (x + 12.0, py),
            (width - 24.0, 10.0, false, 400),
            color,
            scale,
        );
        let bar = (x + 12.0, py + 16.0);
        let paint = gradient(pool_stops(pool, pct, false), bar.0, bar.0 + width - 24.0);
        progress(
            pixmap,
            bar,
            width - 24.0,
            pct,
            segment_count(pool),
            &paint,
            scale,
        );
        if let Some(expected) = floor_mark(pool)
            && let Some(path) =
                render::rect(bar.0 + (width - 24.0) * expected - 0.5, py + 14.0, 1.0, 8.0)
        {
            render::fill(pixmap, &path, render::color([1.0, 1.0, 1.0], 1.0), scale);
        }
        text(
            renderer,
            pixmap,
            str_field(pool, "countdown", ""),
            (x + 12.0, py + 23.0),
            (width - 24.0, 9.0, false, 400),
            [179, 189, 204, 255],
            scale,
        );
        let status = str_field(&pool["meter"], "status", "");
        if !status.is_empty() {
            draw_pace(
                renderer,
                pixmap,
                status,
                (x + width - 12.0, py + 23.0),
                scale,
            );
        }
    }
}

/// The pace badge, right-aligned on the countdown row.
fn draw_pace(
    renderer: &mut TextRenderer,
    pixmap: &mut Pixmap,
    status: &str,
    (right, top): (f32, f32),
    scale: f32,
) {
    let style = TextStyle {
        width: 120.0,
        size: 9.0,
        center: false,
        weight: 700,
        lines: 1,
        scale,
    };
    let width = renderer.layout(status, style).width() / scale;
    render::text(
        renderer,
        pixmap,
        status,
        (right - width.ceil(), top),
        style,
        [242, 247, 252, 255],
    );
}

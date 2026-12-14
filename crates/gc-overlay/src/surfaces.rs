//! Compositor-independent overlay surface geometry and input regions.
//!
//! Logical rectangles use the same coordinates as the legacy overlay. Buffer sizes
//! use the HUD renderer's device-pixel rounding; subsurface geometry stays logical.

use std::{collections::HashMap, hash::Hash};

use serde_json::Value;

use crate::geometry::{self, EDGE_DOCK_TOLERANCE, SPRITE_TOP};
use crate::rings::{RingKind, ring_geometry};
use crate::shadow;
use crate::sprite::sprite_dimensions;

/// Logical rectangle `(x, y, width, height)`.
pub type Rect = (i32, i32, i32, i32);

/// Layer-shell anchors; exactly one horizontal and one vertical edge are selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Anchor {
    /// Anchor the top edge rather than the bottom edge.
    pub top: bool,
    /// Anchor the right edge rather than the left edge.
    pub right: bool,
}

/// Layer-shell layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// Normal overlay layer.
    Top,
    /// Above the top layer.
    Overlay,
}

/// Whether applying `new` over `old` needs a fresh layer surface. Only hiding
/// does; layer, anchor, margin and size changes keep the surface.
#[must_use]
pub const fn replaces_surface(old: &Window, new: &Window) -> bool {
    old.visible && !new.visible
}

/// Geometry and input for one layer-shell window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    /// Stable layer-shell namespace.
    pub namespace: &'static str,
    /// Logical size.
    pub size: (i32, i32),
    /// Pixel buffer size.
    pub buffer_size: (u32, u32),
    /// The two active anchors.
    pub anchor: Anchor,
    /// Horizontal and vertical margins on the active edges.
    pub margins: (i32, i32),
    /// Layer-shell stacking layer.
    pub layer: Layer,
    /// Whether the layer should be mapped.
    pub visible: bool,
    /// Logical input rectangles, excluding all shadow padding.
    pub input: Vec<Rect>,
}

/// Source and placement of the sprite viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpritePlacement {
    /// Visible input rectangle in parent coordinates, truncated as in Python.
    pub visible: Rect,
    /// Integer subsurface destination in parent coordinates.
    pub destination: Rect,
    /// Source rectangle in original buffer pixels for `wp_viewport.set_source`.
    pub source: (f64, f64, f64, f64),
    /// The untrimmed sprite's logical display size.
    pub untrimmed_size: (i32, i32),
    /// Shadow logical rectangle relative to the character surface, if enabled.
    pub shadow: Option<Rect>,
}

/// Named interactive rectangles of the character window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hits {
    /// Visible sprite.
    pub sprite: Option<Rect>,
    /// Speech bubble including its tail.
    pub bubble: Option<Rect>,
    /// Toy label.
    pub toy: Option<Rect>,
}

impl Hits {
    /// The rectangles that form the input region.
    #[must_use]
    pub fn regions(&self) -> Vec<Rect> {
        [self.sprite, self.bubble, self.toy]
            .into_iter()
            .flatten()
            .collect()
    }
}

/// Geometry for all three independently mapped windows.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceLayout {
    /// HUD layer surface.
    pub character: Window,
    /// Named character hit boxes.
    pub hits: Hits,
    /// Context ring layer surface.
    pub context: Window,
    /// Quota ring layer surface.
    pub quota: Window,
    /// Sprite placement, absent when no decoded frame is available.
    pub sprite: Option<SpritePlacement>,
    /// Whether the bubble is at the desktop's right edge.
    pub edge_docked: bool,
    /// Right edge in character-local coordinates, when known.
    pub edge_right_x: Option<i32>,
}

/// Inputs not present in the engine snapshot.
#[derive(Debug, Clone, Copy)]
pub struct LayoutOptions {
    /// Current output logical dimensions, or `None` before an output is known.
    pub output: Option<(i32, i32)>,
    /// Device scale; must be finite and positive.
    pub scale: f64,
    /// Decoded frame dimensions; `None` means no sprite is ready.
    pub frame_size: Option<(i32, i32)>,
    /// Whether click-mode rings are revealed.
    pub rings_revealed: bool,
    /// Whether the context card is open.
    pub context_card: bool,
    /// Whether the quota card is open.
    pub quota_card: bool,
    /// Live margins of a dragged window, ordered character, context, quota.
    pub drag_margins: [Option<(i32, i32)>; 3],
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            output: None,
            scale: 1.0,
            frame_size: None,
            rings_revealed: false,
            context_card: false,
            quota_card: false,
            drag_margins: [None; 3],
        }
    }
}

fn string<'a>(v: &'a Value, key: &str, default: &'a str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or(default)
}
fn boolean(v: &Value, key: &str, default: bool) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(default)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "input values are finite and bounded before conversion"
)]
fn integer(v: &Value, default: i32) -> i32 {
    v.as_f64()
        .filter(|n| n.is_finite() && *n >= -1_000_000.0 && *n <= 1_000_000.0)
        .map_or(default, |n| n.trunc() as i32)
}
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "positive finite dimensions are checked before conversion"
)]
fn buffer_size(size: (i32, i32), scale: f64) -> Option<(u32, u32)> {
    let pixel = |value: i32| {
        let px = (f64::from(value) * scale).round_ties_even().max(1.0);
        (px.is_finite() && px <= f64::from(u32::MAX)).then_some(px as u32)
    };
    Some((pixel(size.0)?, pixel(size.1)?))
}
#[expect(
    clippy::cast_possible_truncation,
    reason = "coordinates are bounded by the validated configuration and logical surface"
)]
fn rounded(value: f64) -> i32 {
    value.round_ties_even() as i32
}
#[expect(
    clippy::cast_possible_truncation,
    reason = "coordinates are bounded by validated geometry"
)]
fn truncated(value: f64) -> i32 {
    value.trunc() as i32
}

fn mode(cfg: &Value, kind: RingKind) -> &str {
    let (display, legacy) = match kind {
        RingKind::Context => ("ctxRingDisplay", "showCtx"),
        RingKind::Quota => ("quotaRingDisplay", "showQuota"),
    };
    match cfg.get(display).and_then(Value::as_str) {
        Some(value @ ("always" | "click" | "hidden")) => value,
        _ if boolean(cfg, legacy, true) => "always",
        _ => "hidden",
    }
}

/// Compute surface geometry from a validated controller snapshot.
///
/// Returns `None` for an invalid scale or unrepresentable pixel dimensions. The
/// supplied frame size must be the actual decoded image dimensions, not pose metadata.
#[must_use]
pub fn layout(snapshot: &Value, options: LayoutOptions) -> Option<SurfaceLayout> {
    if !options.scale.is_finite() || options.scale <= 0.0 {
        return None;
    }
    let cfg = &snapshot["overlayConfig"];
    let pose = &snapshot["poseLayout"];
    let size = integer(&cfg["size"], 220).clamp(120, 480);
    let src_width = integer(&pose["srcWidth"], 392).max(1);
    let src_height = integer(&pose["srcHeight"], 252).max(1);
    let (sprite_width, _) = sprite_dimensions(f64::from(size), src_width, src_height, None);
    let width = geometry::overlay_width(rounded(sprite_width));
    let height = geometry::overlay_height(size);
    let anchor_str = string(cfg, "anchor", "bottom-right");
    let anchor = Anchor {
        top: anchor_str.starts_with("top"),
        right: anchor_str.ends_with("right"),
    };
    let layer = if string(cfg, "layer", "top") == "overlay" {
        Layer::Overlay
    } else {
        Layer::Top
    };
    let margins = geometry::clamp_overlay_margins(
        (
            f64::from(integer(&cfg["marginX"], 24)),
            f64::from(integer(&cfg["marginY"], 24)),
        ),
        anchor_str,
        (width, height),
        options.output,
    );
    let margins =
        options.drag_margins[0].unwrap_or_else(|| (rounded(margins.0), rounded(margins.1)));
    let (docked, edge) = geometry::right_edge_metrics(
        margins.0,
        anchor_str,
        width,
        options.output,
        EDGE_DOCK_TOLERANCE,
    );
    let overall_visible = boolean(snapshot, "characterVisible", false);
    let show_character = boolean(cfg, "showCharacter", true);
    let visible = overall_visible && show_character;
    let sprite = options
        .frame_size
        .filter(|(w, h)| *w > 0 && *h > 0)
        .filter(|_| {
            snapshot
                .get("framePath")
                .and_then(Value::as_str)
                .is_some_and(|p| !p.is_empty())
        })
        .map(|frame| sprite_placement(frame, size, width, pose, cfg, docked, edge));
    let hits = character_hits(snapshot, (width, size), sprite, visible);
    let input = hits.regions();
    let character = Window {
        namespace: "gemini-chan-overlay",
        size: (width, height),
        buffer_size: buffer_size((width, height), options.scale)?,
        anchor,
        margins,
        layer,
        visible,
        input,
    };
    let context = ring_window(
        snapshot,
        &character,
        RingKind::Context,
        options.context_card,
        options.rings_revealed && show_character,
        overall_visible,
        options,
    )?;
    let quota = ring_window(
        snapshot,
        &character,
        RingKind::Quota,
        options.quota_card,
        options.rings_revealed && show_character,
        overall_visible,
        options,
    )?;
    Some(SurfaceLayout {
        character,
        hits,
        context,
        quota,
        sprite,
        edge_docked: docked,
        edge_right_x: edge,
    })
}

fn character_hits(
    snapshot: &Value,
    dimensions: (i32, i32),
    sprite: Option<SpritePlacement>,
    visible: bool,
) -> Hits {
    let mut hits = Hits::default();
    if !visible {
        return hits;
    }
    let (width, size) = dimensions;
    hits.sprite = sprite.map(|sprite| sprite.visible);
    if boolean(&snapshot["overlayConfig"], "showBubble", true)
        && snapshot["bubble"]["text"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    {
        let (x, y, w, h) = geometry::bubble_rect(width);
        hits.bubble = Some((x, y, w, h + 10));
    }
    if snapshot["toy"]["kind"]
        .as_str()
        .is_some_and(|s| !s.is_empty())
    {
        hits.toy = Some(((width - 92).div_euclid(2), SPRITE_TOP + size + 2, 92, 16));
    }
    hits
}

fn sprite_placement(
    frame: (i32, i32),
    size: i32,
    width: i32,
    pose: &Value,
    cfg: &Value,
    docked: bool,
    edge: Option<i32>,
) -> SpritePlacement {
    let (draw_w, draw_h) =
        sprite_dimensions(f64::from(size), frame.0, frame.1, Some(f64::from(width)));
    let ratio = pose
        .get("clipRightRatio")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
        .clamp(0.0, 0.95);
    let visible_w = draw_w * (1.0 - ratio);
    let x = (f64::from(width) - draw_w).div_euclid(2.0);
    let y = f64::from(SPRITE_TOP) + (f64::from(size) - draw_h).div_euclid(2.0);
    let right = string(pose, "align", "") == "right";
    let sx = sprite_left(right, docked, edge, x, draw_w, visible_w);
    let visible = (
        truncated(sx),
        truncated(y),
        truncated(visible_w).max(1),
        truncated(draw_h).max(1),
    );
    let destination = (
        rounded(sx),
        rounded(y),
        rounded(visible_w).max(1),
        rounded(draw_h).max(1),
    );
    let source = (
        0.0,
        0.0,
        f64::from(frame.0) * (1.0 - ratio),
        f64::from(frame.1),
    );
    let shadow = shadow::preset(string(cfg, "shadow", "medium")).map(|preset| {
        let pad = i32::try_from(preset.radius + preset.offset_y).unwrap_or(0);
        let offset = i32::try_from(preset.offset_y).unwrap_or(0);
        (
            destination.0 - pad,
            destination.1 - pad + offset,
            destination.2 + pad + if ratio > 0.0 { 0 } else { pad },
            destination.3 + 2 * pad,
        )
    });
    SpritePlacement {
        visible,
        destination,
        source,
        untrimmed_size: (rounded(draw_w), rounded(draw_h)),
        shadow,
    }
}

/// Left edge of the visible sprite in character-local coordinates.
///
/// A docked right-aligned sprite ends at `edge`. Without a known edge it falls back
/// to ordinary right alignment, like the legacy overlay.
#[must_use]
pub fn sprite_left(
    right: bool,
    docked: bool,
    edge: Option<i32>,
    x: f64,
    draw_width: f64,
    visible_width: f64,
) -> f64 {
    match edge {
        Some(edge) if right && docked => f64::from(edge) - visible_width,
        _ if right => x + draw_width - visible_width,
        _ => x,
    }
}

fn ring_window(
    snapshot: &Value,
    character: &Window,
    kind: RingKind,
    open: bool,
    revealed: bool,
    overall_visible: bool,
    options: LayoutOptions,
) -> Option<Window> {
    let cfg = &snapshot["overlayConfig"];
    let anchor_str = string(cfg, "anchor", "bottom-right");
    let geometry = ring_geometry(snapshot, kind, open);
    let kind_str = if kind == RingKind::Context {
        "ctx"
    } else {
        "quota"
    };
    let key = if kind == RingKind::Context {
        "ctxPos"
    } else {
        "quotaPos"
    };
    let configured = &cfg[key];
    let default = geometry::default_ring_margins(
        kind_str,
        (
            f64::from(character.margins.0),
            f64::from(character.margins.1),
        ),
        character.size.0,
        geometry.width,
    );
    let margins = if configured.is_object() {
        (
            f64::from(integer(&configured["marginX"], rounded(default.0))),
            f64::from(integer(&configured["marginY"], rounded(default.1))),
        )
    } else {
        default
    };
    let visible_rect = geometry::ring_visible_rect(geometry.ring, geometry.card);
    let margins = geometry::clamp_ring_margins(
        margins,
        anchor_str,
        (geometry.width, geometry.height),
        visible_rect,
        options.output,
    );
    let margins = options.drag_margins[if kind == RingKind::Context { 1 } else { 2 }]
        .map_or(margins, |(x, y)| (f64::from(x), f64::from(y)));
    let visible = overall_visible
        && match mode(cfg, kind) {
            "always" => true,
            "click" => revealed,
            _ => false,
        };
    let mut input = Vec::new();
    if visible {
        input.push(geometry.ring);
        if let Some(card) = geometry.card {
            input.push(card);
        }
    }
    Some(Window {
        namespace: if kind == RingKind::Context {
            "gemini-chan-overlay-ctx"
        } else {
            "gemini-chan-overlay-quota"
        },
        size: (geometry.width, geometry.height),
        buffer_size: buffer_size((geometry.width, geometry.height), options.scale)?,
        anchor: character.anchor,
        margins: (rounded(margins.0), rounded(margins.1)),
        layer: character.layer,
        visible,
        input,
    })
}

/// Tracks the last region sent to one Wayland surface.
#[derive(Debug, Default)]
pub struct RegionTracker(Option<Vec<Rect>>);
impl RegionTracker {
    /// Record a region and return whether it must be sent to the compositor.
    pub fn update(&mut self, regions: &[Rect]) -> bool {
        if self.0.as_deref() == Some(regions) {
            false
        } else {
            self.0 = Some(regions.to_vec());
            true
        }
    }
    /// Force the next update, e.g. after recreating a surface.
    pub fn invalidate(&mut self) {
        self.0 = None;
    }
}

/// Fractional-scale denominator value meaning a scale of one.
pub const DEFAULT_SCALE120: u32 = 120;

/// Per-surface preferred scale and entered outputs, independent of Wayland types.
///
/// Only registered surfaces are tracked, so events for child surfaces do not
/// accumulate entries. Call [`Self::remove_surface`] when a surface is destroyed.
#[derive(Debug)]
pub struct SurfaceTracking<I, O> {
    surfaces: HashMap<I, (u32, Vec<O>)>,
}

impl<I, O> Default for SurfaceTracking<I, O> {
    fn default() -> Self {
        Self {
            surfaces: HashMap::new(),
        }
    }
}

impl<I: Eq + Hash, O: Clone + PartialEq> SurfaceTracking<I, O> {
    /// Start tracking a surface at the default scale.
    pub fn register(&mut self, id: I) {
        self.surfaces.insert(id, (DEFAULT_SCALE120, Vec::new()));
    }

    /// Forget a destroyed surface.
    pub fn remove_surface(&mut self, id: &I) {
        self.surfaces.remove(id);
    }

    /// Store a scale in units of 1/120; returns whether it changed.
    pub fn set_scale(&mut self, id: &I, scale120: u32) -> bool {
        match self.surfaces.get_mut(id) {
            Some((scale, _)) if scale120 > 0 && *scale != scale120 => {
                *scale = scale120;
                true
            }
            _ => false,
        }
    }

    /// Preferred scale of a surface, or the default for unknown surfaces.
    #[must_use]
    pub fn scale120(&self, id: &I) -> u32 {
        self.surfaces
            .get(id)
            .map_or(DEFAULT_SCALE120, |(scale, _)| *scale)
    }

    /// Outputs a surface is currently on, in the order it entered them.
    #[must_use]
    pub fn entered(&self, id: &I) -> &[O] {
        self.surfaces
            .get(id)
            .map_or(&[], |(_, outputs)| outputs.as_slice())
    }

    /// Record that a surface entered an output; returns whether it is new.
    pub fn enter(&mut self, id: &I, output: O) -> bool {
        match self.surfaces.get_mut(id) {
            Some((_, outputs)) if !outputs.contains(&output) => {
                outputs.push(output);
                true
            }
            _ => false,
        }
    }

    /// Record that a surface left an output; returns whether it was entered.
    pub fn leave(&mut self, id: &I, output: &O) -> bool {
        self.surfaces.get_mut(id).is_some_and(|(_, outputs)| {
            let before = outputs.len();
            outputs.retain(|old| old != output);
            outputs.len() != before
        })
    }

    /// Drop a removed output from every surface.
    pub fn remove_output(&mut self, output: &O) {
        for (_, outputs) in self.surfaces.values_mut() {
            outputs.retain(|old| old != output);
        }
    }

    /// Logical size of the first entered output with a known size, falling back
    /// to the first such output in `known`.
    #[must_use]
    pub fn output_size(
        &self,
        id: &I,
        known: impl IntoIterator<Item = O>,
        mut size_of: impl FnMut(&O) -> Option<(i32, i32)>,
    ) -> Option<(i32, i32)> {
        self.surfaces
            .get(id)
            .into_iter()
            .flat_map(|(_, outputs)| outputs.iter().cloned())
            .chain(known)
            .find_map(|output| size_of(&output))
    }
}

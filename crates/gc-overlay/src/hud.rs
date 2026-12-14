//! Character HUD: bubble, tail, heart and toy badge, without the sprite.

use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use serde_json::Value;
use tiny_skia::{
    FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, Rect, SpreadMode,
    Stroke, Transform,
};

use crate::geometry::{SPRITE_TOP, bubble_rect, overlay_height};
use crate::render;
use crate::shadow;
use crate::text::{TextLayout, TextRenderer, TextStyle};

/// Interactive HUD rectangles, without transparent shadow padding.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HudBoxes {
    /// Speech bubble and its tail.
    pub bubble: Option<(i32, i32, i32, i32)>,
    /// Toy label pill.
    pub toy: Option<(i32, i32, i32, i32)>,
}

/// Stable draw inputs, excluding unrelated snapshot fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HudDrawKey {
    width: i32,
    height: i32,
    size: i32,
    scale: u32,
    bubble: Option<(String, String)>,
    toy: Option<String>,
    shadow: String,
}

fn get_bool(value: &Value, field: &str, default: bool) -> bool {
    value.get(field).and_then(Value::as_bool).unwrap_or(default)
}
fn get_string<'a>(value: &'a Value, field: &str, default: &'a str) -> &'a str {
    value.get(field).and_then(Value::as_str).unwrap_or(default)
}
#[expect(
    clippy::cast_possible_truncation,
    reason = "finite values are checked against the i32 geometry range before truncation"
)]
fn size(snapshot: &Value) -> i32 {
    snapshot["overlayConfig"]["size"]
        .as_f64()
        .filter(|n| n.is_finite() && *n >= f64::from(i32::MIN) && *n <= f64::from(i32::MAX - 110))
        .map_or(220, |n| n as i32)
}

impl HudDrawKey {
    /// Construct the key from the visible HUD content and its device scale.
    #[must_use]
    pub fn new(snapshot: &Value, width: i32, height: i32, scale: f32) -> Self {
        let cfg = &snapshot["overlayConfig"];
        let bubble = &snapshot["bubble"];
        let character = get_bool(cfg, "showCharacter", true);
        let text = get_string(bubble, "text", "");
        let show_bubble = character && get_bool(cfg, "showBubble", true) && !text.is_empty();
        let toy = if character {
            snapshot["toy"]["kind"].as_str()
        } else {
            None
        };
        Self {
            width,
            height: height.max(overlay_height(size(snapshot))),
            size: size(snapshot),
            scale: scale.to_bits(),
            bubble: show_bubble
                .then(|| (text.to_owned(), get_string(bubble, "style", "").to_owned())),
            toy: toy.map(str::to_owned),
            shadow: get_string(cfg, "shadow", "medium").to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TextKey {
    value: String,
    width: u32,
    size: u32,
    weight: u16,
    lines: usize,
    center: bool,
    scale: u32,
}
impl TextKey {
    fn new(value: &str, style: TextStyle) -> Self {
        Self {
            value: value.to_owned(),
            width: style.width.to_bits(),
            size: style.size.to_bits(),
            weight: style.weight,
            lines: style.lines,
            center: style.center,
            scale: style.scale.to_bits(),
        }
    }
}

/// Reusable offscreen HUD renderer and bounded text-layout cache.
pub struct HudRenderer {
    text: Rc<RefCell<TextRenderer>>,
    layouts: VecDeque<(TextKey, TextLayout)>,
    layout_count: u64,
    generation: u64,
    cached: Option<(HudDrawKey, Option<Pixmap>, HudBoxes)>,
}

impl HudRenderer {
    /// Create a HUD renderer.
    ///
    /// # Errors
    /// Returns an error if the base font family cannot be loaded.
    pub fn new() -> std::io::Result<Self> {
        Ok(Self::with_text(Rc::new(RefCell::new(TextRenderer::new()?))))
    }
    /// Create a HUD renderer sharing an already loaded font system.
    #[must_use]
    pub fn with_text(text: Rc<RefCell<TextRenderer>>) -> Self {
        Self {
            text,
            layouts: VecDeque::new(),
            layout_count: 0,
            generation: 0,
            cached: None,
        }
    }
    /// Free the pixel storage once it has been uploaded; the next render repaints.
    pub fn release_pixmap(&mut self) {
        if let Some((_, pixmap, _)) = &mut self.cached {
            *pixmap = None;
        }
    }
    /// Number of actual HUD repaints.
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }
    /// Number of newly shaped text layouts.
    #[must_use]
    pub const fn layout_count(&self) -> u64 {
        self.layout_count
    }
    /// Interactive rectangles of the most recent HUD, if rendered.
    #[must_use]
    pub fn boxes(&self) -> Option<&HudBoxes> {
        self.cached.as_ref().map(|(_, _, boxes)| boxes)
    }

    fn draw_text(
        &mut self,
        pixmap: &mut Pixmap,
        value: &str,
        xy: (f32, f32),
        style: TextStyle,
        color: [u8; 4],
    ) {
        let key = TextKey::new(value, style);
        let entry = self
            .layouts
            .iter()
            .position(|(old, _)| *old == key)
            .and_then(|index| self.layouts.remove(index));
        let (key, mut layout) = entry.unwrap_or_else(|| {
            self.layout_count = self.layout_count.saturating_add(1);
            (key, self.text.borrow_mut().layout(value, style))
        });
        self.text.borrow_mut().draw(
            &mut layout,
            pixmap,
            xy.0 * style.scale,
            xy.1 * style.scale,
            color,
        );
        self.layouts.push_back((key, layout));
        if self.layouts.len() > 32 {
            self.layouts.pop_front();
        }
    }

    /// Render the HUD, reusing both the prior pixmap and text layouts when possible.
    /// Returns `None` for invalid dimensions/scale or allocation failure.
    pub fn render(
        &mut self,
        snapshot: &Value,
        width: i32,
        height: i32,
        scale: f32,
    ) -> Option<&Pixmap> {
        let key = HudDrawKey::new(snapshot, width, height, scale);
        if self
            .cached
            .as_ref()
            .is_none_or(|(previous, pixmap, _)| *previous != key || pixmap.is_none())
        {
            let surface_height = height.max(overlay_height(size(snapshot)));
            let mut pixmap = render::pixmap(width, surface_height, scale)?;
            let mut boxes = HudBoxes::default();
            let cfg = &snapshot["overlayConfig"];
            let bubble = &snapshot["bubble"];
            let character = get_bool(cfg, "showCharacter", true);
            let text = get_string(bubble, "text", "");
            let preset = shadow::preset(get_string(cfg, "shadow", "medium"));
            if character && get_bool(cfg, "showBubble", true) && !text.is_empty() {
                boxes.bubble = Some(self.draw_bubble(
                    &mut pixmap,
                    width,
                    text,
                    get_string(bubble, "style", ""),
                    preset,
                    scale,
                ));
            }
            if character
                && let Some(toy) = snapshot["toy"]["kind"].as_str().filter(|s| !s.is_empty())
            {
                boxes.toy =
                    Some(self.draw_toy(&mut pixmap, width, size(snapshot), toy, preset, scale));
            }
            self.cached = Some((key, Some(pixmap), boxes));
            self.generation = self.generation.saturating_add(1);
        }
        self.cached
            .as_ref()
            .and_then(|(_, pixmap, _)| pixmap.as_ref())
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "HUD geometry is bounded by the allocated pixmap"
    )]
    fn draw_bubble(
        &mut self,
        pixmap: &mut Pixmap,
        width: i32,
        value: &str,
        style: &str,
        preset: Option<shadow::Preset>,
        scale: f32,
    ) -> (i32, i32, i32, i32) {
        let (bx, by, bw, bh) = bubble_rect(width);
        let (x, y, w, h) = (bx as f32, by as f32, bw as f32, bh as f32);
        if let Some(rect) = Rect::from_xywh(x, y, w, h) {
            shadow::draw_rounded_shadow(
                pixmap,
                rect,
                12.0,
                preset,
                Transform::from_scale(scale, scale),
            );
        }
        draw_bubble_gradient(pixmap, (x, y, w, h), scale);
        let center = width as f32 / 2.0;
        let tail_color = render::color([23.0 / 255.0, 28.0 / 255.0, 39.0 / 255.0], 1.0);
        if style == "thought" {
            for (offset, radius) in [(3.0, 2.5), (8.0, 1.5)] {
                if let Some(path) = render::circle(center, y + h + offset, radius) {
                    render::fill(pixmap, &path, tail_color, scale);
                }
            }
        } else {
            let mut tail = PathBuilder::new();
            tail.move_to(center - 7.0, y + h);
            tail.line_to(center, y + h + 7.0);
            tail.line_to(center + 7.0, y + h);
            tail.close();
            if let Some(path) = tail.finish() {
                render::fill(pixmap, &path, tail_color, scale);
            }
        }
        if style == "love" {
            self.draw_text(
                pixmap,
                "♡",
                (x + w - 27.0, y + 3.0),
                TextStyle {
                    width: 20.0,
                    size: 14.0,
                    weight: 700,
                    lines: 1,
                    center: false,
                    scale,
                },
                [214, 155, 184, 255],
            );
        }
        self.draw_text(
            pixmap,
            value,
            (x + 10.0, y + 6.0),
            TextStyle {
                width: w - if style == "love" { 34.0 } else { 20.0 },
                size: 14.5,
                weight: 600,
                lines: 3,
                center: false,
                scale,
            },
            [241, 245, 249, 255],
        );
        (bx, by, bw, bh + 10)
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "HUD geometry is bounded by the allocated pixmap"
    )]
    fn draw_toy(
        &mut self,
        pixmap: &mut Pixmap,
        width: i32,
        size: i32,
        value: &str,
        preset: Option<shadow::Preset>,
        scale: f32,
    ) -> (i32, i32, i32, i32) {
        let x = (width - 92).div_euclid(2);
        let y = SPRITE_TOP + size + 2;
        let (xf, yf) = (x as f32, y as f32);
        if let Some(rect) = Rect::from_xywh(xf, yf, 92.0, 16.0) {
            shadow::draw_rounded_shadow(
                pixmap,
                rect,
                8.0,
                preset,
                Transform::from_scale(scale, scale),
            );
        }
        if let Some(path) = render::rounded(xf, yf, 92.0, 16.0, 8.0) {
            render::fill(pixmap, &path, render::color([0.12, 0.15, 0.2], 0.94), scale);
        }
        self.draw_text(
            pixmap,
            value,
            (xf + 4.0, yf + 1.0),
            TextStyle {
                width: 84.0,
                size: 10.0,
                weight: 400,
                lines: 1,
                center: true,
                scale,
            },
            [219, 230, 242, 255],
        );
        (x, y, 92, 16)
    }
}

fn draw_bubble_gradient(pixmap: &mut Pixmap, bounds: (f32, f32, f32, f32), scale: f32) {
    let (x, y, width, height) = bounds;
    let Some(path) = render::rounded(x, y, width, height, 12.0) else {
        return;
    };
    let stops = vec![
        GradientStop::new(
            0.0,
            render::color([36.0 / 255.0, 45.0 / 255.0, 61.0 / 255.0], 1.0),
        ),
        GradientStop::new(
            1.0,
            render::color([23.0 / 255.0, 28.0 / 255.0, 39.0 / 255.0], 1.0),
        ),
    ];
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(0.0, y),
        Point::from_xy(0.0, y + height),
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader,
            ..Paint::default()
        };
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::from_scale(scale, scale),
            None,
        );
    }
    let colors = [
        [103, 152, 238],
        [157, 155, 234],
        [215, 153, 200],
        [223, 182, 110],
        [121, 189, 164],
    ];
    let stops = colors
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            GradientStop::new(
                f32::from(u16::try_from(i).unwrap_or(0)) / 4.0,
                tiny_skia::Color::from_rgba8(c[0], c[1], c[2], 255),
            )
        })
        .collect();
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(x, y),
        Point::from_xy(x + width, y + height),
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader,
            ..Paint::default()
        };
        pixmap.stroke_path(
            &path,
            &paint,
            &Stroke {
                width: 2.0,
                ..Stroke::default()
            },
            Transform::from_scale(scale, scale),
            None,
        );
    }
}

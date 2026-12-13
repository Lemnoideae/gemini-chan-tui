//! Shadow presets and compositor-independent silhouette maps.

/// RGB components of the Python shadow colour.
pub const SHADOW_COLOR: [u8; 3] = [10, 14, 24];

/// Parameters of a shadow preset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    /// Maximum shadow opacity.
    pub alpha: f64,
    /// Vertical offset in logical pixels.
    pub offset_y: u32,
    /// Spread radius in logical pixels.
    pub radius: u32,
    /// Number of layers for geometric shadows.
    pub layers: u32,
    /// Downscale factor for silhouette maps.
    pub downscale: u32,
}

/// Resolve a Python preset name. Unknown names fall back to medium.
#[must_use]
pub fn preset(name: &str) -> Option<Preset> {
    match name {
        "off" => None,
        "soft" => Some(Preset {
            alpha: 0.24,
            offset_y: 3,
            radius: 6,
            layers: 4,
            downscale: 3,
        }),
        "strong" => Some(Preset {
            alpha: 0.58,
            offset_y: 7,
            radius: 14,
            layers: 8,
            downscale: 5,
        }),
        _ => Some(Preset {
            alpha: 0.40,
            offset_y: 5,
            radius: 10,
            layers: 6,
            downscale: 4,
        }),
    }
}

/// One translucent shape in a layered shadow, ordered from inside to outside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// Expansion relative to the original boundary.
    pub grow: f64,
    /// Vertical offset from the original shape.
    pub offset_y: f64,
    /// Alpha for this layer.
    pub alpha: f64,
}

/// Produce the exact layer parameters used by Python's rounded and circle shadows.
#[must_use]
pub fn layers(preset: Preset) -> Vec<Layer> {
    (0..preset.layers)
        .map(|i| Layer {
            grow: f64::from(preset.radius)
                * (f64::from(i) / f64::from(preset.layers.saturating_sub(1).max(1)) - 0.35),
            offset_y: f64::from(preset.offset_y),
            alpha: preset.alpha / f64::from(preset.layers) * 1.6,
        })
        .collect()
}

/// Logical padding and the corresponding device-pixel padding on both axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteShadowPad {
    /// Logical padding.
    pub logical: u32,
    /// Horizontal device-pixel padding.
    pub x: u32,
    /// Vertical device-pixel padding.
    pub y: u32,
}

/// Compute the padding used by Python's sprite shadow. Invalid scales return `None`.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "finite positive values checked against u32 range"
)]
pub fn sprite_shadow_pad(preset: Preset, scale_x: f64, scale_y: f64) -> Option<SpriteShadowPad> {
    let logical = preset.radius.checked_add(preset.offset_y)?;
    let pixel = |scale: f64| {
        let value = (f64::from(logical) * scale).ceil();
        (scale.is_finite() && scale > 0.0 && value <= f64::from(u32::MAX)).then_some(value as u32)
    };
    Some(SpriteShadowPad {
        logical,
        x: pixel(scale_x)?,
        y: pixel(scale_y)?,
    })
}

fn rounded_path(rect: tiny_skia::Rect, radius: f32) -> Option<tiny_skia::Path> {
    let (x, y, width, height) = (rect.x(), rect.y(), rect.width(), rect.height());
    let radius = radius.max(0.0).min(width / 2.0).min(height / 2.0);
    let control = radius * 0.552_284_8;
    let mut path = tiny_skia::PathBuilder::new();
    path.move_to(x + radius, y);
    path.line_to(x + width - radius, y);
    path.cubic_to(
        x + width - radius + control,
        y,
        x + width,
        y + radius - control,
        x + width,
        y + radius,
    );
    path.line_to(x + width, y + height - radius);
    path.cubic_to(
        x + width,
        y + height - radius + control,
        x + width - radius + control,
        y + height,
        x + width - radius,
        y + height,
    );
    path.line_to(x + radius, y + height);
    path.cubic_to(
        x + radius - control,
        y + height,
        x,
        y + height - radius + control,
        x,
        y + height - radius,
    );
    path.line_to(x, y + radius);
    path.cubic_to(
        x,
        y + radius - control,
        x + radius - control,
        y,
        x + radius,
        y,
    );
    path.close();
    path.finish()
}

fn paint_layer(
    pixmap: &mut tiny_skia::Pixmap,
    path: &tiny_skia::Path,
    alpha: f32,
    transform: tiny_skia::Transform,
) {
    if let Some(color) = tiny_skia::Color::from_rgba(
        10.0 / 255.0,
        14.0 / 255.0,
        24.0 / 255.0,
        alpha.clamp(0.0, 1.0),
    ) {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(color);
        pixmap.fill_path(path, &paint, tiny_skia::FillRule::Winding, transform, None);
    }
}

/// Paint the layered rounded-rectangle shadow; `None` is the off preset.
#[expect(
    clippy::cast_possible_truncation,
    reason = "render geometry uses tiny-skia f32 coordinates"
)]
pub fn draw_rounded_shadow(
    pixmap: &mut tiny_skia::Pixmap,
    rect: tiny_skia::Rect,
    radius: f32,
    preset: Option<Preset>,
    transform: tiny_skia::Transform,
) {
    let Some(preset) = preset else {
        return;
    };
    for layer in layers(preset) {
        let grow = layer.grow as f32;
        if let Some(rect) = tiny_skia::Rect::from_xywh(
            rect.x() - grow,
            rect.y() + layer.offset_y as f32 - grow,
            rect.width() + 2.0 * grow,
            rect.height() + 2.0 * grow,
        ) && let Some(path) = rounded_path(rect, (radius + grow).max(0.0))
        {
            paint_layer(pixmap, &path, layer.alpha as f32, transform);
        }
    }
}

/// Paint the layered circle shadow; `None` is the off preset.
#[expect(
    clippy::cast_possible_truncation,
    reason = "render geometry uses tiny-skia f32 coordinates"
)]
pub fn draw_circle_shadow(
    pixmap: &mut tiny_skia::Pixmap,
    center: (f32, f32),
    radius: f32,
    preset: Option<Preset>,
    transform: tiny_skia::Transform,
) {
    let Some(preset) = preset else {
        return;
    };
    for layer in layers(preset) {
        if let Some(path) = tiny_skia::PathBuilder::from_circle(
            center.0,
            center.1 + layer.offset_y as f32,
            radius + layer.grow as f32,
        ) {
            paint_layer(pixmap, &path, layer.alpha as f32, transform);
        }
    }
}

/// Downscaled padded silhouette alpha after two four-neighbour blur passes.
#[derive(Debug, PartialEq, Eq)]
pub struct ShadowMap {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Row-major, untinted alpha pixels.
    pub alpha: Vec<u8>,
}

impl ShadowMap {
    /// Build a low-resolution shadow map from straight or premultiplied RGBA pixels.
    ///
    /// `pad` is in source pixels on each axis. The downsample maps the full padded
    /// dimensions to the rounded-up map dimensions, independently per axis, using area
    /// averaging rather than Cairo's bilinear filter. Returns `None` for invalid inputs.
    #[must_use]
    pub fn build(
        rgba: &[u8],
        width: u32,
        height: u32,
        pad: (u32, u32),
        preset: Preset,
    ) -> Option<Self> {
        if width == 0 || height == 0 || preset.downscale == 0 {
            return None;
        }
        let source_len = usize::try_from(width)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?
            .checked_mul(4)?;
        if rgba.len() != source_len {
            return None;
        }
        let full_w = width.checked_add(pad.0.checked_mul(2)?)?;
        let full_h = height.checked_add(pad.1.checked_mul(2)?)?;
        let map_w = full_w.div_ceil(preset.downscale);
        let map_h = full_h.div_ceil(preset.downscale);
        let w = usize::try_from(map_w).ok()?;
        let h = usize::try_from(map_h).ok()?;
        let len = w.checked_mul(h)?;
        let mut current = vec![0_u64; len];
        // Exact rational pixel coverage in each axis. Transparent padding contributes zero,
        // but is included in the denominator just as it is when scaling the full surface.
        for dy in 0..map_h {
            let top = u64::from(dy) * u64::from(full_h);
            let bottom = u64::from(dy + 1) * u64::from(full_h);
            let sy0 = (top / u64::from(map_h)).max(u64::from(pad.1));
            let sy1 = bottom
                .div_ceil(u64::from(map_h))
                .min(u64::from(pad.1) + u64::from(height));
            for dx in 0..map_w {
                let left = u64::from(dx) * u64::from(full_w);
                let right = u64::from(dx + 1) * u64::from(full_w);
                let sx0 = (left / u64::from(map_w)).max(u64::from(pad.0));
                let sx1 = right
                    .div_ceil(u64::from(map_w))
                    .min(u64::from(pad.0) + u64::from(width));
                let mut sum = 0_u128;
                for sy in sy0..sy1 {
                    let oy =
                        bottom.min((sy + 1) * u64::from(map_h)) - top.max(sy * u64::from(map_h));
                    for sx in sx0..sx1 {
                        let ox = right.min((sx + 1) * u64::from(map_w))
                            - left.max(sx * u64::from(map_w));
                        let index = usize::try_from(
                            (sy - u64::from(pad.1)) * u64::from(width) + sx - u64::from(pad.0),
                        )
                        .ok()?
                            * 4
                            + 3;
                        sum += u128::from(rgba[index]) * u128::from(ox) * u128::from(oy);
                    }
                }
                current[usize::try_from(dy).ok()? * w + usize::try_from(dx).ok()?] =
                    u64::try_from(sum / (u128::from(full_w) * u128::from(full_h))).ok()?;
            }
        }
        let mut next = vec![0; len];
        for _ in 0..2 {
            for y in 0..h {
                for x in 0..w {
                    let mut sum = 0;
                    if x > 0 {
                        sum += current[y * w + x - 1];
                    }
                    if x + 1 < w {
                        sum += current[y * w + x + 1];
                    }
                    if y > 0 {
                        sum += current[(y - 1) * w + x];
                    }
                    if y + 1 < h {
                        sum += current[(y + 1) * w + x];
                    }
                    next[y * w + x] = sum / 4;
                }
            }
            std::mem::swap(&mut current, &mut next);
        }
        let alpha = current
            .into_iter()
            .map(|value| u8::try_from(value).unwrap_or(u8::MAX))
            .collect();
        Some(Self {
            width: map_w,
            height: map_h,
            alpha,
        })
    }
}

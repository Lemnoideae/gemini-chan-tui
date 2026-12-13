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
    /// `pad` is in source pixels. Returns `None` on zero dimensions, malformed input,
    /// overflow, or an invalid downscale factor.
    #[must_use]
    pub fn build(rgba: &[u8], width: u32, height: u32, pad: u32, preset: Preset) -> Option<Self> {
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
        let full_w = width.checked_add(pad.checked_mul(2)?)?;
        let full_h = height.checked_add(pad.checked_mul(2)?)?;
        let map_w = full_w.div_ceil(preset.downscale);
        let map_h = full_h.div_ceil(preset.downscale);
        let w = usize::try_from(map_w).ok()?;
        let h = usize::try_from(map_h).ok()?;
        let len = w.checked_mul(h)?;
        let mut sums = vec![0_u64; len];
        for (index, pixel) in rgba.as_chunks::<4>().0.iter().enumerate() {
            let x = index % usize::try_from(width).ok()?;
            let y = index / usize::try_from(width).ok()?;
            let dst_x = (u32::try_from(x).ok()? + pad) / preset.downscale;
            let dst_y = (u32::try_from(y).ok()? + pad) / preset.downscale;
            sums[usize::try_from(dst_y).ok()? * w + usize::try_from(dst_x).ok()?] +=
                u64::from(pixel[3]);
        }
        let area = u64::from(preset.downscale) * u64::from(preset.downscale);
        let mut current: Vec<u64> = sums.into_iter().map(|sum| sum / area).collect();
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

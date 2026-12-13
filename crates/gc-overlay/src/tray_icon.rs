//! Tray pixmaps in the byte order of the `StatusNotifierItem` protocol.

use std::path::Path;

/// Icon sizes offered to the tray host.
pub const SIZES: [u32; 2] = [24, 48];

/// Name shown when no pixmap is available.
pub const FALLBACK_ICON: &str = "applications-other";

/// Icon name to publish: COSMIC renders pixmaps only when the name is empty.
#[must_use]
pub fn icon_name(pixmaps: &[ksni::Icon]) -> &'static str {
    if pixmaps.is_empty() {
        FALLBACK_ICON
    } else {
        ""
    }
}

/// Fit straight-alpha RGBA pixels into a centred `size` square of ARGB32.
///
/// Returns `None` if the dimensions do not match the data.
#[must_use]
pub fn render(rgba: &[u8], width: u32, height: u32, size: u32) -> Option<ksni::Icon> {
    let length = usize::try_from(u64::from(width) * u64::from(height) * 4).ok()?;
    if width == 0 || height == 0 || size == 0 || rgba.len() != length {
        return None;
    }
    let longest = width.max(height);
    let fit = |side: u32| {
        u32::try_from(
            (u64::from(side) * u64::from(size) + u64::from(longest) / 2) / u64::from(longest),
        )
        .map_or(size, |scaled| scaled.clamp(1, size))
    };
    let (out_w, out_h) = (fit(width), fit(height));
    let (left, top) = ((size - out_w) / 2, (size - out_h) / 2);
    let mut data = vec![0_u8; usize::try_from(size * size * 4).ok()?];
    // Box filter over premultiplied colour, so transparent pixels do not tint edges.
    let span = |i: u32, from: u32, to: u32| {
        let start = u64::from(i) * u64::from(from) / u64::from(to);
        let end = (u64::from(i + 1) * u64::from(from) / u64::from(to)).max(start + 1);
        start..end.min(u64::from(from))
    };
    for y in 0..out_h {
        for x in 0..out_w {
            let (mut sum, mut alpha, mut count) = ([0_u64; 3], 0_u64, 0_u64);
            for sy in span(y, height, out_h) {
                for sx in span(x, width, out_w) {
                    let at = usize::try_from((sy * u64::from(width) + sx) * 4).ok()?;
                    let pixel = rgba.get(at..at + 4)?;
                    let a = u64::from(pixel[3]);
                    for (total, channel) in sum.iter_mut().zip(pixel) {
                        *total += u64::from(*channel) * a;
                    }
                    alpha += a;
                    count += 1;
                }
            }
            let at = usize::try_from(((y + top) * size + x + left) * 4).ok()?;
            let out = data.get_mut(at..at + 4)?;
            out[0] = u8::try_from((alpha + count / 2) / count.max(1)).unwrap_or(u8::MAX);
            for (slot, total) in out[1..].iter_mut().zip(sum) {
                *slot = u8::try_from((total + alpha / 2).checked_div(alpha).unwrap_or(0))
                    .unwrap_or(u8::MAX);
            }
        }
    }
    let edge = i32::try_from(size).ok()?;
    Some(ksni::Icon {
        width: edge,
        height: edge,
        data,
    })
}

/// Load the logo at every size; a missing or invalid file yields no pixmaps.
#[must_use]
pub fn load(path: Option<&Path>) -> Vec<ksni::Icon> {
    let Some(frame) = path.and_then(|path| gc_frames::decode::load_png(path).ok()) else {
        return Vec::new();
    };
    SIZES
        .iter()
        .filter_map(|size| render(&frame.rgba, frame.width, frame.height, *size))
        .collect()
}

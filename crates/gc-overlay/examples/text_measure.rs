//! Measure text renderer initialization and its first offscreen raster.

use gc_overlay::text::{TextRenderer, TextStyle};
use std::time::Instant;

fn rss_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        line.strip_prefix("VmRSS:")?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let started = Instant::now();
    let before = rss_kib().ok_or("VmRSS unavailable")?;
    let mut renderer = TextRenderer::new()?;
    let initialized = started.elapsed();
    let after = rss_kib().ok_or("VmRSS unavailable")?;
    let mut layout = renderer.layout(
        "안녕하세요! 오늘도 함께 차근차근 해 봐요. ✨",
        TextStyle {
            width: 248.0,
            size: 14.5,
            weight: 600,
            lines: 3,
            center: false,
            scale: 1.0,
        },
    );
    let mut pixmap = tiny_skia::Pixmap::new(248, 70).ok_or("pixmap allocation")?;
    renderer.draw(&mut layout, &mut pixmap, 0.0, 0.0, [241, 245, 249, 255]);
    println!(
        "init_ms={:.3} init_rss_delta_kib={} first_raster_ms={:.3} first_raster_rss_delta_kib={} missing={}",
        initialized.as_secs_f64() * 1000.0,
        after.saturating_sub(before),
        started.elapsed().as_secs_f64() * 1000.0,
        rss_kib().ok_or("VmRSS unavailable")?.saturating_sub(before),
        layout.missing
    );
    Ok(())
}

//! `render-halfblock.mjs` parity and the M1/M2 bounds.
mod common;

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use common::{int, list};
use gc_frames::decode::{DecodeError, DecodedFrame};
use gc_tui::render::{
    halfblock::{
        DEFAULT_CACHE_BYTES, HalfblockRenderer, PREFETCH_WINDOW, render_halfblock,
        render_halfblock_grid,
    },
    kitty::PoseLayout,
};
use serde_json::{Value, json};

#[test]
fn lines_should_match_node() -> anyhow::Result<()> {
    let vectors: Value = serde_json::from_str(include_str!("vectors/halfblock.json"))?;
    let mut frames = Vec::new();
    for frame in list(&vectors, "frames")? {
        frames.push(DecodedFrame {
            width: int(&frame["width"])?,
            height: int(&frame["height"])?,
            rgba: list(frame, "rgba")?
                .iter()
                .map(int)
                .collect::<anyhow::Result<_>>()?,
        });
    }
    for case in list(&vectors, "cases")? {
        let frame = &frames[int::<usize>(&case["f"])?];
        let layout = (!case["layout"].is_null()).then(|| PoseLayout::from_value(&case["layout"]));
        let lines = render_halfblock(
            frame,
            int(&case["cols"])?,
            int(&case["rows"])?,
            layout.as_ref(),
        );
        assert_eq!(
            json!(lines),
            case["out"],
            "frame {} {}x{} {}",
            case["f"],
            case["cols"],
            case["rows"],
            case["layout"]
        );
    }
    Ok(())
}

/// A frame whose side depends on the path, so entry counts do not bound memory.
fn synthetic(side: u32) -> DecodedFrame {
    DecodedFrame {
        width: side,
        height: side,
        rgba: vec![200; side as usize * side as usize * 4],
    }
}

fn loader(
    loads: Arc<AtomicUsize>,
    side: u32,
) -> impl FnMut(&Path) -> Result<DecodedFrame, DecodeError> + Send + 'static {
    move |path| {
        loads.fetch_add(1, Ordering::SeqCst);
        let extra = u32::try_from(path.as_os_str().len() % 7).unwrap_or_default();
        Ok(synthetic(side + extra * 16))
    }
}

fn clip(skin: usize, frames: usize) -> Vec<PathBuf> {
    (0..frames)
        .map(|frame| PathBuf::from(format!("skin{skin}/{frame}.png")))
        .collect()
}

#[test]
fn m1_cached_bytes_should_stay_within_budget() -> anyhow::Result<()> {
    let loads = Arc::new(AtomicUsize::new(0));
    let mut renderer = HalfblockRenderer::with_budget_and_loader(
        DEFAULT_CACHE_BYTES,
        loader(Arc::clone(&loads), 392),
    );
    let mut steps = 0;
    for skin in 0..40 {
        let current = clip(skin, 30);
        let next = clip(skin + 1, 30);
        for (position, path) in current.iter().enumerate() {
            renderer.advance_pose(&current, position, Some(&next));
            let lines = renderer.render_frame(path, 80 + skin % 3, 30, None)?;
            assert_eq!(lines.len(), 30);
            renderer.prefetch_one()?;
            steps += 1;
            assert!(renderer.cached_bytes() <= DEFAULT_CACHE_BYTES);
            assert!(renderer.png_cache_bytes() + renderer.rendered_cache_bytes() > 0);
        }
    }
    assert!(steps >= 1200);
    Ok(())
}

#[test]
fn m1_values_heavier_than_the_budget_should_still_render() -> anyhow::Result<()> {
    let loads = Arc::new(AtomicUsize::new(0));
    let mut renderer =
        HalfblockRenderer::with_budget_and_loader(1024, loader(Arc::clone(&loads), 64));
    let path = PathBuf::from("big.png");
    let expected = render_halfblock(&synthetic(64), 40, 20, None);
    for _ in 0..3 {
        let lines = renderer.render_frame(&path, 40, 20, None)?;
        assert_eq!(lines.len(), expected.len());
        assert!(renderer.cached_bytes() <= 1024);
    }
    Ok(())
}

#[test]
fn m2_window_should_hold_at_most_eight_frames() -> anyhow::Result<()> {
    let loads = Arc::new(AtomicUsize::new(0));
    let mut renderer = HalfblockRenderer::with_budget_and_loader(
        DEFAULT_CACHE_BYTES,
        loader(Arc::clone(&loads), 32),
    );
    let current = clip(0, 40);
    for (position, path) in current.iter().enumerate() {
        renderer.advance_pose(&current, position, None);
        while renderer.prefetch_one()? {}
        renderer.render_frame(path, 16, 8, None)?;
        assert!(renderer.prefetch_window_len() <= PREFETCH_WINDOW);
        // At most eight 128-pixel frames can be resident.
        assert!(renderer.png_cache_bytes() <= PREFETCH_WINDOW * 128 * 128 * 4);
    }
    // Every frame of the clip is decoded once, plus the seven wrapped ahead at the end.
    assert_eq!(loads.load(Ordering::SeqCst), 40 + PREFETCH_WINDOW - 1);
    Ok(())
}

#[test]
fn grid_lines_should_equal_the_line_renderer() -> anyhow::Result<()> {
    let mut renderer = HalfblockRenderer::with_budget_and_loader(1 << 20, |_| Ok(synthetic(32)));
    let path = PathBuf::from("a.png");
    let grid = renderer.render_frame_grid(&path, 10, 5, None)?;
    assert_eq!(grid, render_halfblock_grid(&synthetic(32), 10, 5, None));
    assert_eq!(
        grid.to_ansi_lines(),
        renderer.render_frame(&path, 10, 5, None)?
    );
    renderer.clear_cache();
    assert_eq!(renderer.cached_bytes(), 0);
    Ok(())
}

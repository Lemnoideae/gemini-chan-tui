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
    cell_diff::CellBuffer,
    halfblock::{
        DEFAULT_CACHE_BYTES, HalfblockRenderer, PREFETCH_WINDOW, render_halfblock,
        render_halfblock_grid,
    },
    kitty::PoseLayout,
};
use gc_tui::sprite_geometry::{ScaleMode, SpriteAlign, SpriteAnchor};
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

/// A frame with distinct colors and transparent holes.
fn textured() -> DecodedFrame {
    let (width, height) = (39_u32, 25_u32);
    let rgba = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let channel = |v: u32| u8::try_from(v % 256).unwrap_or_default();
            let alpha = if (x / 5 + y / 3) % 4 == 0 { 0 } else { 255 };
            [channel(x * 6), channel(y * 9), channel(x + y), alpha]
        })
        .collect();
    DecodedFrame {
        width,
        height,
        rgba,
    }
}

#[test]
fn cells_written_from_the_cache_should_equal_the_full_grid() -> anyhow::Result<()> {
    let anchored = |row: f64, col: f64, scale| PoseLayout {
        scale,
        anchor: Some(SpriteAnchor { row, col }),
        ..PoseLayout::default()
    };
    let right = PoseLayout {
        align: SpriteAlign::Right,
        ..PoseLayout::default()
    };
    let clipped = PoseLayout {
        clip_right_ratio: 0.3,
        ..right
    };
    let scaled = |scale| PoseLayout {
        scale,
        ..PoseLayout::default()
    };
    let layouts = [
        None,
        Some(PoseLayout::default()),
        Some(right),
        Some(clipped),
        Some(scaled(ScaleMode::X4)),
        Some(scaled(ScaleMode::Auto)),
        Some(scaled(ScaleMode::X6)),
        Some(anchored(-5.0, -9.0, ScaleMode::X4)),
        Some(anchored(40.0, 90.0, ScaleMode::X4)),
        Some(anchored(-100.0, -100.0, ScaleMode::X2)),
        Some(anchored(100.0, 200.0, ScaleMode::Auto)),
    ];
    let mut renderer = HalfblockRenderer::with_budget_and_loader(1 << 22, |_| Ok(textured()));
    let path = PathBuf::from("a.png");
    for (cols, rows) in [(60, 20), (7, 3), (1, 1)] {
        for layout in &layouts {
            let grid = render_halfblock_grid(&textured(), cols, rows, layout.as_ref());
            let mut full = CellBuffer::new(cols + 2, rows + 2);
            let mut rect = full.clone();
            full.write_halfblock_grid(1, &grid);
            renderer.write_frame_to_cells(&path, cols, rows, layout.as_ref(), 1, &mut rect)?;
            assert_eq!(
                full.flush_diff(),
                rect.flush_diff(),
                "{cols}x{rows} {layout:?}"
            );
            assert_eq!(
                renderer.render_frame_grid(&path, cols, rows, layout.as_ref())?,
                grid
            );
            assert_eq!(
                renderer.render_frame(&path, cols, rows, layout.as_ref())?,
                grid.to_ansi_lines()
            );
        }
    }
    Ok(())
}

#[test]
fn a_looping_clip_should_decode_nothing_on_its_second_pass() -> anyhow::Result<()> {
    let loads = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&loads);
    let mut renderer = HalfblockRenderer::with_budget_and_loader(DEFAULT_CACHE_BYTES, move |_| {
        counted.fetch_add(1, Ordering::SeqCst);
        Ok(DecodedFrame {
            width: 392,
            height: 252,
            rgba: vec![200; 392 * 252 * 4],
        })
    });
    let layout = PoseLayout {
        scale: ScaleMode::X4,
        ..PoseLayout::default()
    };
    let current = clip(0, 120);
    let mut cells = CellBuffer::new(200, 56);
    for pass in 0..2 {
        let before = loads.load(Ordering::SeqCst);
        for (position, path) in current.iter().enumerate() {
            renderer.advance_pose(&current, position, None);
            cells.clear_next();
            renderer.write_frame_to_cells(path, 200, 56, Some(&layout), 0, &mut cells)?;
            renderer.prefetch_one_for_layout(200, 56, Some(&layout))?;
            assert!(renderer.cached_bytes() <= DEFAULT_CACHE_BYTES);
            assert!(renderer.prefetch_window_len() <= PREFETCH_WINDOW);
        }
        let decoded = loads.load(Ordering::SeqCst) - before;
        assert_eq!(decoded == 0, pass == 1, "pass {pass}: {decoded} decodes");
    }
    Ok(())
}

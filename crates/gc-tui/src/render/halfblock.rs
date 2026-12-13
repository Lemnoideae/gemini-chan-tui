//! Half-block truecolor renderer (`src/render-halfblock.mjs`).
//!
//! Decoded frames and rendered grids are bounded by bytes (M1) and decoding stays inside an
//! eight-frame prefetch window (M2).

use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

use gc_frames::{
    cache::{ByteLru, Weighed},
    decode::{DecodeError, DecodedFrame, load_png},
    prefetch::FrameStore,
};

use super::{js_round, kitty::PoseLayout};
use crate::sprite_geometry::{SpriteAlign, SpritePlacementRequest, compute_sprite_placement};

/// Pixels below this alpha are transparent.
pub const ALPHA_THRESHOLD: u8 = 40;
/// Default bound of all cached bytes (M1).
pub const DEFAULT_CACHE_BYTES: usize = 8 * 1024 * 1024;
/// Decoded frames held at most (M2).
pub const PREFETCH_WINDOW: usize = 8;

/// Two vertically stacked pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HalfblockCell {
    /// Both transparent.
    Space,
    /// Only the top pixel.
    Top {
        /// Its color.
        fg: [u8; 3],
    },
    /// Only the bottom pixel.
    Bottom {
        /// Its color.
        fg: [u8; 3],
    },
    /// Both pixels.
    Both {
        /// Top color.
        fg: [u8; 3],
        /// Bottom color.
        bg: [u8; 3],
    },
}

/// A rendered frame as cells. An empty `cells` is a blank area with nothing to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HalfblockGrid {
    /// Width.
    pub cols: usize,
    /// Height.
    pub rows: usize,
    /// Row-major cells.
    pub cells: Vec<HalfblockCell>,
}

impl Weighed for HalfblockGrid {
    fn weight(&self) -> usize {
        self.cells.capacity() * size_of::<HalfblockCell>()
    }
}

fn rgb([red, green, blue]: [u8; 3]) -> String {
    format!("{red};{green};{blue}")
}

impl HalfblockGrid {
    /// The ANSI lines, one per row.
    #[must_use]
    pub fn to_ansi_lines(&self) -> Vec<String> {
        if self.cells.is_empty() {
            return vec![" ".repeat(self.cols); self.rows];
        }
        self.cells
            .chunks(self.cols)
            .map(|row| {
                let mut out = String::new();
                for cell in row {
                    let _ = match *cell {
                        HalfblockCell::Space => write!(out, "\x1b[0m "),
                        HalfblockCell::Top { fg } => {
                            write!(out, "\x1b[49m\x1b[38;2;{}m▀", rgb(fg))
                        }
                        HalfblockCell::Bottom { fg } => {
                            write!(out, "\x1b[49m\x1b[38;2;{}m▄", rgb(fg))
                        }
                        HalfblockCell::Both { fg, bg } => {
                            write!(out, "\x1b[38;2;{};48;2;{}m▀", rgb(fg), rgb(bg))
                        }
                    };
                }
                out.push_str("\x1b[0m");
                out
            })
            .collect()
    }
}

/// Pixel range `[start, end)` covering `[from, to)`, at least one pixel wide.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "float to integer casts saturate, and negative values are clamped first"
)]
fn span(from: f64, to: f64, limit: usize) -> (usize, usize) {
    let start = from.floor().max(0.0) as usize;
    let end = (to.ceil().max(0.0) as usize).max(start + 1).min(limit);
    (start, end)
}

/// Premultiplied-alpha average of a box; `None` below the alpha threshold.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "the averages are within 0..=255 and the sums are far below 2^52"
)]
fn sample(frame: &DecodedFrame, x: (f64, f64), y: (f64, f64)) -> Option<[u8; 3]> {
    let width = frame.width as usize;
    let (x0, x1) = span(x.0, x.1, width);
    let (y0, y1) = span(y.0, y.1, frame.height as usize);
    let mut sums = [0_u64; 4];
    let mut count = 0_u64;
    for py in y0..y1 {
        for px in x0..x1 {
            let at = (py * width + px) * 4;
            let Some(&[red, green, blue, alpha]) = frame.rgba.get(at..at + 4) else {
                continue;
            };
            let alpha = u64::from(alpha);
            sums[0] += u64::from(red) * alpha;
            sums[1] += u64::from(green) * alpha;
            sums[2] += u64::from(blue) * alpha;
            sums[3] += alpha;
            count += 1;
        }
    }
    if count == 0 || sums[3] == 0 {
        return None;
    }
    let alpha = js_round(sums[3] as f64 / count as f64);
    let channel = |sum: u64| js_round(sum as f64 / sums[3] as f64).min(255.0) as u8;
    (alpha >= f64::from(ALPHA_THRESHOLD))
        .then(|| [channel(sums[0]), channel(sums[1]), channel(sums[2])])
}

fn size(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// Sample `frame` into `cols` x `rows` cells.
#[must_use]
pub fn render_halfblock_grid(
    frame: &DecodedFrame,
    cols: usize,
    rows: usize,
    layout: Option<&PoseLayout>,
) -> HalfblockGrid {
    let (cols, rows) = (cols.max(1), rows.max(1));
    let layout = layout.copied().unwrap_or_default();
    let width = i32::try_from(frame.width).unwrap_or(i32::MAX);
    let height = i32::try_from(frame.height).unwrap_or(i32::MAX);
    let src_width = layout.src_width.filter(|v| *v > 0).unwrap_or(width).max(1);
    let src_height = layout
        .src_height
        .filter(|v| *v > 0)
        .unwrap_or(height)
        .max(1);
    let placement = compute_sprite_placement(&SpritePlacementRequest {
        row: 0,
        col: 0,
        avail_cols: size(cols),
        avail_rows: size(rows),
        src_width,
        src_height,
        clip_right_ratio: layout.clip(),
        align: if layout.align == SpriteAlign::Right {
            SpriteAlign::Right
        } else {
            SpriteAlign::Center
        },
        scale: layout.scale,
        anchor: layout.anchor,
    });
    let offset_x = i64::from(placement.left_col);
    let offset_y = i64::from(placement.top_row) * 2;
    let visible_w = i64::from(placement.img_cols);
    let visible_h = i64::from(placement.img_rows) * 2;
    if visible_w <= 0 || visible_h <= 0 {
        return HalfblockGrid {
            cols,
            rows,
            cells: Vec::new(),
        };
    }
    let scaled =
        |extent: u32, part: i32, whole: i32| f64::from(extent) * f64::from(part) / f64::from(whole);
    let sample_x = scaled(frame.width, placement.src_x, src_width);
    let sample_w = scaled(frame.width, placement.src_w, src_width);
    let sample_y = scaled(frame.height, placement.src_y, src_height);
    let sample_h = scaled(frame.height, placement.src_h, src_height);
    #[expect(
        clippy::cast_precision_loss,
        reason = "cell coordinates are far below 2^52"
    )]
    let range = |start: f64, extent: f64, at: i64, count: i64| {
        (
            start + (at as f64 / count as f64) * extent,
            start + ((at + 1) as f64 / count as f64) * extent,
        )
    };
    let pixel = |col: usize, py: usize| {
        let gx = i64::from(size(col)) - offset_x;
        let gy = i64::from(size(py)) - offset_y;
        if gx < 0 || gx >= visible_w || gy < 0 || gy >= visible_h {
            return None;
        }
        sample(
            frame,
            range(sample_x, sample_w, gx, visible_w),
            range(sample_y, sample_h, gy, visible_h),
        )
    };
    let mut cells = Vec::with_capacity(cols * rows);
    for row in 0..rows {
        for col in 0..cols {
            cells.push(match (pixel(col, row * 2), pixel(col, row * 2 + 1)) {
                (None, None) => HalfblockCell::Space,
                (Some(fg), None) => HalfblockCell::Top { fg },
                (None, Some(fg)) => HalfblockCell::Bottom { fg },
                (Some(fg), Some(bg)) => HalfblockCell::Both { fg, bg },
            });
        }
    }
    HalfblockGrid { cols, rows, cells }
}

/// Sample `frame` into `rows` ANSI lines of `cols` columns.
#[must_use]
pub fn render_halfblock(
    frame: &DecodedFrame,
    cols: usize,
    rows: usize,
    layout: Option<&PoseLayout>,
) -> Vec<String> {
    render_halfblock_grid(frame, cols, rows, layout).to_ansi_lines()
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct HalfblockCacheKey {
    path: PathBuf,
    cols: usize,
    rows: usize,
    right: bool,
    clip: u64,
    scale: &'static str,
    source: (Option<i32>, Option<i32>),
    anchor: Option<(u64, u64)>,
}

#[derive(Debug)]
struct CachedHalfblockFrame {
    grid: HalfblockGrid,
    lines: Vec<String>,
}

impl Weighed for CachedHalfblockFrame {
    fn weight(&self) -> usize {
        self.grid.weight()
            + self.lines.capacity() * size_of::<String>()
            + self.lines.iter().map(String::capacity).sum::<usize>()
    }
}

type Loader = Box<dyn FnMut(&Path) -> Result<DecodedFrame, DecodeError> + Send>;

/// A renderer caching decoded frames and rendered grids within a byte budget.
pub struct HalfblockRenderer {
    loader: Loader,
    png_budget: usize,
    rendered_budget: usize,
    frames: FrameStore<DecodedFrame>,
    rendered: ByteLru<HalfblockCacheKey, CachedHalfblockFrame>,
    current: Vec<PathBuf>,
    next: Vec<PathBuf>,
}

impl Default for HalfblockRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl HalfblockRenderer {
    /// A renderer reading PNG files with the default budget.
    #[must_use]
    pub fn new() -> Self {
        Self::with_budget_and_loader(DEFAULT_CACHE_BYTES, load_png)
    }

    /// A renderer holding at most `max_bytes`: a quarter for grids, the rest for frames.
    #[must_use]
    pub fn with_budget_and_loader(
        max_bytes: usize,
        loader: impl FnMut(&Path) -> Result<DecodedFrame, DecodeError> + Send + 'static,
    ) -> Self {
        let rendered_budget = max_bytes / 4;
        let png_budget = max_bytes - rendered_budget;
        Self {
            loader: Box::new(loader),
            png_budget,
            rendered_budget,
            frames: FrameStore::new(png_budget, PREFETCH_WINDOW),
            rendered: ByteLru::new(rendered_budget),
            current: Vec::new(),
            next: Vec::new(),
        }
    }

    /// Move the prefetch window to `position` of `current`, with `next` queued.
    pub fn advance_pose(&mut self, current: &[PathBuf], position: usize, next: Option<&[PathBuf]>) {
        current.clone_into(&mut self.current);
        next.unwrap_or_default().clone_into(&mut self.next);
        self.frames
            .advance(&self.current, position, Some(&self.next));
    }

    /// Decode one frame of the window ahead of time.
    ///
    /// # Errors
    /// Returns the loader's error.
    pub fn prefetch_one(&mut self) -> Result<bool, DecodeError> {
        let mut failure = None;
        let loader = &mut self.loader;
        let stored = self
            .frames
            .prefetch_one(|path| loader(path).map_err(|e| failure = Some(e)).ok());
        failure.map_or(Ok(stored), Err)
    }

    /// Put `path` at the head of the window.
    fn focus(&mut self, path: &Path) {
        if self
            .frames
            .window()
            .first()
            .is_some_and(|head| head == path)
        {
            return;
        }
        if let Some(at) = self.current.iter().position(|p| p == path) {
            self.frames.advance(&self.current, at, Some(&self.next));
        } else if let Some(at) = self.next.iter().position(|p| p == path) {
            self.current = std::mem::take(&mut self.next);
            self.frames.advance(&self.current, at, None);
        } else {
            self.current = vec![path.to_path_buf()];
            self.next.clear();
            self.frames.advance(&self.current, 0, None);
        }
    }

    fn render_uncached(
        &mut self,
        path: &Path,
        cols: usize,
        rows: usize,
        layout: Option<&PoseLayout>,
    ) -> Result<CachedHalfblockFrame, DecodeError> {
        self.focus(path);
        let mut failure = None;
        let mut oversized = None;
        let loader = &mut self.loader;
        let budget = self.png_budget;
        let resident = self.frames.current(|path| match loader(path) {
            Ok(frame) if frame.weight() > budget => {
                oversized = Some(frame);
                None
            }
            Ok(frame) => Some(frame),
            Err(error) => {
                failure = Some(error);
                None
            }
        });
        let render = |frame: &DecodedFrame| render_halfblock_grid(frame, cols, rows, layout);
        let grid = match resident
            .map(render)
            .or_else(|| oversized.as_ref().map(render))
        {
            Some(grid) => grid,
            None => match failure {
                Some(error) => return Err(error),
                // The store could not keep the frame; decode it just for this call.
                None => render(&(self.loader)(path)?),
            },
        };
        let lines = grid.to_ansi_lines();
        Ok(CachedHalfblockFrame { grid, lines })
    }

    fn lookup<T>(
        &mut self,
        path: &Path,
        cols: usize,
        rows: usize,
        layout: Option<&PoseLayout>,
        read: impl Fn(&CachedHalfblockFrame) -> T,
    ) -> Result<T, DecodeError> {
        let hints = layout.copied().unwrap_or_default();
        let key = HalfblockCacheKey {
            path: path.to_path_buf(),
            cols,
            rows,
            right: hints.align == SpriteAlign::Right,
            clip: hints.clip().to_bits(),
            scale: hints.scale.as_str(),
            source: (hints.src_width, hints.src_height),
            anchor: hints.anchor.map(|a| (a.row.to_bits(), a.col.to_bits())),
        };
        if let Some(cached) = self.rendered.get(&key) {
            return Ok(read(cached));
        }
        let frame = self.render_uncached(path, cols, rows, layout)?;
        let out = read(&frame);
        // A grid heavier than its budget is returned without being kept.
        self.rendered.insert(key, frame);
        Ok(out)
    }

    /// The ANSI lines of a frame.
    ///
    /// # Errors
    /// Returns the loader's error.
    pub fn render_frame(
        &mut self,
        path: &Path,
        cols: usize,
        rows: usize,
        layout: Option<&PoseLayout>,
    ) -> Result<Vec<String>, DecodeError> {
        self.lookup(path, cols, rows, layout, |frame| frame.lines.clone())
    }

    /// The cells of a frame.
    ///
    /// # Errors
    /// Returns the loader's error.
    pub fn render_frame_grid(
        &mut self,
        path: &Path,
        cols: usize,
        rows: usize,
        layout: Option<&PoseLayout>,
    ) -> Result<HalfblockGrid, DecodeError> {
        self.lookup(path, cols, rows, layout, |frame| frame.grid.clone())
    }

    /// Drop everything.
    pub fn clear_cache(&mut self) {
        self.frames = FrameStore::new(self.png_budget, PREFETCH_WINDOW);
        self.rendered = ByteLru::new(self.rendered_budget);
        self.current.clear();
        self.next.clear();
    }

    /// Bytes held by both caches.
    #[must_use]
    pub fn cached_bytes(&self) -> usize {
        self.png_cache_bytes() + self.rendered_cache_bytes()
    }

    /// Bytes of decoded frames.
    #[must_use]
    pub fn png_cache_bytes(&self) -> usize {
        self.frames.bytes()
    }

    /// Bytes of rendered grids.
    #[must_use]
    pub fn rendered_cache_bytes(&self) -> usize {
        self.rendered.bytes()
    }

    /// Frames in the prefetch window.
    #[must_use]
    pub fn prefetch_window_len(&self) -> usize {
        self.frames.window().len()
    }
}

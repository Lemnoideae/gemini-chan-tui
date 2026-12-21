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

use super::{cell_diff::CellBuffer, js_round, kitty::PoseLayout};
use crate::sprite_geometry::{
    SpriteAlign, SpritePlacementRequest, compute_sprite_placement_with_aspect, sanitize_cell_aspect,
};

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

/// One row of cells as an ANSI line.
fn ansi_line(cells: impl Iterator<Item = HalfblockCell>) -> String {
    let mut out = String::new();
    for cell in cells {
        let _ = match cell {
            HalfblockCell::Space => write!(out, "\x1b[0m "),
            HalfblockCell::Top { fg: [r, g, b] } => {
                write!(out, "\x1b[49m\x1b[38;2;{r};{g};{b}m▀")
            }
            HalfblockCell::Bottom { fg: [r, g, b] } => {
                write!(out, "\x1b[49m\x1b[38;2;{r};{g};{b}m▄")
            }
            HalfblockCell::Both { fg, bg } => write!(
                out,
                "\x1b[38;2;{};{};{};48;2;{};{};{}m▀",
                fg[0], fg[1], fg[2], bg[0], bg[1], bg[2]
            ),
        };
    }
    out.push_str("\x1b[0m");
    out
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
            .map(|row| ansi_line(row.iter().copied()))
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

/// The placement of a frame in a pane and the sampling of its cells.
struct Sampler<'a> {
    frame: &'a DecodedFrame,
    cols: usize,
    rows: usize,
    offset_x: i64,
    offset_y: i64,
    visible_w: i64,
    visible_h: i64,
    sample_x: (f64, f64),
    sample_y: (f64, f64),
}

impl<'a> Sampler<'a> {
    fn new(frame: &'a DecodedFrame, cols: usize, rows: usize, layout: Option<&PoseLayout>) -> Self {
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
        let placement = compute_sprite_placement_with_aspect(
            &SpritePlacementRequest {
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
            },
            sanitize_cell_aspect(layout.cell_aspect),
        );
        let scaled = |extent: u32, part: i32, whole: i32| {
            f64::from(extent) * f64::from(part) / f64::from(whole)
        };
        Self {
            frame,
            cols,
            rows,
            offset_x: i64::from(placement.left_col),
            offset_y: i64::from(placement.top_row) * 2,
            visible_w: i64::from(placement.img_cols),
            visible_h: i64::from(placement.img_rows) * 2,
            sample_x: (
                scaled(frame.width, placement.src_x, src_width),
                scaled(frame.width, placement.src_w, src_width),
            ),
            sample_y: (
                scaled(frame.height, placement.src_y, src_height),
                scaled(frame.height, placement.src_h, src_height),
            ),
        }
    }

    /// Whether nothing of the sprite is visible at any size.
    const fn is_blank(&self) -> bool {
        self.visible_w <= 0 || self.visible_h <= 0
    }

    /// Columns and rows of the pane the sprite covers, as `[min, max)`.
    fn bounds(&self) -> ((usize, usize), (usize, usize)) {
        let clamp = |at: i64, limit: usize| {
            usize::try_from(at.clamp(0, i64::from(size(limit)))).unwrap_or_default()
        };
        let top = self.offset_y / 2;
        (
            (
                clamp(self.offset_x, self.cols),
                clamp(self.offset_x + self.visible_w, self.cols),
            ),
            (
                clamp(top, self.rows),
                clamp(top + self.visible_h / 2, self.rows),
            ),
        )
    }

    fn pixel(&self, col: usize, py: usize) -> Option<[u8; 3]> {
        let gx = i64::from(size(col)) - self.offset_x;
        let gy = i64::from(size(py)) - self.offset_y;
        if gx < 0 || gx >= self.visible_w || gy < 0 || gy >= self.visible_h {
            return None;
        }
        #[expect(
            clippy::cast_precision_loss,
            reason = "cell coordinates are far below 2^52"
        )]
        let range = |(start, extent): (f64, f64), at: i64, count: i64| {
            (
                start + (at as f64 / count as f64) * extent,
                start + ((at + 1) as f64 / count as f64) * extent,
            )
        };
        sample(
            self.frame,
            range(self.sample_x, gx, self.visible_w),
            range(self.sample_y, gy, self.visible_h),
        )
    }

    fn cell(&self, col: usize, row: usize) -> HalfblockCell {
        match (self.pixel(col, row * 2), self.pixel(col, row * 2 + 1)) {
            (None, None) => HalfblockCell::Space,
            (Some(fg), None) => HalfblockCell::Top { fg },
            (None, Some(fg)) => HalfblockCell::Bottom { fg },
            (Some(fg), Some(bg)) => HalfblockCell::Both { fg, bg },
        }
    }
}

/// Sample `frame` into `cols` x `rows` cells.
#[must_use]
pub fn render_halfblock_grid(
    frame: &DecodedFrame,
    cols: usize,
    rows: usize,
    layout: Option<&PoseLayout>,
) -> HalfblockGrid {
    let sampler = Sampler::new(frame, cols, rows, layout);
    let (cols, rows) = (sampler.cols, sampler.rows);
    let mut cells = Vec::new();
    if !sampler.is_blank() {
        cells.reserve_exact(cols * rows);
        for row in 0..rows {
            cells.extend((0..cols).map(|col| sampler.cell(col, row)));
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
    cell_aspect: u64,
}

/// The part of a [`HalfblockGrid`] the sprite covers; every other cell is a space.
#[derive(Debug)]
struct CompactHalfblockGrid {
    pane_cols: usize,
    pane_rows: usize,
    min_col: usize,
    min_row: usize,
    box_cols: usize,
    box_rows: usize,
    /// Nothing is visible, so the full grid has no cells (not even spaces).
    blank: bool,
    cells: Vec<HalfblockCell>,
}

impl Weighed for CompactHalfblockGrid {
    fn weight(&self) -> usize {
        size_of::<Self>() + self.cells.capacity() * size_of::<HalfblockCell>()
    }
}

impl CompactHalfblockGrid {
    fn render(frame: &DecodedFrame, cols: usize, rows: usize, layout: Option<&PoseLayout>) -> Self {
        let sampler = Sampler::new(frame, cols, rows, layout);
        let blank = sampler.is_blank();
        let ((mut min_col, max_col), (mut min_row, max_row)) = sampler.bounds();
        let mut box_cols = max_col.saturating_sub(min_col);
        let mut box_rows = max_row.saturating_sub(min_row);
        if blank || box_cols == 0 || box_rows == 0 {
            (min_col, min_row, box_cols, box_rows) = (0, 0, 0, 0);
        }
        let mut cells = Vec::with_capacity(box_cols * box_rows);
        for row in min_row..min_row + box_rows {
            cells.extend((min_col..min_col + box_cols).map(|col| sampler.cell(col, row)));
        }
        Self {
            pane_cols: sampler.cols,
            pane_rows: sampler.rows,
            min_col,
            min_row,
            box_cols,
            box_rows,
            blank,
            cells,
        }
    }

    fn get(&self, col: usize, row: usize) -> HalfblockCell {
        let inside = col
            .checked_sub(self.min_col)
            .zip(row.checked_sub(self.min_row));
        inside
            .filter(|&(c, r)| c < self.box_cols && r < self.box_rows)
            .and_then(|(c, r)| self.cells.get(r * self.box_cols + c))
            .copied()
            .unwrap_or(HalfblockCell::Space)
    }

    fn to_grid(&self) -> HalfblockGrid {
        let (cols, rows) = (self.pane_cols, self.pane_rows);
        let mut cells = Vec::new();
        if !self.blank {
            cells.reserve_exact(cols * rows);
            for row in 0..rows {
                cells.extend((0..cols).map(|col| self.get(col, row)));
            }
        }
        HalfblockGrid { cols, rows, cells }
    }

    fn to_ansi_lines(&self) -> Vec<String> {
        if self.blank {
            return vec![" ".repeat(self.pane_cols); self.pane_rows];
        }
        (0..self.pane_rows)
            .map(|row| ansi_line((0..self.pane_cols).map(|col| self.get(col, row))))
            .collect()
    }
}

fn cache_key(
    path: &Path,
    cols: usize,
    rows: usize,
    layout: Option<&PoseLayout>,
) -> HalfblockCacheKey {
    let hints = layout.copied().unwrap_or_default();
    HalfblockCacheKey {
        path: path.to_path_buf(),
        cols,
        rows,
        right: hints.align == SpriteAlign::Right,
        clip: hints.clip().to_bits(),
        scale: hints.scale.as_str(),
        source: (hints.src_width, hints.src_height),
        anchor: hints.anchor.map(|a| (a.row.to_bits(), a.col.to_bits())),
        cell_aspect: sanitize_cell_aspect(hints.cell_aspect).to_bits(),
    }
}

type Loader = Box<dyn FnMut(&Path) -> Result<DecodedFrame, DecodeError> + Send>;

/// A renderer caching decoded frames and rendered grids within a byte budget.
pub struct HalfblockRenderer {
    loader: Loader,
    png_budget: usize,
    rendered_budget: usize,
    frames: FrameStore<DecodedFrame>,
    rendered: ByteLru<HalfblockCacheKey, CompactHalfblockGrid>,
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

    /// A renderer holding at most `max_bytes`: half for grids, the rest for frames.
    #[must_use]
    pub fn with_budget_and_loader(
        max_bytes: usize,
        loader: impl FnMut(&Path) -> Result<DecodedFrame, DecodeError> + Send + 'static,
    ) -> Self {
        let png_budget = max_bytes / 2;
        let rendered_budget = max_bytes - png_budget;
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
    ) -> Result<CompactHalfblockGrid, DecodeError> {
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
        let render = |frame: &DecodedFrame| CompactHalfblockGrid::render(frame, cols, rows, layout);
        match resident
            .map(render)
            .or_else(|| oversized.as_ref().map(render))
        {
            Some(grid) => Ok(grid),
            None => match failure {
                Some(error) => Err(error),
                // The store could not keep the frame; decode it just for this call.
                None => Ok(render(&(self.loader)(path)?)),
            },
        }
    }

    fn lookup<T>(
        &mut self,
        path: &Path,
        cols: usize,
        rows: usize,
        layout: Option<&PoseLayout>,
        read: impl FnOnce(&CompactHalfblockGrid) -> T,
    ) -> Result<T, DecodeError> {
        let key = cache_key(path, cols, rows, layout);
        if let Some(cached) = self.rendered.get(&key) {
            return Ok(read(cached));
        }
        let grid = self.render_uncached(path, cols, rows, layout)?;
        let out = read(&grid);
        // A grid heavier than its budget is returned without being kept.
        self.rendered.insert(key, grid);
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
        self.lookup(
            path,
            cols,
            rows,
            layout,
            CompactHalfblockGrid::to_ansi_lines,
        )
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
        self.lookup(path, cols, rows, layout, CompactHalfblockGrid::to_grid)
    }

    /// Put the sprite of a frame into `cells`, with the pane starting at `start_row`.
    ///
    /// Only the cells the sprite covers are written; the pane must be blank beforehand.
    ///
    /// # Errors
    /// Returns the loader's error.
    pub fn write_frame_to_cells(
        &mut self,
        path: &Path,
        cols: usize,
        rows: usize,
        layout: Option<&PoseLayout>,
        start_row: usize,
        cells: &mut CellBuffer,
    ) -> Result<(), DecodeError> {
        self.lookup(path, cols, rows, layout, |grid| {
            cells.write_halfblock_rect(
                start_row,
                grid.min_col,
                grid.min_row,
                grid.box_cols,
                grid.box_rows,
                &grid.cells,
            );
        })
    }

    /// Like [`Self::prefetch_one`], but decodes nothing while every frame of the window is
    /// already rendered for this pane and layout.
    ///
    /// # Errors
    /// Returns the loader's error.
    pub fn prefetch_one_for_layout(
        &mut self,
        cols: usize,
        rows: usize,
        layout: Option<&PoseLayout>,
    ) -> Result<bool, DecodeError> {
        let rendered = self
            .frames
            .window()
            .iter()
            .all(|path| self.rendered.contains(&cache_key(path, cols, rows, layout)));
        if rendered {
            return Ok(false);
        }
        self.prefetch_one()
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

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use super::*;
    use crate::sprite_geometry::ScaleMode;

    const REAL: f64 = 28.0 / 13.0;

    fn layout(cell_aspect: Option<f64>) -> PoseLayout {
        PoseLayout {
            src_width: Some(392),
            src_height: Some(252),
            scale: ScaleMode::X4,
            cell_aspect,
            ..PoseLayout::default()
        }
    }

    fn key(cell_aspect: Option<f64>) -> HalfblockCacheKey {
        cache_key(Path::new("a.png"), 120, 40, Some(&layout(cell_aspect)))
    }

    #[test]
    fn cache_key_follows_the_sanitized_cell_aspect() {
        assert_eq!(key(None), key(Some(2.0)));
        assert_eq!(key(Some(f64::NAN)), key(Some(2.0)));
        assert_ne!(key(Some(2.0)), key(Some(REAL)));
    }

    fn covered_columns(grid: &HalfblockGrid) -> usize {
        let row = grid.rows / 2;
        grid.cells[row * grid.cols..(row + 1) * grid.cols]
            .iter()
            .filter(|cell| **cell != HalfblockCell::Space)
            .count()
    }

    #[test]
    fn a_changed_cell_aspect_does_not_hit_the_stale_grid() -> Result<(), DecodeError> {
        let loads = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&loads);
        let mut renderer = HalfblockRenderer::with_budget_and_loader(1 << 22, move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(DecodedFrame {
                width: 392,
                height: 252,
                rgba: vec![200; 392 * 252 * 4],
            })
        });
        let path = PathBuf::from("a.png");
        let mut render = |aspect| renderer.render_frame_grid(&path, 120, 40, Some(&layout(aspect)));
        let default = render(None)?;
        let same = render(Some(2.0))?;
        let real = render(Some(REAL))?;
        assert_eq!(default, same);
        assert_eq!(covered_columns(&default), 75);
        assert_eq!(covered_columns(&real), 80);
        assert_ne!(default, real);
        // The frame stays decoded; only the grid is rendered again.
        assert_eq!(loads.load(Ordering::SeqCst), 1);
        Ok(())
    }
}

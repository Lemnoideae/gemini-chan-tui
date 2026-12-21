//! Kitty graphics protocol renderer (`src/render-kitty.mjs`).

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fmt::Write as _,
    io,
    path::{Path, PathBuf},
};

use gc_engine::snapshot::Snapshot;
use serde_json::Value;

use crate::{
    selection::encode_base64,
    sprite_geometry::{
        ScaleMode, SpriteAlign, SpriteAnchor, SpritePlacementRequest,
        compute_sprite_placement_with_aspect, normalize_scale, sanitize_cell_aspect,
    },
};

/// Base64 bytes per APC chunk.
pub const CHUNK_SIZE: usize = 4096;
/// Images kept in the terminal by default.
pub const DEFAULT_MAX_IMAGES: usize = 128;
/// Floor of [`KittyRenderer::shrink_budget`].
pub const MIN_BUDGET_IMAGES: usize = 48;

/// The terminal box available to the sprite, 1-based.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KittyBox {
    /// First row.
    pub row: i32,
    /// First column.
    pub col: i32,
    /// Width.
    pub cols: i32,
    /// Height.
    pub rows: i32,
}

/// Placement hints of a pose.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PoseLayout {
    /// Alignment.
    pub align: SpriteAlign,
    /// Fraction of the source cut off on the right.
    pub clip_right_ratio: f64,
    /// Source width in pixels.
    pub src_width: Option<i32>,
    /// Source height in pixels.
    pub src_height: Option<i32>,
    /// Size.
    pub scale: ScaleMode,
    /// Explicit position.
    pub anchor: Option<SpriteAnchor>,
    /// Terminal cell aspect ratio (`height / width`); defaults to `2.0` when unset.
    pub cell_aspect: Option<f64>,
}

/// Read a pixel size that the engine serializes as a JSON integer or float.
///
/// Values are rounded to the nearest pixel; anything non-numeric, non-finite,
/// below one pixel or beyond `i32::MAX` yields `None`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the rounded value is finite and bounded to 1..=i32::MAX before conversion"
)]
fn pixel_size(value: &Value) -> Option<i32> {
    value
        .as_f64()
        .filter(|size| size.is_finite() && *size >= 1.0)
        .map(f64::round)
        .filter(|size| *size <= f64::from(i32::MAX))
        .map(|size| size as i32)
}

impl PoseLayout {
    /// Read the JSON layout of a snapshot; missing members take the JS defaults.
    #[must_use]
    pub fn from_value(value: &Value) -> Self {
        let anchor = &value["anchor"];
        Self {
            align: if value["align"] == "right" {
                SpriteAlign::Right
            } else {
                SpriteAlign::Center
            },
            clip_right_ratio: value["clipRightRatio"].as_f64().unwrap_or(0.0),
            src_width: pixel_size(&value["srcWidth"]),
            src_height: pixel_size(&value["srcHeight"]),
            scale: value["scale"]
                .as_str()
                .map_or(ScaleMode::Auto, normalize_scale),
            anchor: anchor["row"]
                .as_f64()
                .zip(anchor["col"].as_f64())
                .map(|(row, col)| SpriteAnchor { row, col }),
            cell_aspect: None,
        }
    }

    /// The clip ratio limited to what the renderers accept.
    pub(crate) fn clip(&self) -> f64 {
        if self.clip_right_ratio.is_nan() {
            0.0
        } else {
            self.clip_right_ratio.clamp(0.0, 0.8)
        }
    }
}

/// Options of [`KittyRenderer::render_frame`].
#[derive(Clone, Copy, Debug, Default)]
pub struct KittyRenderOptions<'a> {
    /// Place again even if nothing changed.
    pub force_place: bool,
    /// Pose layout.
    pub layout: Option<&'a PoseLayout>,
}

/// Bytes to write and the cells the image covers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KittyRenderResult {
    /// Escape sequences.
    pub sequence: String,
    /// Width in cells.
    pub img_cols: i32,
    /// Height in cells.
    pub img_rows: i32,
    /// Top row.
    pub top_row: i32,
    /// Left column.
    pub left_col: i32,
}

/// Split a base64 PNG into APC upload chunks.
#[must_use]
pub fn encode_chunks(base64: &str, image_id: u64) -> String {
    let chunks = base64.as_bytes().chunks(CHUNK_SIZE);
    let count = chunks.len();
    // Each chunk adds under 16 bytes of APC framing; the first one a longer header.
    let mut out = String::with_capacity(base64.len() + count * 16 + 48);
    for (index, chunk) in chunks.enumerate() {
        let more = u8::from(index + 1 < count);
        // Base64 is ASCII, so the chunk is borrowed; anything else is converted as before.
        let start = index * CHUNK_SIZE;
        let chunk = base64
            .get(start..start + chunk.len())
            .map_or_else(|| String::from_utf8_lossy(chunk), Cow::Borrowed);
        let _ = if index == 0 {
            write!(
                out,
                "\x1b_Ga=t,f=100,i={image_id},q=1,m={more};{chunk}\x1b\\"
            )
        } else {
            write!(out, "\x1b_Gm={more};{chunk}\x1b\\")
        };
    }
    out
}

type Reader = Box<dyn FnMut(&Path) -> io::Result<Vec<u8>> + Send>;

/// What a placement looks like; a change means the image has to be placed again.
#[derive(Clone, Copy, PartialEq, Eq)]
struct BoxKey {
    scale: ScaleMode,
    top_row: i32,
    left_col: i32,
    img_cols: i32,
    img_rows: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// Uploaded images with their last use, and the active placement.
pub struct KittyRenderer {
    reader: Reader,
    /// Path to `(image id, LRU stamp)`.
    images: HashMap<PathBuf, (u64, u64)>,
    lru_clock: u64,
    pinned_paths: HashSet<PathBuf>,
    active_id: Option<u64>,
    last_box_key: Option<BoxKey>,
    next_id: u64,
    budget: usize,
}

impl Default for KittyRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl KittyRenderer {
    /// A renderer reading frames from disk.
    #[must_use]
    pub fn new() -> Self {
        Self::with_options(DEFAULT_MAX_IMAGES, |path| std::fs::read(path))
    }

    /// A renderer with an image budget (at least 2) and a file reader.
    #[must_use]
    pub fn with_options(
        max_images: usize,
        reader: impl FnMut(&Path) -> io::Result<Vec<u8>> + Send + 'static,
    ) -> Self {
        let budget = if max_images == 0 {
            DEFAULT_MAX_IMAGES
        } else {
            max_images.max(2)
        };
        Self {
            reader: Box::new(reader),
            images: HashMap::new(),
            lru_clock: 0,
            pinned_paths: HashSet::new(),
            active_id: None,
            last_box_key: None,
            next_id: 1,
            budget,
        }
    }

    fn evict_one(&mut self, allow_pinned: bool) -> Option<String> {
        let (path, id) = self
            .images
            .iter()
            .filter(|(path, (id, _))| {
                Some(*id) != self.active_id && (allow_pinned || !self.pinned_paths.contains(*path))
            })
            .min_by_key(|(_, (_, stamp))| *stamp)
            .map(|(path, &(id, _))| (path.clone(), id))?;
        self.images.remove(&path);
        Some(format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\"))
    }

    fn evict_if_needed(&mut self) -> String {
        let mut sequence = String::new();
        while self.images.len() >= self.budget {
            let Some(freed) = self.evict_one(false).or_else(|| self.evict_one(true)) else {
                break;
            };
            sequence.push_str(&freed);
        }
        sequence
    }

    fn tick(&mut self) -> u64 {
        self.lru_clock += 1;
        self.lru_clock
    }

    fn upload(&mut self, path: &Path) -> io::Result<(u64, String)> {
        let id = self.next_id;
        self.next_id += 1;
        // Read before evicting so that a failure loses no delete command.
        let bytes = (self.reader)(path)?;
        let mut sequence = self.evict_if_needed();
        sequence.push_str(&encode_chunks(&encode_base64(&bytes), id));
        let stamp = self.tick();
        self.images.insert(path.to_path_buf(), (id, stamp));
        Ok((id, sequence))
    }

    /// Upload without displaying; empty if already cached.
    ///
    /// # Errors
    /// Returns the reader's error.
    pub fn preload_frame(&mut self, path: &Path, pin: bool) -> io::Result<String> {
        if pin {
            self.pinned_paths.insert(path.to_path_buf());
        }
        if self.is_cached(path) {
            return Ok(String::new());
        }
        self.upload(path).map(|(_, sequence)| sequence)
    }

    /// Whether the frame is in the terminal.
    #[must_use]
    pub fn is_cached(&self, path: &Path) -> bool {
        self.images.contains_key(path)
    }

    /// Show a frame inside `area`.
    ///
    /// # Errors
    /// Returns the reader's error.
    pub fn render_frame(
        &mut self,
        path: &Path,
        area: KittyBox,
        opts: KittyRenderOptions<'_>,
    ) -> io::Result<KittyRenderResult> {
        let layout = opts.layout.copied().unwrap_or_default();
        let src_width = layout.src_width.filter(|size| *size > 0).unwrap_or(256);
        let src_height = layout.src_height.filter(|size| *size > 0).unwrap_or(256);
        let placement = compute_sprite_placement_with_aspect(
            &SpritePlacementRequest {
                row: area.row,
                col: area.col,
                avail_cols: area.cols.max(1),
                avail_rows: area.rows.max(1),
                src_width,
                src_height,
                clip_right_ratio: layout.clip(),
                align: layout.align,
                scale: layout.scale,
                anchor: layout.anchor,
            },
            sanitize_cell_aspect(layout.cell_aspect),
        );
        let mut result = KittyRenderResult {
            sequence: String::new(),
            img_cols: placement.img_cols,
            img_rows: placement.img_rows,
            top_row: placement.top_row,
            left_col: placement.left_col,
        };
        if placement.img_cols <= 0 || placement.img_rows <= 0 {
            if self.active_id.is_some() {
                result.sequence = self.clear_placements();
            }
            result.img_cols = 0;
            result.img_rows = 0;
            return Ok(result);
        }
        let (x, y, w, h) = (
            placement.src_x,
            placement.src_y,
            placement.src_w,
            placement.src_h,
        );
        let crop = if x > 0 || y > 0 || w < src_width || h < src_height {
            format!(",x={x},y={y},w={w},h={h}")
        } else {
            String::new()
        };
        let box_key = BoxKey {
            scale: layout.scale,
            top_row: result.top_row,
            left_col: result.left_col,
            img_cols: result.img_cols,
            img_rows: result.img_rows,
            x,
            y,
            w,
            h,
        };

        let mut sequence = String::new();
        let stamp = self.tick();
        let id = if let Some((id, used)) = self.images.get_mut(path) {
            *used = stamp;
            *id
        } else {
            let (id, upload) = self.upload(path)?;
            sequence = upload;
            id
        };

        let moved = self.last_box_key != Some(box_key);
        if self.active_id != Some(id) || moved || opts.force_place {
            let previous = self.active_id;
            if previous == Some(id) && self.last_box_key.is_some() && moved {
                let _ = write!(sequence, "\x1b_Ga=d,d=i,i={id},p=1,q=2\x1b\\");
            }
            let _ = write!(
                sequence,
                "\x1b[{};{}H\x1b_Ga=p,i={id},p=1{crop},c={},r={},C=1,q=1\x1b\\",
                result.top_row, result.left_col, result.img_cols, result.img_rows,
            );
            if let Some(previous) = previous.filter(|previous| *previous != id) {
                let _ = write!(sequence, "\x1b_Ga=d,d=i,i={previous},p=1,q=2\x1b\\");
            }
            self.active_id = Some(id);
            self.last_box_key = Some(box_key);
        }
        result.sequence = sequence;
        Ok(result)
    }

    /// Hide placements, keeping the uploaded images.
    pub fn clear_placements(&mut self) -> String {
        self.active_id = None;
        self.last_box_key = None;
        "\x1b_Ga=d,d=a,q=2\x1b\\".to_owned()
    }

    /// Hide placements and free every image.
    pub fn reset_cache(&mut self) -> String {
        self.images.clear();
        self.pinned_paths.clear();
        self.active_id = None;
        self.last_box_key = None;
        "\x1b_Ga=d,d=A,q=2\x1b\\".to_owned()
    }

    /// Forget an image the terminal rejected. Returns whether it was cached.
    pub fn invalidate_image_id(&mut self, target_id: u64) -> bool {
        let before = self.images.len();
        self.images.retain(|_, (id, _)| *id != target_id);
        if self.active_id == Some(target_id) {
            self.active_id = None;
            self.last_box_key = None;
        }
        self.images.len() != before
    }

    /// Lower the budget after the terminal ran out of memory, returning delete commands.
    pub fn shrink_budget(&mut self) -> String {
        self.budget = (self.budget.saturating_mul(3) / 4).max(MIN_BUDGET_IMAGES);
        self.evict_if_needed()
    }

    /// The placed image.
    #[must_use]
    pub const fn active_id(&self) -> Option<u64> {
        self.active_id
    }

    /// The image budget.
    #[must_use]
    pub const fn max_images(&self) -> usize {
        self.budget
    }

    /// Images in the terminal.
    #[must_use]
    pub fn cached_count(&self) -> usize {
        self.images.len()
    }
}

/// Upload one upcoming frame: from the current clip, or the pending one near its end.
///
/// # Errors
/// Returns the reader's error.
pub fn preload_pose_lookahead(snap: &Snapshot, kitty: &mut KittyRenderer) -> io::Result<String> {
    let frames = &snap.frame_paths;
    let len = frames.len();
    for offset in 1..=len.saturating_sub(1).min(6) {
        let path = &frames[(snap.frame_index + offset) % len];
        if !kitty.is_cached(path) {
            return kitty.preload_frame(path, false);
        }
    }
    let near_end = len <= 1 || (len - 1).saturating_sub(snap.frame_index) < 10;
    if snap.pending_pose.as_ref().is_some_and(|p| !p.is_empty()) && near_end {
        for path in snap.pending_frame_paths.iter().take(6) {
            if !kitty.is_cached(path) {
                return kitty.preload_frame(path, false);
            }
        }
    }
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::*;

    fn size(value: &Value) -> Option<i32> {
        PoseLayout::from_value(&json!({ "srcWidth": value })).src_width
    }

    #[test]
    fn pose_sizes_accept_integers_and_floats() {
        assert_eq!(size(&json!(392)), Some(392));
        assert_eq!(size(&json!(392.0)), Some(392));
        assert_eq!(size(&json!(392.6)), Some(393));
        let layout = PoseLayout::from_value(&json!({"srcWidth": 392.0, "srcHeight": 252.0}));
        assert_eq!(
            (layout.src_width, layout.src_height),
            (Some(392), Some(252))
        );
        assert_eq!(layout.cell_aspect, None);
    }

    #[test]
    fn pose_sizes_reject_invalid_values() {
        for invalid in [
            json!(0),
            json!(0.0),
            json!(0.4),
            json!(-10.0),
            json!("392"),
            json!(null),
            json!(1.0e12),
        ] {
            assert_eq!(size(&invalid), None, "{invalid}");
        }
        assert_eq!(PoseLayout::from_value(&json!({})).src_width, None);
    }

    #[test]
    fn float_sizes_keep_the_sprite_aspect_when_placed() -> io::Result<()> {
        let area = KittyBox {
            row: 1,
            col: 1,
            cols: 100,
            rows: 30,
        };
        let mut kitty = KittyRenderer::with_options(8, |_| Ok(vec![0; 3]));
        let layout =
            PoseLayout::from_value(&json!({"srcWidth": 392.0, "srcHeight": 252.0, "scale": "4x"}));
        let shown = kitty.render_frame(
            Path::new("a"),
            area,
            KittyRenderOptions {
                layout: Some(&layout),
                ..KittyRenderOptions::default()
            },
        )?;
        assert!(shown.sequence.contains("c=75,r=24"), "{:?}", shown.sequence);
        assert!(
            !shown.sequence.contains("c=48,r=24"),
            "{:?}",
            shown.sequence
        );
        assert_eq!((shown.img_cols, shown.img_rows), (75, 24));
        Ok(())
    }

    #[test]
    fn a_changed_cell_aspect_places_the_sprite_again() -> io::Result<()> {
        let area = KittyBox {
            row: 1,
            col: 1,
            cols: 120,
            rows: 40,
        };
        let layout = |cell_aspect| PoseLayout {
            src_width: Some(392),
            src_height: Some(252),
            scale: ScaleMode::X4,
            cell_aspect,
            ..PoseLayout::default()
        };
        let mut kitty = KittyRenderer::with_options(8, |_| Ok(vec![0; 3]));
        let mut show = |cell_aspect| {
            let layout = layout(cell_aspect);
            kitty.render_frame(
                Path::new("a"),
                area,
                KittyRenderOptions {
                    layout: Some(&layout),
                    ..KittyRenderOptions::default()
                },
            )
        };
        let first = show(Some(2.0))?;
        assert!(first.sequence.contains("c=75,r=24"), "{:?}", first.sequence);
        assert_eq!(show(Some(2.0))?.sequence, "", "nothing changed");
        let real = show(Some(28.0 / 13.0))?;
        assert!(real.sequence.contains("c=80,r=24"), "{:?}", real.sequence);
        assert!(
            real.sequence.contains("a=d"),
            "the old placement is removed"
        );
        assert_eq!((real.img_cols, real.img_rows), (80, 24));
        Ok(())
    }
}

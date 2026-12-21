//! Sprite placement in terminal cells (`src/sprite-geometry.mjs`).

/// Requested sprite size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScaleMode {
    /// Fit the pane.
    #[default]
    Auto,
    /// 6 rows.
    X1,
    /// 12 rows.
    X2,
    /// 18 rows.
    X3,
    /// 24 rows.
    X4,
    /// 30 rows.
    X5,
    /// 36 rows.
    X6,
}

/// All modes in cycling order.
pub const SCALE_MODES: [ScaleMode; 7] = [
    ScaleMode::Auto,
    ScaleMode::X1,
    ScaleMode::X2,
    ScaleMode::X3,
    ScaleMode::X4,
    ScaleMode::X5,
    ScaleMode::X6,
];

impl ScaleMode {
    /// Fixed sprite height, or `None` for [`ScaleMode::Auto`].
    #[must_use]
    pub const fn rows(&self) -> Option<i32> {
        match self {
            Self::Auto => None,
            Self::X1 => Some(6),
            Self::X2 => Some(12),
            Self::X3 => Some(18),
            Self::X4 => Some(24),
            Self::X5 => Some(30),
            Self::X6 => Some(36),
        }
    }

    /// The configuration string of this mode.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::X1 => "1x",
            Self::X2 => "2x",
            Self::X3 => "3x",
            Self::X4 => "4x",
            Self::X5 => "5x",
            Self::X6 => "6x",
        }
    }
}

/// Parse `auto`, `1x`..`6x` or `1`..`6`; anything else is [`ScaleMode::Auto`].
#[must_use]
pub fn normalize_scale(value: &str) -> ScaleMode {
    let text = gc_core::js::trim(value).to_lowercase();
    SCALE_MODES
        .into_iter()
        .find(|mode| {
            let name = mode.as_str();
            text == name || (*mode != ScaleMode::Auto && name.strip_suffix('x') == Some(&text))
        })
        .unwrap_or_default()
}

/// Terminal cell aspect ratio (`height / width`) assumed when the real one is unknown.
pub const DEFAULT_CELL_ASPECT: f64 = 2.0;
/// Smallest cell aspect ratio accepted from a terminal measurement.
pub const MIN_CELL_ASPECT: f64 = 0.5;
/// Largest cell aspect ratio accepted from a terminal measurement.
pub const MAX_CELL_ASPECT: f64 = 4.0;

/// `aspect` when it is a finite ratio within the accepted range, else [`DEFAULT_CELL_ASPECT`].
#[must_use]
pub fn sanitize_cell_aspect(aspect: Option<f64>) -> f64 {
    aspect
        .filter(|v| v.is_finite() && (MIN_CELL_ASPECT..=MAX_CELL_ASPECT).contains(v))
        .unwrap_or(DEFAULT_CELL_ASPECT)
}

/// `ratio` when it is finite and within the accepted range.
fn accepted_aspect(ratio: f64) -> Option<f64> {
    (ratio.is_finite() && (MIN_CELL_ASPECT..=MAX_CELL_ASPECT).contains(&ratio)).then_some(ratio)
}

/// Cell aspect ratio (`height / width`) from the size of one cell in pixels.
///
/// `None` when a size is zero or the ratio is outside the accepted range.
#[must_use]
pub fn cell_aspect_from_cell_px(width_px: u32, height_px: u32) -> Option<f64> {
    (width_px > 0 && height_px > 0)
        .then(|| f64::from(height_px) / f64::from(width_px))
        .and_then(accepted_aspect)
}

/// Cell aspect ratio (`height / width`) from the window size in cells and pixels.
///
/// `None` when any value is zero or the ratio is outside the accepted range.
#[must_use]
pub fn cell_aspect_from_window(cols: u16, rows: u16, width_px: u16, height_px: u16) -> Option<f64> {
    (cols > 0 && rows > 0 && width_px > 0 && height_px > 0)
        .then(|| {
            let cell_w = f64::from(width_px) / f64::from(cols);
            let cell_h = f64::from(height_px) / f64::from(rows);
            cell_h / cell_w
        })
        .and_then(accepted_aspect)
}

/// Horizontal alignment inside the pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpriteAlign {
    /// Centered.
    #[default]
    Center,
    /// Against the right edge.
    Right,
}

/// A requested position: top row and center column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteAnchor {
    /// Top row.
    pub row: f64,
    /// Center column.
    pub col: f64,
}

/// Inputs of [`compute_sprite_placement`]. The pane and source must be non-empty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpritePlacementRequest {
    /// First pane row.
    pub row: i32,
    /// First pane column.
    pub col: i32,
    /// Pane width in cells.
    pub avail_cols: i32,
    /// Pane height in cells.
    pub avail_rows: i32,
    /// Source width in pixels.
    pub src_width: i32,
    /// Source height in pixels.
    pub src_height: i32,
    /// Fraction of the source cut off on the right.
    pub clip_right_ratio: f64,
    /// Alignment.
    pub align: SpriteAlign,
    /// Size.
    pub scale: ScaleMode,
    /// Explicit position.
    pub anchor: Option<SpriteAnchor>,
}

/// Source rectangle in pixels and destination rectangle in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpritePlacement {
    /// Visible source width.
    pub src_crop_w: i32,
    /// Source rectangle left.
    pub src_x: i32,
    /// Source rectangle top.
    pub src_y: i32,
    /// Source rectangle width.
    pub src_w: i32,
    /// Source rectangle height.
    pub src_h: i32,
    /// Image height in cells.
    pub img_rows: i32,
    /// Image width in cells.
    pub img_cols: i32,
    /// Image top row.
    pub top_row: i32,
    /// Image left column.
    pub left_col: i32,
    /// Always false; kept for parity.
    pub clamped: bool,
    /// Whether the pane cuts the image.
    pub clipped: bool,
}

/// `Math.floor` to an integer (saturating).
#[expect(
    clippy::cast_possible_truncation,
    reason = "float to integer casts saturate, and cell coordinates are small"
)]
fn js_floor(value: f64) -> i32 {
    value.floor() as i32
}

/// `Math.round`: halves go toward positive infinity.
fn js_round(value: f64) -> i32 {
    let floor = value.floor();
    js_floor(if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    })
}

/// Placement of a fixed scale, cropped to the pane.
fn fixed_placement(
    request: &SpritePlacementRequest,
    full_rows: i32,
    src_crop_w: i32,
    cell_aspect: f64,
) -> SpritePlacement {
    let SpritePlacementRequest {
        row,
        col,
        avail_cols,
        avail_rows,
        src_height,
        align,
        anchor,
        ..
    } = *request;
    let visible_aspect = f64::from(src_crop_w) / f64::from(src_height);
    let full_cols = js_round(f64::from(full_rows) * cell_aspect * visible_aspect).max(2);
    let v_top = anchor.map_or_else(
        || row + (avail_rows - full_rows).div_euclid(2),
        |a| js_round(a.row),
    );
    let v_left = match anchor {
        Some(a) => js_round(a.col) - full_cols.div_euclid(2),
        None if align == SpriteAlign::Right => col + avail_cols - full_cols,
        None => col + (avail_cols - full_cols).div_euclid(2),
    };
    let left = col.max(v_left);
    let top = row.max(v_top);
    let cols = ((col + avail_cols).min(v_left + full_cols) - left).max(0);
    let rows = ((row + avail_rows).min(v_top + full_rows) - top).max(0);
    if cols == 0 || rows == 0 {
        return SpritePlacement {
            src_crop_w,
            src_x: 0,
            src_y: 0,
            src_w: 0,
            src_h: 0,
            img_rows: 0,
            img_cols: 0,
            top_row: row,
            left_col: col,
            clamped: false,
            clipped: true,
        };
    }
    let ratio = |part: i32, whole: i32, scale: i32| {
        js_round(f64::from(part) / f64::from(whole) * f64::from(scale))
    };
    let src_x = ratio(left - v_left, full_cols, src_crop_w);
    let src_y = ratio(top - v_top, full_rows, src_height);
    let src_w = (src_crop_w - src_x)
        .min(ratio(cols, full_cols, src_crop_w))
        .max(1);
    let src_h = (src_height - src_y)
        .min(ratio(rows, full_rows, src_height))
        .max(1);
    SpritePlacement {
        src_crop_w: src_w,
        src_x,
        src_y,
        src_w,
        src_h,
        img_rows: rows,
        img_cols: cols,
        top_row: top,
        left_col: left,
        clamped: false,
        clipped: left > v_left || top > v_top || cols < full_cols || rows < full_rows,
    }
}

/// Compute where and which part of the sprite to draw, with cells twice as tall as wide.
#[must_use]
pub fn compute_sprite_placement(request: &SpritePlacementRequest) -> SpritePlacement {
    compute_sprite_placement_with_aspect(request, DEFAULT_CELL_ASPECT)
}

/// Like [`compute_sprite_placement`] for cells of the given `height / width` ratio.
///
/// An invalid ratio is replaced by [`DEFAULT_CELL_ASPECT`].
#[must_use]
pub fn compute_sprite_placement_with_aspect(
    request: &SpritePlacementRequest,
    cell_aspect: f64,
) -> SpritePlacement {
    let cell_aspect = sanitize_cell_aspect(Some(cell_aspect));
    let SpritePlacementRequest {
        row,
        col,
        avail_cols,
        avail_rows,
        src_width,
        src_height,
        clip_right_ratio,
        align,
        scale,
        anchor,
    } = *request;
    let full_aspect = f64::from(src_width) / f64::from(src_height);
    let src_crop_w = if clip_right_ratio > 0.0 {
        js_round(f64::from(src_width) * (1.0 - clip_right_ratio)).max(1)
    } else {
        src_width
    };
    let visible_aspect = f64::from(src_crop_w) / f64::from(src_height);

    if let Some(full_rows) = scale.rows() {
        return fixed_placement(request, full_rows, src_crop_w, cell_aspect);
    }

    let max_width_fit_rows = js_floor(f64::from(avail_cols) / (cell_aspect * full_aspect)).max(1);
    let img_rows = avail_rows.min(max_width_fit_rows).max(1);
    let img_cols = avail_cols
        .min(js_round(f64::from(img_rows) * cell_aspect * visible_aspect).max(avail_cols.min(2)));
    let top_row = anchor.map_or_else(
        || row + (avail_rows - img_rows).div_euclid(2),
        |a| row.max((row + avail_rows - img_rows).min(js_round(a.row))),
    );
    let left_col = match anchor {
        Some(a) => {
            col.max((col + avail_cols - img_cols).min(js_round(a.col) - img_cols.div_euclid(2)))
        }
        None if align == SpriteAlign::Right => col + (avail_cols - img_cols).max(0),
        None => col + (avail_cols - img_cols).div_euclid(2),
    };
    SpritePlacement {
        src_crop_w,
        src_x: 0,
        src_y: 0,
        src_w: src_crop_w,
        src_h: src_height,
        img_rows,
        img_cols,
        top_row,
        left_col,
        clamped: false,
        clipped: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: f64 = 28.0 / 13.0;

    fn wide(scale: ScaleMode, avail_cols: i32, avail_rows: i32) -> SpritePlacementRequest {
        SpritePlacementRequest {
            row: 1,
            col: 1,
            avail_cols,
            avail_rows,
            src_width: 392,
            src_height: 252,
            clip_right_ratio: 0.0,
            align: SpriteAlign::Center,
            scale,
            anchor: None,
        }
    }

    #[test]
    fn invalid_aspects_fall_back_to_the_default() {
        for invalid in [
            None,
            Some(f64::NAN),
            Some(f64::INFINITY),
            Some(0.0),
            Some(-1.0),
            Some(0.49),
            Some(4.01),
        ] {
            assert_eq!(sanitize_cell_aspect(invalid), 2.0, "{invalid:?}");
        }
        for kept in [0.5, 4.0, REAL] {
            assert_eq!(sanitize_cell_aspect(Some(kept)), kept);
        }
    }

    #[test]
    fn aspect_from_cell_pixels() {
        assert_eq!(cell_aspect_from_cell_px(13, 28), Some(REAL));
        for (w, h) in [(0, 28), (13, 0), (0, 0), (100, 10), (10, 100)] {
            assert_eq!(cell_aspect_from_cell_px(w, h), None, "{w}x{h}");
        }
    }

    #[test]
    fn aspect_from_window_pixels() {
        assert_eq!(cell_aspect_from_window(91, 25, 1183, 700), Some(REAL));
        for (cols, rows, w, h) in [
            (0, 25, 1183, 700),
            (91, 0, 1183, 700),
            (91, 25, 0, 700),
            (91, 25, 1183, 0),
            (100, 10, 100, 1000),
            (10, 100, 1000, 100),
        ] {
            assert_eq!(
                cell_aspect_from_window(cols, rows, w, h),
                None,
                "{cols}x{rows} {w}x{h}"
            );
        }
    }

    #[test]
    fn fixed_scale_width_follows_the_cell_aspect() {
        let request = wide(ScaleMode::X4, 120, 40);
        let cols = |aspect| compute_sprite_placement_with_aspect(&request, aspect).img_cols;
        assert_eq!(cols(2.0), 75);
        assert_eq!(cols(REAL), 80);
        // 24 * 1.8 * 392 / 252 = 67.2
        assert_eq!(cols(1.8), 67);
        assert_eq!(
            compute_sprite_placement(&request),
            compute_sprite_placement_with_aspect(&request, 2.0)
        );
        assert_eq!(
            compute_sprite_placement_with_aspect(&request, f64::NAN),
            compute_sprite_placement(&request)
        );
    }

    #[test]
    fn auto_width_fit_follows_the_cell_aspect() {
        // A pane too short in columns for its height is limited by width.
        let request = wide(ScaleMode::Auto, 60, 40);
        let fit = |aspect| compute_sprite_placement_with_aspect(&request, aspect);
        // floor(60 / (2 * 392 / 252)) = 19 rows; floor(60 / (28/13 * 392 / 252)) = 17 rows.
        assert_eq!(fit(2.0).img_rows, 19);
        assert_eq!(fit(REAL).img_rows, 17);
        assert_ne!(fit(2.0), fit(REAL));
    }
}

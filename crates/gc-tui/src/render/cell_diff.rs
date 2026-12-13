//! Double-buffered terminal cells. An unchanged frame produces no output (C3).

use std::fmt::Write as _;

use super::halfblock::{HalfblockCell, HalfblockGrid};
use crate::text::{grapheme_width, split_graphemes};

/// A terminal color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellColor {
    /// The terminal default.
    #[default]
    Default,
    /// An xterm-256 index.
    Indexed(u8),
    /// Truecolor.
    Rgb(u8, u8, u8),
}

/// SGR attributes of a cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CellStyle {
    /// Foreground.
    pub fg: CellColor,
    /// Background.
    pub bg: CellColor,
    /// Bold.
    pub bold: bool,
    /// Faint.
    pub dim: bool,
    /// Reverse video.
    pub reverse: bool,
}

/// Longest grapheme kept inside a [`CellChar`], in bytes.
const INLINE_BYTES: usize = 15;

/// One constructor, [`From<&str>`], keeps this canonical: short text is always inline and
/// zero-padded, so the derived equality is string equality.
#[derive(Clone, PartialEq, Eq)]
enum Repr {
    Inline { len: u8, bytes: [u8; INLINE_BYTES] },
    Heap(Box<str>),
}

/// The grapheme of a cell, allocating only when longer than 15 bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct CellChar(Repr);

impl CellChar {
    /// The grapheme.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match &self.0 {
            Repr::Inline { len, bytes } => bytes
                .get(..usize::from(*len))
                .and_then(|text| std::str::from_utf8(text).ok())
                .unwrap_or_default(),
            Repr::Heap(text) => text,
        }
    }
}

impl From<&str> for CellChar {
    fn from(text: &str) -> Self {
        let mut bytes = [0; INLINE_BYTES];
        match (u8::try_from(text.len()), bytes.get_mut(..text.len())) {
            (Ok(len), Some(head)) => {
                head.copy_from_slice(text.as_bytes());
                Self(Repr::Inline { len, bytes })
            }
            _ => Self(Repr::Heap(text.into())),
        }
    }
}

impl Default for CellChar {
    fn default() -> Self {
        Self::from(" ")
    }
}

impl PartialEq<str> for CellChar {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl std::fmt::Debug for CellChar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.as_str().fmt(f)
    }
}

/// One column. The second column of a wide glyph has `width == 0` and empty `ch`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    /// Grapheme.
    pub ch: CellChar,
    /// Columns covered.
    pub width: u8,
    /// Attributes.
    pub style: CellStyle,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: CellChar::default(),
            width: 1,
            style: CellStyle::default(),
        }
    }
}

/// The shown cells and the cells being composed.
#[derive(Clone, Debug)]
pub struct CellBuffer {
    cols: usize,
    rows: usize,
    prev: Vec<Cell>,
    next: Vec<Cell>,
    /// Per row of `next`: `false` guarantees that every cell is the default one.
    next_non_blank: Vec<bool>,
    /// The same for `prev`.
    prev_non_blank: Vec<bool>,
    dirty_all: bool,
}

fn blank(cell: &mut Cell) {
    let style = cell.style;
    *cell = Cell {
        style,
        ..Cell::default()
    };
}

/// Draw a half-block cell over a blank one. Returns whether the cell was written.
fn put_half(cell: &mut Cell, half: HalfblockCell) -> bool {
    let rgb = |[r, g, b]: [u8; 3]| CellColor::Rgb(r, g, b);
    let (ch, fg, bg) = match half {
        HalfblockCell::Space => return false,
        HalfblockCell::Top { fg } => ("▀", rgb(fg), CellColor::Default),
        HalfblockCell::Bottom { fg } => ("▄", rgb(fg), CellColor::Default),
        HalfblockCell::Both { fg, bg } => ("▀", rgb(fg), rgb(bg)),
    };
    cell.ch = ch.into();
    cell.style = CellStyle {
        fg,
        bg,
        ..CellStyle::default()
    };
    true
}

fn color_params(out: &mut String, base: u8, color: CellColor) {
    let _ = match color {
        CellColor::Default => Ok(()),
        CellColor::Indexed(n) => write!(out, ";{base};5;{n}"),
        CellColor::Rgb(r, g, b) => write!(out, ";{base};2;{r};{g};{b}"),
    };
}

fn push_style(out: &mut String, style: CellStyle) {
    out.push_str("\x1b[0");
    for (on, code) in [(style.bold, 1), (style.dim, 2), (style.reverse, 7)] {
        if on {
            let _ = write!(out, ";{code}");
        }
    }
    color_params(out, 38, style.fg);
    color_params(out, 48, style.bg);
    out.push('m');
}

/// Apply the parameters of one SGR sequence.
fn apply_sgr(style: &mut CellStyle, params: &str) {
    let mut values = params.split(';').map(|p| {
        if p.is_empty() {
            Some(0)
        } else {
            p.parse::<u8>().ok()
        }
    });
    while let Some(value) = values.next() {
        match value {
            Some(0) => *style = CellStyle::default(),
            Some(1) => style.bold = true,
            Some(2) => style.dim = true,
            Some(7) => style.reverse = true,
            Some(22) => (style.bold, style.dim) = (false, false),
            Some(27) => style.reverse = false,
            Some(39) => style.fg = CellColor::Default,
            Some(49) => style.bg = CellColor::Default,
            Some(target @ (38 | 48)) => {
                let color = match values.next().flatten() {
                    Some(5) => values.next().flatten().map(CellColor::Indexed),
                    Some(2) => {
                        let mut next = || values.next().flatten();
                        match (next(), next(), next()) {
                            (Some(r), Some(g), Some(b)) => Some(CellColor::Rgb(r, g, b)),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                if let Some(color) = color {
                    if target == 38 {
                        style.fg = color;
                    } else {
                        style.bg = color;
                    }
                }
            }
            _ => {}
        }
    }
}

/// Consume the escape sequence at the start of `rest`, returning what follows.
fn skip_escape<'a>(rest: &'a str, style: &mut CellStyle) -> &'a str {
    let body = &rest[1..];
    if let Some(csi) = body.strip_prefix('[') {
        let Some(end) = csi.find(|c: char| ('@'..='~').contains(&c)) else {
            return "";
        };
        if csi[end..].starts_with('m') {
            apply_sgr(style, &csi[..end]);
        }
        return &csi[end + 1..];
    }
    if body.starts_with(']') || body.starts_with('_') {
        let bel = body.find('\x07').map(|at| (at, at + 1));
        let st = body.find("\x1b\\").map(|at| (at, at + 2));
        return bel
            .into_iter()
            .chain(st)
            .min()
            .map_or("", |(_, end)| &body[end..]);
    }
    body
}

impl CellBuffer {
    /// A blank buffer whose first flush draws everything.
    #[must_use]
    pub fn new(cols: usize, rows: usize) -> Self {
        let cells = vec![Cell::default(); cols * rows];
        Self {
            cols,
            rows,
            prev: cells.clone(),
            next: cells,
            next_non_blank: vec![false; rows],
            prev_non_blank: vec![false; rows],
            dirty_all: true,
        }
    }

    /// Change the size, discarding the contents.
    pub fn resize(&mut self, cols: usize, rows: usize) {
        *self = Self::new(cols, rows);
    }

    /// Make the next flush redraw every cell.
    pub fn invalidate_all(&mut self) {
        self.dirty_all = true;
    }

    /// Whether the next flush redraws every cell.
    #[must_use]
    pub const fn is_dirty_all(&self) -> bool {
        self.dirty_all
    }

    /// Blank the frame being composed.
    pub fn clear_next(&mut self) {
        for row in 0..self.rows {
            self.clear_row(row);
        }
    }

    /// Blank one composed row, doing nothing if it is blank already or out of range.
    fn clear_row(&mut self, row: usize) {
        if self.next_non_blank.get(row) != Some(&true) {
            return;
        }
        if let Some(cells) = self.row_mut(row) {
            cells.fill(Cell::default());
            self.next_non_blank[row] = false;
        }
    }

    fn row_mut(&mut self, row: usize) -> Option<&mut [Cell]> {
        (row < self.rows).then(|| &mut self.next[row * self.cols..(row + 1) * self.cols])
    }

    /// Put a grapheme of width 1 or 2. A wide glyph in the last column becomes a space.
    pub fn set_cell(&mut self, row: usize, col: usize, ch: &str, width: u8, style: CellStyle) {
        let cols = self.cols;
        let Some(cells) = self.row_mut(row) else {
            return;
        };
        if col >= cols {
            return;
        }
        let wide = width == 2 && col + 1 < cols;
        let end = col + if wide { 2 } else { 1 };
        if col > 0 && cells[col].width == 0 {
            blank(&mut cells[col - 1]);
        }
        if end < cols && cells[end].width == 0 {
            blank(&mut cells[end]);
        }
        let text = if width == 2 && !wide { " " } else { ch };
        cells[col] = Cell {
            ch: text.into(),
            width: if wide { 2 } else { 1 },
            style,
        };
        if wide {
            cells[col + 1] = Cell {
                ch: "".into(),
                width: 0,
                style,
            };
        }
        self.next_non_blank[row] = true;
    }

    /// Replace a row with the text and SGR styles of an ANSI line.
    pub fn write_ansi_line(&mut self, row: usize, line: &str) {
        if row >= self.rows {
            return;
        }
        self.clear_row(row);
        let mut style = CellStyle::default();
        let mut col = 0;
        let mut rest = line;
        while !rest.is_empty() {
            if rest.starts_with('\x1b') {
                rest = skip_escape(rest, &mut style);
                continue;
            }
            let (text, tail) = rest.split_at(rest.find('\x1b').unwrap_or(rest.len()));
            rest = tail;
            for grapheme in split_graphemes(text) {
                let width: u8 = match grapheme_width(grapheme) {
                    0 => continue,
                    1 => 1,
                    _ => 2,
                };
                if col + usize::from(width) > self.cols {
                    return;
                }
                self.set_cell(row, col, grapheme, width, style);
                col += usize::from(width);
            }
        }
    }

    /// Put half-block cells starting at `start_row`, replacing those rows.
    pub fn write_halfblock_grid(&mut self, start_row: usize, grid: &HalfblockGrid) {
        for row in 0..grid.rows {
            let target = start_row + row;
            self.clear_row(target);
            let Some(cells) = self.row_mut(target) else {
                return;
            };
            let mut written = false;
            for (col, cell) in cells.iter_mut().enumerate().take(grid.cols) {
                if let Some(&half) = grid.cells.get(row * grid.cols + col) {
                    written |= put_half(cell, half);
                }
            }
            self.next_non_blank[target] = written;
        }
    }

    /// Put a `box_cols` x `box_rows` rectangle of row-major half-block cells at
    /// (`start_row + min_row`, `min_col`).
    ///
    /// Spaces and everything outside the rectangle are left alone, so the caller must have
    /// blanked the area with [`Self::clear_next`].
    pub fn write_halfblock_rect(
        &mut self,
        start_row: usize,
        min_col: usize,
        min_row: usize,
        box_cols: usize,
        box_rows: usize,
        grid_cells: &[HalfblockCell],
    ) {
        if box_cols == 0 {
            return;
        }
        for (row, halves) in grid_cells.chunks(box_cols).take(box_rows).enumerate() {
            let target = start_row + min_row + row;
            let Some(cells) = self.row_mut(target) else {
                return;
            };
            let mut written = false;
            for (cell, &half) in cells.iter_mut().skip(min_col).zip(halves) {
                written |= put_half(cell, half);
            }
            self.next_non_blank[target] |= written;
        }
    }

    /// The bytes that turn the shown cells into the composed ones; empty if they are equal.
    pub fn flush_diff(&mut self) -> String {
        let mut out = String::new();
        let mut cursor = None;
        let mut active = CellStyle::default();
        for row in 0..self.rows {
            let range = row * self.cols..(row + 1) * self.cols;
            let next = &self.next[range.clone()];
            let prev = &mut self.prev[range];
            let non_blank = self.next_non_blank[row];
            if !self.dirty_all {
                if !non_blank && !self.prev_non_blank[row] {
                    continue;
                }
                if next == &*prev {
                    self.prev_non_blank[row] = non_blank;
                    continue;
                }
            }
            for (col, (cell, shown)) in next.iter().zip(prev).enumerate() {
                let changed = shown != cell;
                // Trailing columns of wide glyphs are synced too, though they draw nothing.
                if changed {
                    shown.clone_from(cell);
                }
                if cell.width == 0 || !(self.dirty_all || changed) {
                    continue;
                }
                if cursor != Some((row, col)) {
                    let _ = write!(out, "\x1b[{};{}H", row + 1, col + 1);
                }
                if cell.style != active {
                    push_style(&mut out, cell.style);
                    active = cell.style;
                }
                out.push_str(cell.ch.as_str());
                cursor = Some((row, col + usize::from(cell.width)));
            }
            self.prev_non_blank[row] = non_blank;
        }
        if active != CellStyle::default() {
            out.push_str("\x1b[0m");
        }
        self.dirty_all = false;
        out
    }
}

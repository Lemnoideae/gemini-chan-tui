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

/// One column. The second column of a wide glyph has `width == 0` and empty `ch`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    /// Grapheme.
    pub ch: String,
    /// Columns covered.
    pub width: u8,
    /// Attributes.
    pub style: CellStyle,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: " ".to_owned(),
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
    dirty_all: bool,
}

fn blank(cell: &mut Cell) {
    let style = cell.style;
    *cell = Cell {
        style,
        ..Cell::default()
    };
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

    /// Blank the frame being composed.
    pub fn clear_next(&mut self) {
        self.next.fill(Cell::default());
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
            ch: text.to_owned(),
            width: if wide { 2 } else { 1 },
            style,
        };
        if wide {
            cells[col + 1] = Cell {
                ch: String::new(),
                width: 0,
                style,
            };
        }
    }

    /// Replace a row with the text and SGR styles of an ANSI line.
    pub fn write_ansi_line(&mut self, row: usize, line: &str) {
        let Some(cells) = self.row_mut(row) else {
            return;
        };
        cells.fill(Cell::default());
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
        let rgb = |[r, g, b]: [u8; 3]| CellColor::Rgb(r, g, b);
        for row in 0..grid.rows {
            let Some(cells) = self.row_mut(start_row + row) else {
                return;
            };
            cells.fill(Cell::default());
            for (col, cell) in cells.iter_mut().enumerate().take(grid.cols) {
                let (ch, fg, bg) = match grid.cells.get(row * grid.cols + col) {
                    None | Some(HalfblockCell::Space) => continue,
                    Some(&HalfblockCell::Top { fg }) => ("▀", rgb(fg), CellColor::Default),
                    Some(&HalfblockCell::Bottom { fg }) => ("▄", rgb(fg), CellColor::Default),
                    Some(&HalfblockCell::Both { fg, bg }) => ("▀", rgb(fg), rgb(bg)),
                };
                ch.clone_into(&mut cell.ch);
                cell.style = CellStyle {
                    fg,
                    bg,
                    ..CellStyle::default()
                };
            }
        }
    }

    /// The bytes that turn the shown cells into the composed ones; empty if they are equal.
    pub fn flush_diff(&mut self) -> String {
        let mut out = String::new();
        if !self.dirty_all && self.prev == self.next {
            return out;
        }
        let mut cursor = None;
        let mut active = CellStyle::default();
        for (index, cell) in self.next.iter().enumerate() {
            if cell.width == 0 || (!self.dirty_all && self.prev[index] == *cell) {
                continue;
            }
            let (row, col) = (index / self.cols, index % self.cols);
            if cursor != Some((row, col)) {
                let _ = write!(out, "\x1b[{};{}H", row + 1, col + 1);
            }
            if cell.style != active {
                push_style(&mut out, cell.style);
                active = cell.style;
            }
            out.push_str(&cell.ch);
            cursor = Some((row, col + usize::from(cell.width)));
        }
        if active != CellStyle::default() {
            out.push_str("\x1b[0m");
        }
        self.prev.clone_from(&self.next);
        self.dirty_all = false;
        out
    }
}

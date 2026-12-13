//! The double-buffered diff (C3).
use gc_frames::decode::DecodedFrame;
use gc_tui::render::{
    cell_diff::{CellBuffer, CellStyle},
    halfblock::{HalfblockCell, HalfblockGrid, render_halfblock_grid},
};

fn drawn(cols: usize, rows: usize, lines: &[&str]) -> CellBuffer {
    let mut buffer = CellBuffer::new(cols, rows);
    for (row, line) in lines.iter().enumerate() {
        buffer.write_ansi_line(row, line);
    }
    let _ = buffer.flush_diff();
    buffer
}

#[test]
fn c3_unchanged_frames_should_emit_no_bytes() {
    let lines = ["\x1b[1;38;5;141mheader\x1b[0m", "한글 😀 text"];
    let mut buffer = drawn(20, 2, &lines);
    for _ in 0..3 {
        buffer.clear_next();
        for (row, line) in lines.iter().enumerate() {
            buffer.write_ansi_line(row, line);
        }
        assert_eq!(buffer.flush_diff(), "");
    }
}

#[test]
fn first_flush_should_draw_every_cell() {
    let mut buffer = CellBuffer::new(3, 2);
    assert_eq!(buffer.flush_diff(), "\x1b[1;1H   \x1b[2;1H   ");
    assert_eq!(buffer.flush_diff(), "");
}

#[test]
fn single_change_should_emit_only_that_cell() {
    let mut buffer = drawn(10, 2, &["abcdef", "ghij"]);
    buffer.write_ansi_line(1, "gXij");
    assert_eq!(buffer.flush_diff(), "\x1b[2;2HX");
}

#[test]
fn neighbors_should_share_a_cursor_move_across_rows() {
    let mut buffer = drawn(6, 3, &["aaaaaa", "bbbbbb", "cccccc"]);
    buffer.write_ansi_line(0, "aXXaYa");
    buffer.write_ansi_line(2, "ccccZZ");
    assert_eq!(buffer.flush_diff(), "\x1b[1;2HXX\x1b[1;5HY\x1b[3;5HZZ");
}

#[test]
fn styles_should_be_set_and_reset() {
    let mut buffer = drawn(4, 1, &["ab"]);
    buffer.write_ansi_line(0, "\x1b[2;7;38;2;1;2;3;48;5;9ma\x1b[0mb");
    assert_eq!(
        buffer.flush_diff(),
        "\x1b[1;1H\x1b[0;2;7;38;2;1;2;3;48;5;9ma\x1b[0m"
    );
}

#[test]
fn overwritten_wide_glyphs_should_be_cleared() {
    let mut buffer = drawn(6, 1, &["한글ab"]);
    buffer.write_ansi_line(0, "x 글ab");
    assert_eq!(buffer.flush_diff(), "\x1b[1;1Hx ");

    let style = CellStyle::default();
    let mut buffer = drawn(6, 1, &["한글ab"]);
    // Over the second half of the first glyph and into the first half of the next.
    buffer.set_cell(0, 1, "😀", 2, style);
    assert_eq!(buffer.flush_diff(), "\x1b[1;1H 😀 ");

    let mut buffer = drawn(4, 1, &["abcd"]);
    buffer.set_cell(0, 3, "한", 2, style);
    assert_eq!(buffer.flush_diff(), "\x1b[1;4H ");
    buffer.set_cell(5, 0, "x", 1, style);
    buffer.set_cell(0, 9, "x", 1, style);
    assert_eq!(buffer.flush_diff(), "");
}

#[test]
fn invalidate_and_resize_should_redraw() {
    let mut buffer = drawn(2, 1, &["ab"]);
    buffer.invalidate_all();
    assert_eq!(buffer.flush_diff(), "\x1b[1;1Hab");
    buffer.resize(3, 1);
    assert_eq!(buffer.flush_diff(), "\x1b[1;1H   ");
}

#[test]
fn halfblock_grid_should_equal_its_ansi_lines() {
    // Every combination of opaque and transparent pixel pairs.
    let frame = DecodedFrame {
        width: 4,
        height: 2,
        // Alpha per pixel, top row then bottom row: both, top, bottom, neither.
        rgba: [255_u8, 255, 0, 0, 255, 0, 255, 0]
            .into_iter()
            .zip(0_u8..)
            .flat_map(|(alpha, i)| [i * 30, 10, 20, alpha])
            .collect(),
    };
    let grid = render_halfblock_grid(&frame, 4, 1, None);
    let mut direct = CellBuffer::new(6, 2);
    let mut parsed = direct.clone();
    direct.write_halfblock_grid(1, &grid);
    for (row, line) in grid.to_ansi_lines().iter().enumerate() {
        parsed.write_ansi_line(1 + row, line);
    }
    let output = direct.flush_diff();
    assert!(output.contains('▀') && output.contains('▄'));
    assert_eq!(output, parsed.flush_diff());
}

#[test]
fn halfblock_rect_should_equal_the_padded_grid() {
    let fg = [1, 2, 3];
    let part = [
        HalfblockCell::Top { fg },
        HalfblockCell::Space,
        HalfblockCell::Bottom { fg },
        HalfblockCell::Both { fg, bg: [4, 5, 6] },
    ];
    // The same 2x2 rectangle at column 3, row 1 of a 6x4 grid.
    let mut cells = vec![HalfblockCell::Space; 24];
    cells[9..11].copy_from_slice(&part[..2]);
    cells[15..17].copy_from_slice(&part[2..]);
    let grid = HalfblockGrid {
        cols: 6,
        rows: 4,
        cells,
    };
    let mut full = CellBuffer::new(6, 5);
    let mut rect = full.clone();
    full.write_halfblock_grid(1, &grid);
    rect.write_halfblock_rect(1, 3, 1, 2, 2, &part);
    assert_eq!(full.flush_diff(), rect.flush_diff());

    // Cut at the right and bottom edges.
    let mut cut = CellBuffer::new(4, 2);
    let _ = cut.flush_diff();
    cut.write_halfblock_rect(0, 3, 1, 2, 2, &part);
    assert_eq!(cut.flush_diff(), "\x1b[2;4H\x1b[0;38;2;1;2;3m▀\x1b[0m");
    cut.write_halfblock_rect(0, 9, 9, 2, 2, &part);
    cut.write_halfblock_rect(0, 0, 0, 0, 0, &[]);
    assert_eq!(cut.flush_diff(), "");
}

#[test]
fn wide_glyph_tails_should_stay_in_sync() {
    let long = "👨‍👩‍👧‍👦";
    let mut buffer = drawn(6, 1, &["abcdef"]);
    for (line, diff) in [
        ("한글ef", "\x1b[1;1H한글"),
        ("abcdef", "\x1b[1;1Habcd"),
        ("한글ef", "\x1b[1;1H한글"),
    ] {
        for expected in [diff, ""] {
            buffer.clear_next();
            buffer.write_ansi_line(0, line);
            assert_eq!(buffer.flush_diff(), expected, "{line}");
        }
    }
    // A grapheme too long to be stored inline.
    let style = CellStyle::default();
    buffer.set_cell(0, 0, long, 2, style);
    assert_eq!(buffer.flush_diff(), format!("\x1b[1;1H{long}"));
    buffer.set_cell(0, 0, long, 2, style);
    assert_eq!(buffer.flush_diff(), "");
}

#[test]
fn sparse_rows_should_diff_like_full_comparisons() {
    let mut buffer = drawn(5, 4, &["ab", "", "", "cd"]);
    // A row left unwritten after the clear is blanked on screen; blank rows stay silent.
    buffer.clear_next();
    buffer.write_ansi_line(0, "ab");
    assert_eq!(buffer.flush_diff(), "\x1b[4;1H  ");
    assert_eq!(buffer.flush_diff(), "");
    // Spaces written over blank rows change nothing.
    buffer.write_ansi_line(1, "     ");
    assert_eq!(buffer.flush_diff(), "");
    // Rewriting a row in place with a shorter line blanks the remainder.
    buffer.write_ansi_line(0, "a");
    assert_eq!(buffer.flush_diff(), "\x1b[1;2H ");
    buffer.write_ansi_line(0, "");
    assert_eq!(buffer.flush_diff(), "\x1b[1;1H ");
    // A styled space is visible, and so is its removal.
    buffer.set_cell(
        2,
        4,
        " ",
        1,
        CellStyle {
            reverse: true,
            ..CellStyle::default()
        },
    );
    assert_eq!(buffer.flush_diff(), "\x1b[3;5H\x1b[0;7m \x1b[0m");
    buffer.clear_next();
    assert_eq!(buffer.flush_diff(), "\x1b[3;5H ");
}

#[test]
fn halfblock_rows_should_be_replaced_and_cleared() {
    let fg = [1, 2, 3];
    let grid = |cells: Vec<HalfblockCell>| HalfblockGrid {
        cols: 2,
        rows: 2,
        cells,
    };
    let mut full = vec![HalfblockCell::Top { fg }; 4];
    let mut buffer = drawn(2, 3, &["hi"]);
    buffer.write_halfblock_grid(1, &grid(full.clone()));
    let _ = buffer.flush_diff();
    full[1] = HalfblockCell::Space;
    full[2..].fill(HalfblockCell::Space);
    buffer.write_halfblock_grid(1, &grid(full));
    assert_eq!(buffer.flush_diff(), "\x1b[2;2H \x1b[3;1H  ");
    buffer.clear_next();
    assert_eq!(buffer.flush_diff(), "\x1b[1;1H  \x1b[2;1H ");
    // A rectangle of spaces leaves what a previous writer put in the row.
    buffer.write_ansi_line(0, "hi");
    buffer.write_halfblock_rect(0, 0, 0, 2, 1, &[HalfblockCell::Space; 2]);
    assert_eq!(buffer.flush_diff(), "\x1b[1;1Hhi");
    buffer.clear_next();
    assert_eq!(buffer.flush_diff(), "\x1b[1;1H  ");
}

#[test]
fn invalidation_and_resize_should_draw_blank_rows_too() {
    let mut buffer = drawn(2, 3, &["", "한"]);
    assert!(!buffer.is_dirty_all());
    buffer.invalidate_all();
    assert!(buffer.is_dirty_all());
    assert_eq!(buffer.flush_diff(), "\x1b[1;1H  \x1b[2;1H한\x1b[3;1H  ");
    buffer.resize(1, 2);
    assert!(buffer.is_dirty_all());
    assert_eq!(buffer.flush_diff(), "\x1b[1;1H \x1b[2;1H ");
    buffer.clear_next();
    assert_eq!(buffer.flush_diff(), "");
}

//! The double-buffered diff (C3).
use gc_frames::decode::DecodedFrame;
use gc_tui::render::{
    cell_diff::{CellBuffer, CellStyle},
    halfblock::render_halfblock_grid,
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

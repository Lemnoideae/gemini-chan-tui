//! `text.mjs` parity.
mod common;

use common::{int, list, string};
use gc_tui::text;
use serde_json::{Value, json};

#[test]
fn text_should_match_node() -> anyhow::Result<()> {
    let vectors: Value = serde_json::from_str(include_str!("vectors/text.json"))?;
    for case in list(&vectors, "strings")? {
        let input = string(&case["i"])?;
        assert_eq!(
            text::strip_ansi(input),
            string(&case["strip"])?,
            "{input:?}"
        );
        assert_eq!(
            json!(text::split_graphemes(input)),
            case["graphemes"],
            "{input:?}"
        );
        assert_eq!(
            text::display_width(input),
            int::<usize>(&case["width"])?,
            "{input:?}"
        );
        assert_eq!(
            text::grapheme_width(input),
            int::<usize>(&case["graphemeWidth"])?,
            "{input:?}"
        );
        for row in list(case, "truncate")? {
            let out = text::truncate_display(input, int(&row[0])?);
            assert_eq!(out, string(&row[1])?, "{input:?} {row}");
        }
        for row in list(case, "pad")? {
            let out = text::pad_right(input, int(&row[0])?);
            assert_eq!(out, string(&row[1])?, "{input:?} {row}");
        }
        for row in list(case, "wrap")? {
            let out = text::wrap_text(input, int(&row[0])?, int(&row[1])?);
            assert_eq!(json!(out), row[2], "{input:?} {row}");
        }
    }
    for row in list(&vectors, "chars")? {
        let ch = char::from_u32(int(&row[0])?).unwrap_or_default();
        assert_eq!(text::char_width(ch), int::<usize>(&row[1])?, "{row}");
    }
    Ok(())
}

#[test]
fn zero_lines_should_yield_one_empty_line() {
    assert_eq!(text::wrap_text("hello", 10, 0), [""]);
}

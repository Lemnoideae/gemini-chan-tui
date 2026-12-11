//! Terminal widths for already segmented graphemes, matching the JS text helpers.
use serde_json::Value;
use std::sync::OnceLock;
use unicode_segmentation::UnicodeSegmentation;

/// Iterate over extended grapheme clusters for use by name and terminal rendering.
///
/// Segmentation uses Unicode UAX #29; ICU version-specific differences may occur.
pub fn graphemes(text: &str) -> impl Iterator<Item = &str> {
    UnicodeSegmentation::graphemes(text, true)
}

/// Measure a string's display width using grapheme segmentation.
#[must_use]
pub fn display_width(text: &str) -> usize {
    graphemes(text).map(grapheme_width).sum()
}

fn properties() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../tests/vectors/name-width-properties.json"
        ))
        .unwrap_or(Value::Null)
    })
}
fn has_property(name: &str, cp: u32) -> bool {
    let Some(ranges) = properties().get(name).and_then(Value::as_array) else {
        return false;
    };
    let index = ranges.partition_point(|range| {
        range
            .get(1)
            .and_then(Value::as_u64)
            .is_some_and(|end| end < u64::from(cp))
    });
    ranges
        .get(index)
        .and_then(|range| range.get(0))
        .and_then(Value::as_u64)
        .is_some_and(|start| start <= u64::from(cp))
}
fn is_wide(cp: u32) -> bool {
    matches!(cp, 0x1100..=0x115f | 0x2329..=0x232a | 0x2e80..=0x303e | 0x3040..=0x3247 | 0x3250..=0x4dbf | 0x4e00..=0xa4cf | 0xa960..=0xa97f | 0xac00..=0xd7a3 | 0xf900..=0xfaff | 0xfe10..=0xfe19 | 0xfe30..=0xfe6f | 0xff01..=0xff60 | 0xffe0..=0xffe6 | 0x1f300..=0x1faff | 0x20000..=0x3fffd)
}

/// Return the JS terminal width of one Unicode scalar.
#[must_use]
pub fn char_width(ch: char) -> usize {
    let cp = u32::from(ch);
    if cp < 32
        || (0x7f..0xa0).contains(&cp)
        || matches!(cp, 0xfe0e | 0xfe0f | 0x200d | 0x0300..=0x036f | 0x1ab0..=0x1aff | 0x20d0..=0x20ff)
    {
        return 0;
    }
    if is_wide(cp) || has_property("presentation", cp) {
        2
    } else {
        1
    }
}

/// Return the JS terminal width of one **already segmented** grapheme cluster.
#[must_use]
pub fn grapheme_width(segment: &str) -> usize {
    let chars: Vec<char> = segment.chars().collect();
    if chars.len() == 1 {
        return char_width(chars[0]);
    }
    let emoji = chars.iter().any(|c| has_property("emoji", u32::from(*c)));
    if emoji && (segment.contains('\u{fe0f}') || segment.contains('\u{200d}')) {
        return 2;
    }
    if chars.len() == 2
        && chars
            .iter()
            .all(|c| (0x1f1e6..=0x1f1ff).contains(&u32::from(*c)))
    {
        return 2;
    }
    let keycap = matches!(chars.as_slice(), [digit, '\u{20e3}'] if digit.is_ascii_digit() || *digit == '#' || *digit == '*')
        || matches!(chars.as_slice(), [digit, '\u{fe0f}', '\u{20e3}'] if digit.is_ascii_digit() || *digit == '#' || *digit == '*');
    if keycap {
        return 2;
    }
    let sum: usize = chars.into_iter().map(char_width).sum();
    if emoji { sum.min(2) } else { sum }
}

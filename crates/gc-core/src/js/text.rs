//! String helpers: the JavaScript whitespace set and UTF-16 lengths.

/// `LineTerminator` (ECMA-262 §12.3): LF, CR, U+2028, U+2029. Regular expression `.` does not
/// match these.
#[must_use]
pub fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `WhiteSpace` or `LineTerminator` (ECMA-262 §12.2, §12.3): the set `String.prototype.trim`
/// removes and regular expression `\s` matches. `Zs` is taken from Unicode 16, where U+180E is no
/// longer a space separator.
#[must_use]
pub fn is_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'..='\u{000d}'
            | '\u{0020}'
            | '\u{00a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

/// `String.prototype.trim`.
#[must_use]
pub fn trim(s: &str) -> &str {
    s.trim_matches(is_whitespace)
}

/// Capital letters whose lowercase mapping Unicode 18 added. Rust 1.100 maps them; Node v26
/// (ICU 78, Unicode 17) leaves them unchanged, so [`to_lower_case`] does too. The oracle compares
/// every code point, so a Node upgrade that maps them fails it and this list goes.
const UNMAPPED_IN_NODE: &[char] = &[
    '\u{a7dd}',
    '\u{a7e2}',
    '\u{ab6c}',
    '\u{ab6d}',
    '\u{1df40}',
    '\u{1df48}',
    '\u{1df4a}',
    '\u{1df4d}',
    '\u{1df51}',
    '\u{1df68}',
    '\u{1df6a}',
    '\u{1df6c}',
    '\u{1df6e}',
    '\u{1df72}',
    '\u{1df74}',
    '\u{1df76}',
    '\u{1df78}',
    '\u{1df7a}',
    '\u{1df7c}',
    '\u{1df7e}',
];

/// `String.prototype.toLowerCase`: full Unicode lowercase mapping with the final-sigma rule,
/// which Rust's [`str::to_lowercase`] also applies, except for the Unicode 18 additions in
/// `UNMAPPED_IN_NODE`. Around one of those, final sigma is decided within each side, a divergence
/// no realistic input reaches.
#[must_use]
pub fn to_lower_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find(UNMAPPED_IN_NODE) {
        out.push_str(&rest[..at].to_lowercase());
        let kept = rest[at..].chars().next().map_or(0, char::len_utf8);
        out.push_str(&rest[at..at + kept]);
        rest = &rest[at + kept..];
    }
    out.push_str(&rest.to_lowercase());
    out
}

/// `String.prototype.length`: the number of UTF-16 code units.
#[must_use]
pub fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// `String.prototype.slice(start, end)` with indices already clamped to `0..=len`, in UTF-16 code
/// units. Half of a cut surrogate pair becomes U+FFFD.
#[must_use]
pub fn utf16_slice(s: &str, start: usize, end: usize) -> String {
    let units: Vec<u16> = s
        .encode_utf16()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect();
    String::from_utf16_lossy(&units)
}

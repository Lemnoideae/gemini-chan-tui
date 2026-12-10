//! Number conversions: `Number::toString`, `StringToNumber`, `Number.prototype.toFixed` and
//! `Math.round` (ECMA-262 §6.1.6.1.20, §7.1.4.1.1, §21.1.3.3, §21.3.2.28).

use super::text::trim;

/// `Number::toString(x)` in radix 10: `NaN`, `Infinity`, `-Infinity`, `0` for `-0`, and the
/// shortest round-trip digits otherwise.
#[must_use]
pub fn number_to_string(x: f64) -> String {
    if x.is_nan() {
        "NaN".to_owned()
    } else if x.is_infinite() {
        if x > 0.0 { "Infinity" } else { "-Infinity" }.to_owned()
    } else {
        let mut out = String::new();
        crate::json::write_number(&mut out, x);
        out
    }
}

/// `Math.round(x)`: the nearest integer, halves toward +∞. `-0` and values in `[-0.5, 0)` give
/// `-0`. Computing `x - floor(x)` is exact, unlike `floor(x + 0.5)`, which rounds
/// `0.49999999999999994` up.
#[must_use]
pub fn math_round(x: f64) -> f64 {
    let floor = x.floor();
    let rounded = if x - floor >= 0.5 { floor + 1.0 } else { floor };
    if rounded == 0.0 && x.is_sign_negative() {
        -0.0
    } else {
        rounded
    }
}

/// `Number.prototype.toFixed(digits)` for `digits <= 100`.
///
/// Below 1e21 the result has `digits` fraction digits of the integer `n` closest to
/// `x × 10^digits`, taking the larger `n` on an exact tie. Rust's `{:.N}` is exact too but breaks
/// ties to even, so ties are rounded here: `x × 10^digits` ends in exactly `.5` only when
/// `x × 2^(digits+1)` is an odd integer, and then `x` has exactly `digits + 1` fraction digits.
#[must_use]
pub fn to_fixed(x: f64, digits: usize) -> String {
    if x.is_nan() {
        return "NaN".to_owned();
    }
    if x.abs() >= 1e21 {
        return number_to_string(x);
    }
    // `-0 < 0` is false, so `-0` prints without a sign.
    let (sign, x) = if x < 0.0 { ("-", -x) } else { ("", x.abs()) };
    let scaled = x * 2f64.powi(i32::try_from(digits).unwrap_or(i32::MAX).saturating_add(1));
    // An integer is odd when halving it leaves a fraction; both checks are exact.
    let tie = scaled.fract() == 0.0 && (scaled / 2.0).fract() != 0.0;
    let body = if tie {
        round_last_five_up(&format!("{x:.prec$}", prec = digits + 1))
    } else {
        format!("{x:.digits$}")
    };
    format!("{sign}{body}")
}

/// Drops the final `5` of an exact decimal and rounds the remaining digits up.
fn round_last_five_up(exact: &str) -> String {
    let mut digits: Vec<u8> = exact.as_bytes()[..exact.len() - 1].to_vec();
    if digits.last() == Some(&b'.') {
        digits.pop();
    }
    let mut carry = true;
    for byte in digits.iter_mut().rev() {
        match *byte {
            b'.' => {}
            b'9' => *byte = b'0',
            _ => {
                *byte += 1;
                carry = false;
                break;
            }
        }
    }
    if carry {
        digits.insert(0, b'1');
    }
    String::from_utf8(digits).unwrap_or_default()
}

/// `StringToNumber`: JavaScript whitespace is trimmed, the empty string is `0`, and anything that
/// is not a decimal literal, `Infinity` with an optional sign, or an unsigned `0x`/`0o`/`0b`
/// integer is `NaN`.
#[must_use]
pub fn string_to_number(text: &str) -> f64 {
    let s = trim(text);
    match s {
        "" => return 0.0,
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let bytes = s.as_bytes();
    if bytes.len() > 2 && bytes[0] == b'0' {
        let bits = match bytes[1] {
            b'x' | b'X' => Some(4),
            b'o' | b'O' => Some(3),
            b'b' | b'B' => Some(1),
            _ => None,
        };
        if let Some(bits) = bits {
            return radix_integer(&s[2..], bits);
        }
    }
    if is_decimal_literal(s) {
        s.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// `[+-]? (digits [. digits?] | . digits) ([eE] [+-]? digits)?`, which Rust's `f64` parser then
/// rounds correctly. Checking first keeps out what Rust accepts and JavaScript does not (`inf`,
/// `NaN`, `infinity`).
fn is_decimal_literal(s: &str) -> bool {
    let body = s.strip_prefix(['+', '-']).unwrap_or(s);
    let (mantissa, exponent) = match body.find(['e', 'E']) {
        Some(at) => (&body[..at], Some(&body[at + 1..])),
        None => (body, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    let mantissa_ok =
        digits(whole) && digits(fraction) && !(whole.is_empty() && fraction.is_empty());
    let exponent_ok = exponent.is_none_or(|e| {
        let e = e.strip_prefix(['+', '-']).unwrap_or(e);
        !e.is_empty() && digits(e)
    });
    mantissa_ok && exponent_ok
}

/// The value of a `0x`/`0o`/`0b` digit string, rounded to the nearest `f64` (ties to even), or
/// `NaN` when a digit is invalid or missing.
fn radix_integer(digits: &str, bits: u32) -> f64 {
    let radix = 1u32 << bits;
    // `top` keeps the first 64 significant bits; `shift` counts the bits after them and `sticky`
    // records whether any of those was set.
    let mut top: u64 = 0;
    let mut shift: i32 = 0;
    let mut sticky = false;
    for c in digits.chars() {
        let Some(digit) = c.to_digit(radix) else {
            return f64::NAN;
        };
        for i in (0..bits).rev() {
            let bit = (digit >> i) & 1 == 1;
            if top >> 63 == 0 {
                top = (top << 1) | u64::from(bit);
            } else {
                shift = shift.saturating_add(1);
                sticky |= bit;
            }
        }
    }
    let significant = 64 - top.leading_zeros();
    if significant <= 53 {
        // Exact: fewer than 64 significant bits means nothing was shifted out.
        #[expect(clippy::cast_precision_loss, reason = "at most 53 significant bits")]
        return top as f64;
    }
    let drop = significant - 53;
    let mut mantissa = top >> drop;
    let rest = top & ((1u64 << drop) - 1);
    let half = 1u64 << (drop - 1);
    if rest > half || (rest == half && (sticky || mantissa & 1 == 1)) {
        mantissa += 1;
    }
    let exponent = shift.saturating_add(i32::try_from(drop).unwrap_or(i32::MAX));
    #[expect(clippy::cast_precision_loss, reason = "at most 2^53, exact")]
    let mantissa = mantissa as f64;
    // Multiplying by a power of two is exact until it overflows to Infinity, as JavaScript does.
    if exponent > 1023 {
        f64::INFINITY
    } else {
        mantissa * 2f64.powi(exponent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_fixed_should_round_exact_ties_up() {
        assert_eq!(to_fixed(1.25, 1), "1.3");
        assert_eq!(to_fixed(0.5, 0), "1");
        assert_eq!(to_fixed(9.95, 1), "9.9");
        assert_eq!(to_fixed(-0.0, 1), "0.0");
        assert_eq!(to_fixed(-0.04, 1), "-0.0");
        assert_eq!(to_fixed(99.75, 1), "99.8");
        assert_eq!(to_fixed(9.5, 0), "10");
        assert_eq!(to_fixed(1e21, 1), "1e+21");
    }

    #[test]
    fn string_to_number_should_follow_javascript_grammar() {
        assert_eq!(string_to_number(" 12 "), 12.0);
        assert!(string_to_number("inf").is_nan());
        assert!(string_to_number("-0x10").is_nan());
        assert_eq!(string_to_number("0x10"), 16.0);
        assert_eq!(string_to_number(".5e1"), 5.0);
        assert!(string_to_number("1e").is_nan());
        assert_eq!(string_to_number("\u{feff}"), 0.0);
    }
}

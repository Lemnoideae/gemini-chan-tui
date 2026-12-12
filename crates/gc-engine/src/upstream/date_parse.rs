//! ECMAScript Date Time String Format parsing.
//!
//! Non-ISO strings and V8 extensions such as space separators, lowercase `t`
//! and `z`, and fractions with other than three digits return `NaN`.

use crate::clock::LocalClock;

/// Parse an ECMAScript date-time string in the system local time zone.
///
/// Returns `NaN` for unsupported formats or values outside JavaScript `TimeClip`.
#[must_use]
pub fn parse_iso_date(input: &str) -> f64 {
    parse_iso_date_with_clock(input, &LocalClock::system())
}

/// Parse an ECMAScript date-time string using an explicit local clock.
///
/// Date-only forms are UTC; date-times without an offset use the clock's zone.
/// For local years outside Jiff's range, a 400-year equivalent is used for the
/// zone offset. Arbitrary timezone histories outside that range can differ.
#[must_use]
pub fn parse_iso_date_with_clock(input: &str, clock: &LocalClock) -> f64 {
    parse(input, clock).unwrap_or(f64::NAN)
}

fn number(bytes: &[u8]) -> Option<i64> {
    if bytes.is_empty() {
        return None;
    }
    bytes.iter().try_fold(0_i64, |n, b| {
        b.is_ascii_digit().then(|| n * 10 + i64::from(*b - b'0'))
    })
}

fn days_from_civil(mut year: i64, month: i64, day: i64) -> i64 {
    year -= i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

#[expect(
    clippy::cast_precision_loss,
    reason = "TimeClip integers are exactly representable"
)]
fn parse(input: &str, clock: &LocalClock) -> Option<f64> {
    let b = input.as_bytes();
    let (year, mut pos) = if matches!(b.first(), Some(b'+' | b'-')) {
        let magnitude = number(b.get(1..7)?)?;
        if b[0] == b'-' && magnitude == 0 {
            return None;
        }
        (if b[0] == b'-' { -magnitude } else { magnitude }, 7)
    } else {
        (number(b.get(..4)?)?, 4)
    };
    let mut month = 1;
    let mut day = 1;
    if b.get(pos) == Some(&b'-') {
        month = number(b.get(pos + 1..pos + 3)?)?;
        pos += 3;
        if b.get(pos) == Some(&b'-') {
            day = number(b.get(pos + 1..pos + 3)?)?;
            pos += 3;
        }
    }
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut time = 0;
    let mut offset = Some(0_i64);
    if pos < b.len() {
        if b[pos] != b'T' {
            return None;
        }
        pos += 1;
        let hour = number(b.get(pos..pos + 2)?)?;
        if b.get(pos + 2) != Some(&b':') {
            return None;
        }
        let minute = number(b.get(pos + 3..pos + 5)?)?;
        pos += 5;
        let mut second = 0;
        let mut milli = 0;
        if b.get(pos) == Some(&b':') {
            second = number(b.get(pos + 1..pos + 3)?)?;
            pos += 3;
            if b.get(pos) == Some(&b'.') {
                milli = number(b.get(pos + 1..pos + 4)?)?;
                pos += 4;
            }
        }
        if hour > 24
            || minute > 59
            || second > 59
            || (hour == 24 && (minute != 0 || second != 0 || milli != 0))
        {
            return None;
        }
        time = ((hour * 60 + minute) * 60 + second) * 1000 + milli;
        offset = match b.get(pos) {
            Some(b'Z') => {
                pos += 1;
                Some(0)
            }
            Some(sign @ (b'+' | b'-')) => {
                let hour = number(b.get(pos + 1..pos + 3)?)?;
                if b.get(pos + 3) != Some(&b':') {
                    return None;
                }
                let minute = number(b.get(pos + 4..pos + 6)?)?;
                if hour > 23 || minute > 59 {
                    return None;
                }
                pos += 6;
                Some((if *sign == b'+' { 1 } else { -1 }) * (hour * 60 + minute) * 60_000)
            }
            None => None,
            _ => return None,
        };
    }
    if pos != b.len() {
        return None;
    }
    let civil_ms = days_from_civil(year, month, day) * 86_400_000 + time;
    let result = if let Some(offset) = offset {
        civil_ms - offset
    } else {
        local_millis(civil_ms, year, clock)?
    };
    (result.abs() <= 8_640_000_000_000_000).then_some(result as f64)
}

fn local_millis(civil_ms: i64, year: i64, clock: &LocalClock) -> Option<i64> {
    let (mapped, shift) = if jiff::Timestamp::from_millisecond(civil_ms).is_ok() {
        (civil_ms, 0)
    } else {
        let base = if year < 0 { 100 } else { 9000 };
        let equivalent = base + (year - base).rem_euclid(400);
        let shift = (days_from_civil(year, 1, 1) - days_from_civil(equivalent, 1, 1)) * 86_400_000;
        (civil_ms - shift, shift)
    };
    let utc = jiff::Timestamp::from_millisecond(mapped)
        .ok()?
        .to_zoned_datetime(jiff::tz::TimeZone::UTC);
    utc.datetime()
        .to_zoned_datetime(clock.zone().clone())
        .ok()?
        .timestamp()
        .as_millisecond()
        .checked_add(shift)
}

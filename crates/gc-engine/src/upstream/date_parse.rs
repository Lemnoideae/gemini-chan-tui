//! JavaScript date-string parser, currently a subset of ISO syntax.

/// Parse supported JavaScript date strings in a supplied local time zone.
///
/// This is incomplete: besides ISO-like inputs it accepts a subset of numeric slash
/// date-times. Do not use it as a complete `Date.parse` replacement.
#[must_use]
pub fn parse_in_zone(input: &str, zone: &jiff::tz::TimeZone) -> Option<f64> {
    if let Some(value) = parse_iso_in_zone(input, zone) {
        return Some(value);
    }
    let input = gc_core::js::trim(input);
    let boundary = input
        .find(|c: char| !c.is_ascii_digit() && c != '/')
        .unwrap_or(input.len());
    let (date, suffix) = input.split_at(boundary);
    let fields = date.split('/').collect::<Vec<_>>();
    if !(2..=3).contains(&fields.len()) {
        return None;
    }
    let number = |field: &str| {
        if field.is_empty() || !field.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let significant = field.trim_start_matches('0');
        if significant.len() > 6 {
            return None;
        }
        if significant.is_empty() {
            Some(0)
        } else {
            digits(significant.as_bytes())
        }
    };
    let first = number(fields[0])?;
    let second = number(fields[1])?;
    let third = match fields.get(2) {
        Some(field) => Some(number(field)?),
        None => None,
    };
    let (year, month, day) = if first == 0 || first >= 32 {
        (first, second, third.unwrap_or(1))
    } else {
        (third.unwrap_or(2001), first, second)
    };
    let year = match year {
        0..=49 => year + 2000,
        50..=99 => year + 1900,
        _ => year,
    };
    let year = if year <= 9999 {
        format!("{year:04}")
    } else {
        format!("+{year:06}")
    };
    let (time, offset) = slash_time(suffix)?;
    parse_iso_in_zone(&format!("{year}-{month:02}-{day:02}T{time}{offset}"), zone)
}

/// Normalize the supported legacy time suffixes to an ISO time and offset.
fn slash_time(suffix: &str) -> Option<(String, &'static str)> {
    let suffix = gc_core::js::trim(suffix);
    let (time, name) = if suffix.is_empty() {
        ("", "")
    } else if let Some((time, name)) = suffix.split_once(char::is_whitespace) {
        (time, gc_core::js::trim(name))
    } else if suffix.ends_with(['Z', 'z']) {
        (&suffix[..suffix.len() - 1], "Z")
    } else if suffix.contains(':') {
        (suffix, "")
    } else {
        ("", suffix)
    };
    let offset = match name.to_ascii_uppercase().as_str() {
        "" => "",
        "Z" | "UTC" | "GMT" => "Z",
        "EST" | "CDT" => "-05:00",
        "EDT" => "-04:00",
        "CST" | "MDT" => "-06:00",
        "MST" | "PDT" => "-07:00",
        "PST" => "-08:00",
        _ => return None,
    };
    if time.is_empty() {
        return Some(("00:00:00".into(), offset));
    }
    let fields = time.split(':').collect::<Vec<_>>();
    if !(2..=3).contains(&fields.len()) {
        return None;
    }
    let number = |s: &str| -> Option<u32> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    };
    let hour = number(fields[0])?;
    let minute = number(fields[1])?;
    let (seconds, fraction) = match fields.get(2) {
        Some(field) => field
            .split_once('.')
            .map_or((*field, None), |(s, f)| (s, Some(f))),
        None => ("0", None),
    };
    let seconds = number(seconds)?;
    let fraction = match fraction {
        Some(value) if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) => {
            format!(".{value}")
        }
        Some(_) => return None,
        None => String::new(),
    };
    Some((
        format!("{hour:02}:{minute:02}:{seconds:02}{fraction}"),
        offset,
    ))
}

fn digits(bytes: &[u8]) -> Option<i64> {
    if bytes.is_empty() {
        return None;
    }
    bytes.iter().try_fold(0_i64, |n, b| {
        if b.is_ascii_digit() {
            Some(n * 10 + i64::from(*b - b'0'))
        } else {
            None
        }
    })
}
/// Parse an ISO date/time without an offset using the supplied local time zone.
///
/// This partial adapter uses UTC for date-only strings and local time for date-times.
/// Out-of-range local years are mapped into equivalent 400-year Gregorian cycles;
/// legacy formats and arbitrary time-zone histories have not yet been verified.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "ISO parser returns integral TimeClip-bounded milliseconds"
)]
pub fn parse_iso_in_zone(input: &str, zone: &jiff::tz::TimeZone) -> Option<f64> {
    if !input.contains(['T', 't', ' ']) {
        return parse_iso_offset(input);
    }
    if let Some(value) = parse_iso_offset(input) {
        return Some(value);
    }
    let civil_ms = iso_millis(&format!("{input}Z"))?;
    let (mapped_ms, shift_ms) = if jiff::Timestamp::from_millisecond(civil_ms).is_ok() {
        (civil_ms, 0)
    } else {
        let bytes = input.as_bytes();
        let year = if matches!(bytes.first(), Some(b'+' | b'-')) {
            let magnitude = digits(bytes.get(1..7)?)?;
            if bytes[0] == b'-' {
                -magnitude
            } else {
                magnitude
            }
        } else {
            digits(bytes.get(..4)?)?
        };
        let base = if year < 0 { 100 } else { 9000 };
        let equivalent = base + (year - base).rem_euclid(400);
        let shift = (days_from_civil(year, 1, 1) - days_from_civil(equivalent, 1, 1)) * 86_400_000;
        (civil_ms - shift, shift)
    };
    let utc = jiff::Timestamp::from_millisecond(mapped_ms)
        .ok()?
        .to_zoned_datetime(jiff::tz::TimeZone::UTC);
    let local = utc.datetime().to_zoned_datetime(zone.clone()).ok()?;
    let result = local.timestamp().as_millisecond().checked_add(shift_ms)?;
    (result.abs() <= 8_640_000_000_000_000).then_some(result as f64)
}

fn days_from_civil(mut year: i64, month: i64, day: i64) -> i64 {
    year -= i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
/// Parse the explicit-offset subset of JavaScript ISO date strings.
///
/// This does not yet implement legacy date forms or local-time date-times.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "TimeClip milliseconds fit exactly into IEEE-754 integers"
)]
pub fn parse_iso_offset(input: &str) -> Option<f64> {
    let ms = iso_millis(input)?;
    (ms.abs() <= 8_640_000_000_000_000).then_some(ms as f64)
}

fn iso_millis(input: &str) -> Option<i64> {
    let b = input.as_bytes();
    let (year, mut pos) = if matches!(b.first(), Some(b'+' | b'-')) {
        let negative = b[0] == b'-';
        let value = digits(b.get(1..7)?)?;
        if negative && value == 0 {
            return None;
        }
        (if negative { -value } else { value }, 7)
    } else {
        (digits(b.get(..4)?)?, 4)
    };
    let mut month = 1;
    let mut day = 1;
    if b.get(pos) == Some(&b'-') {
        pos += 1;
        month = digits(b.get(pos..pos + 2)?)?;
        pos += 2;
        if b.get(pos) == Some(&b'-') {
            pos += 1;
            day = digits(b.get(pos..pos + 2)?)?;
            pos += 2;
        }
    }
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut time = 0_i64;
    let mut offset = 0_i64;
    if pos < b.len() {
        if !matches!(b.get(pos), Some(b'T' | b't' | b' ')) {
            return None;
        }
        pos += 1;
        let hour = digits(b.get(pos..pos + 2)?)?;
        pos += 2;
        if b.get(pos) != Some(&b':') {
            return None;
        }
        pos += 1;
        let minute = digits(b.get(pos..pos + 2)?)?;
        pos += 2;
        let mut second = 0;
        let mut milli = 0;
        if b.get(pos) == Some(&b':') {
            pos += 1;
            second = digits(b.get(pos..pos + 2)?)?;
            pos += 2;
            if b.get(pos) == Some(&b'.') {
                pos += 1;
                let start = pos;
                while b.get(pos).is_some_and(u8::is_ascii_digit) {
                    pos += 1;
                }
                if pos == start {
                    return None;
                }
                let end = (start + 3).min(pos);
                milli = digits(&b[start..end])?;
                for _ in end - start..3 {
                    milli *= 10;
                }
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
        match b.get(pos)? {
            b'Z' | b'z' => {
                pos += 1;
            }
            sign @ (b'+' | b'-') => {
                let sign = if *sign == b'+' { 1 } else { -1 };
                pos += 1;
                let h = digits(b.get(pos..pos + 2)?)?;
                pos += 2;
                if b.get(pos) == Some(&b':') {
                    pos += 1;
                }
                let m = digits(b.get(pos..pos + 2)?)?;
                pos += 2;
                if h > 23 || m > 59 {
                    return None;
                }
                offset = sign * (h * 60 + m) * 60_000;
            }
            _ => return None,
        }
    }
    if pos != b.len() {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400_000 + time - offset)
}

//! JavaScript date-string parser, currently a subset of ISO syntax.

#[cfg(test)]
mod composer;
#[cfg(test)]
mod driver;
#[cfg(test)]
mod lexer;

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
    if input.contains('(') {
        // A comment enters V8's legacy parser even if the remaining text looks ISO-like.
        return parse_in_zone(&format!("{} ", strip_comments(input)), zone);
    }
    if let Some(rest) = strip_leading_words(input) {
        // Leading legacy tokens prevent an otherwise ISO-shaped date from defaulting to UTC.
        return parse_in_zone(&format!("{rest} "), zone);
    }
    // V8's ES5 scanner consumes the six zero digits before falling back for -000000.
    if let Some(suffix) = input.strip_prefix("-000000")
        && suffix.chars().next().is_none_or(|c| !c.is_ascii_digit())
    {
        let legacy = suffix.trim_start_matches(['-', '/', '.']);
        return parse_in_zone(legacy, zone);
    }
    if let Some(normalized) = normalize_spaced_numbers(input) {
        return parse_in_zone(&normalized, zone);
    }
    if let Ok(value) = parse_single_number(input, zone) {
        return value;
    }
    if !input.starts_with(|c: char| c.is_ascii_digit()) {
        return parse_english_month(input, zone);
    }
    let boundary = input
        .find(|c: char| !c.is_ascii_digit() && !matches!(c, '/' | '-' | '.'))
        .unwrap_or(input.len());
    let (date, suffix) = input.split_at(boundary);
    let fields = date.split(['/', '-', '.']).collect::<Vec<_>>();
    if fields.len() == 1 {
        return parse_english_month(input, zone);
    }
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
    // The space marks a legacy date-time, whose 24:00 fraction rule differs from ISO.
    let timestamp = format!("{year}-{month:02}-{day:02} {time}");
    match offset {
        LegacyOffset::Local => parse_iso_in_zone(&timestamp, zone),
        LegacyOffset::Fixed(offset) => {
            let ms =
                iso_millis(&format!("{timestamp}Z"))?.checked_sub(offset.checked_mul(1_000)?)?;
            #[expect(
                clippy::cast_precision_loss,
                reason = "TimeClip integers are exactly representable"
            )]
            (ms.abs() <= 8_640_000_000_000_000).then_some(ms as f64)
        }
    }
}

fn strip_comments(input: &str) -> String {
    let mut depth = 0_usize;
    let mut uncommented = String::new();
    let mut between_tokens = false;
    for c in input.chars() {
        if c == '(' {
            depth = depth.saturating_add(1);
        } else if c == ')' && depth > 0 {
            depth -= 1;
            between_tokens = depth == 0;
        } else if depth == 0 {
            if between_tokens
                && c.is_ascii_digit()
                && uncommented.ends_with(|x: char| x.is_ascii_digit())
            {
                uncommented.push(' ');
            }
            uncommented.push(c);
            between_tokens = false;
        }
    }
    uncommented
}

// Normalize legacy date components separated by whitespace, leaving time tokens intact.
fn normalize_spaced_numbers(input: &str) -> Option<String> {
    let tokens = input.split_whitespace().collect::<Vec<_>>();
    if tokens.len() < 2 || !tokens[0].starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut components = Vec::new();
    let mut count = 0;
    for token in &tokens {
        if !token
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'/' | b'-' | b'.'))
            || token.starts_with('-')
            || token.contains("--")
        {
            break;
        }
        components.extend(token.split(['/', '-', '.']).filter(|s| !s.is_empty()));
        count += 1;
    }
    if count < 2 || !(2..=3).contains(&components.len()) {
        return None;
    }
    let mut normalized = components.join("/");
    for token in &tokens[count..] {
        normalized.push(' ');
        normalized.push_str(token);
    }
    Some(normalized)
}

fn month_name(s: &str) -> Option<usize> {
    if s.len() < 3 || !s.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ]
    .iter()
    .position(|m| s[..3].eq_ignore_ascii_case(m))
    .map(|i| i + 1)
}

// Ignore unrecognized leading words, a subset of V8's legacy token rules.
fn strip_leading_words(input: &str) -> Option<&str> {
    let mut rest = input;
    let mut skipped = false;
    loop {
        let end = rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        if end == 0 || month_name(&rest[..end]).is_some() {
            break;
        }
        let after = &rest[end..];
        if after.is_empty() || after.starts_with(|c: char| c.is_ascii_digit()) {
            break;
        }
        let trimmed = after.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
        if trimmed.len() == after.len() {
            break;
        }
        skipped = true;
        rest = trimmed;
    }
    skipped.then_some(rest)
}

// Some legacy strings consist of one date component and an optional time zone.
// Return Err when this is not the single-component form.
fn parse_single_number(input: &str, zone: &jiff::tz::TimeZone) -> Result<Option<f64>, ()> {
    let input = input.trim_start_matches(['+', '-']);
    let end = input
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(input.len());
    let number = &input[..end];
    if number.is_empty() {
        return Err(());
    }
    let suffix = &input[end..];
    if suffix.starts_with(['/', '-', '.']) {
        return Err(());
    }
    let word = suffix.split_whitespace().next().unwrap_or("");
    if word.len() >= 3
        && word.is_ascii()
        && [
            "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
        ]
        .iter()
        .any(|month| word[..3].eq_ignore_ascii_case(month))
    {
        return Err(());
    }
    let significant = number.trim_start_matches('0');
    let significant = significant.get(..significant.len().min(9)).ok_or(())?;
    let value = if significant.is_empty() {
        0
    } else {
        digits(significant.as_bytes()).ok_or(())?
    };
    let normalized = if value == 0 || value >= 32 {
        format!("{value}/1/1{suffix}")
    } else {
        format!("{value}/1/2001{suffix}")
    };
    Ok(parse_in_zone(&normalized, zone))
}

/// Parse common English month-name date forms into the numeric legacy parser.
fn parse_english_month(input: &str, zone: &jiff::tz::TimeZone) -> Option<f64> {
    let fields = input
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let mut start = 0;
    if fields.first().is_some_and(|field| {
        matches!(
            field.to_ascii_lowercase().as_str(),
            "sun" | "mon" | "tue" | "wed" | "thu" | "fri" | "sat"
        )
    }) {
        start += 1;
    }
    let first = *fields.get(start)?;
    let second = *fields.get(start + 1)?;
    if month_name(first).is_some()
        && second.contains('-')
        && second.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    {
        let parts = second.split('-').collect::<Vec<_>>();
        if parts.len() == 3 && parts.iter().all(|s| !s.is_empty()) {
            return parse_in_zone(
                &format!(
                    "{first} {} {} {}",
                    parts[0],
                    parts[1],
                    fields[start + 2..].join(" ")
                ),
                zone,
            );
        }
    }
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (month, leading) = if let Some(month) = month_name(first) {
        (month, None)
    } else {
        if !numeric(first) {
            return None;
        }
        (month_name(second)?, Some(first))
    };
    let mut index = start + if leading.is_some() { 2 } else { 1 };
    let after = fields.get(index).copied().filter(|s| numeric(s));
    if after.is_some() {
        index += 1;
    }
    let (leading, after) = if leading.is_none() && after.is_some() {
        let second_number = fields.get(index).copied().filter(|s| numeric(s));
        if second_number.is_some() {
            index += 1;
            (after, second_number)
        } else {
            (leading, after)
        }
    } else {
        (leading, after)
    };
    let (year, day) = match (leading, after) {
        (Some(before), Some(after)) => {
            let value = digits(before.as_bytes())?;
            if value == 0 || value >= 32 {
                (before, after)
            } else {
                (after, before)
            }
        }
        (Some(before), None) | (None, Some(before)) => {
            let value = digits(before.as_bytes())?;
            if value == 0 || value >= 32 {
                (before, "1")
            } else {
                ("2001", before)
            }
        }
        (None, None) => return None,
    };
    let suffix = fields[index..].join(" ");
    parse_in_zone(&format!("{month}/{day}/{year} {suffix}"), zone)
}

/// Normalize the supported legacy time suffixes to an ISO time and offset.
fn slash_time(suffix: &str) -> Option<(String, LegacyOffset)> {
    let suffix = gc_core::js::trim(suffix);
    let (time, name) = if suffix.is_empty() {
        ("", "")
    } else if let Some((time, name)) = suffix.split_once(char::is_whitespace) {
        (time, gc_core::js::trim(name))
    } else if suffix.ends_with(['Z', 'z']) {
        (&suffix[..suffix.len() - 1], "Z")
    } else if let Some(index) = suffix.find(['Z', 'z'])
        && suffix[index + 1..].starts_with(['+', '-'])
    {
        suffix.split_at(index)
    } else if let Some(index) = suffix.find(['+', '-'])
        && (index == 0 || suffix.as_bytes()[0].is_ascii_digit())
    {
        suffix.split_at(index)
    } else if suffix.starts_with(|c: char| c.is_ascii_alphabetic()) {
        ("", suffix)
    } else if suffix.contains(':') {
        (suffix, "")
    } else {
        ("", suffix)
    };
    if time.is_empty()
        && let Some(index) = name.find(['+', '-'])
        && !matches!(
            name[..index].to_ascii_uppercase().as_str(),
            "UT" | "UTC" | "GMT" | "Z"
        )
    {
        return None;
    }
    let (marker, rest) = name.split_once(char::is_whitespace).unwrap_or((name, ""));
    let meridiem = if marker.eq_ignore_ascii_case("am") {
        Some(0)
    } else if marker.eq_ignore_ascii_case("pm") {
        Some(12)
    } else {
        None
    };
    let offset = legacy_offset(if meridiem.is_some() {
        gc_core::js::trim(rest)
    } else {
        name
    })?;
    if time.is_empty() && meridiem.is_some() {
        return None;
    }
    if time.is_empty() {
        return Some(("00:00:00".into(), offset));
    }
    let normalized = normalize_legacy_time(time)?;
    let fields = normalized.split(':').collect::<Vec<_>>();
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
    let hour = if let Some(offset) = meridiem {
        if hour > 12 {
            return None;
        }
        hour % 12 + offset
    } else {
        hour
    };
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

fn normalize_legacy_time(time: &str) -> Option<String> {
    let (hour, rest) = time.split_once(':')?;
    if rest.starts_with(':') {
        let seconds = rest.trim_start_matches([':', '.']);
        if seconds.contains(':') {
            return None;
        }
        return Some(format!(
            "{hour}:0:{}",
            if seconds.is_empty() { "0" } else { seconds }
        ));
    }
    let rest = rest.trim_start_matches('.');
    if rest.contains("::") {
        return None;
    }
    if rest.is_empty() {
        return Some(format!("{hour}:0:0"));
    }
    // A dot immediately after a colon is ignored in the legacy time scanner.
    let rest = rest.replace(":.", ":");
    if rest.ends_with(':') {
        return Some(format!("{hour}:{rest}0"));
    }
    Some(format!("{hour}:{rest}"))
}

enum LegacyOffset {
    Local,
    Fixed(i64),
}

fn legacy_offset(name: &str) -> Option<LegacyOffset> {
    let upper = name.to_ascii_uppercase();
    let sign_position = upper.find(['+', '-']);
    let offset = if let Some(index) = sign_position {
        let prefix = &upper[..index];
        if !matches!(
            prefix,
            "" | "Z"
                | "GMT"
                | "UT"
                | "UTC"
                | "EST"
                | "EDT"
                | "CST"
                | "CDT"
                | "MST"
                | "MDT"
                | "PST"
                | "PDT"
        ) {
            return None;
        }
        let numeric = &upper[index + 1..];
        let (hours, minutes) = if let Some((hours, minutes)) = numeric.split_once(':') {
            let token = |s: &str| -> Option<i64> {
                if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let significant = s.trim_start_matches('0');
                Some(
                    significant
                        .bytes()
                        .take(9)
                        .fold(0_i64, |n, b| n * 10 + i64::from(b - b'0')),
                )
            };
            let hours = token(hours)?;
            let minutes = token(minutes)?;
            if minutes > 59 {
                return None;
            }
            (hours, minutes)
        } else {
            if numeric.len() > 4 {
                return None;
            }
            let n = digits(numeric.as_bytes())?;
            if numeric.len() <= 2 {
                (n, 0)
            } else {
                (n / 100, n % 100)
            }
        };
        // Node v26.10.0's V8 dateparser.h reads the first nine significant digits;
        // dateparser.cc computes offset seconds as u32 and rejects values beyond Smi max.
        // Source: https://github.com/nodejs/node/tree/v26.10.0/deps/v8/src/date
        let total = i32::try_from(hours)
            .ok()?
            .wrapping_mul(3600)
            .wrapping_add(i32::try_from(minutes).ok()?.wrapping_mul(60));
        if total < 0 {
            return None;
        }
        Some(
            (if upper.as_bytes()[index] == b'-' {
                -1
            } else {
                1
            }) * i64::from(total),
        )
    } else {
        match upper.as_str() {
            "" => None,
            "Z" | "UT" | "UTC" | "GMT" => Some(0),
            "EST" | "CDT" => Some(-18_000),
            "EDT" => Some(-14_400),
            "CST" | "MDT" => Some(-21_600),
            "MST" | "PDT" => Some(-25_200),
            "PST" => Some(-28_800),
            _ => return None,
        }
    };
    Some(offset.map_or(LegacyOffset::Local, LegacyOffset::Fixed))
}

fn digits(bytes: &[u8]) -> Option<i64> {
    if bytes.is_empty() {
        return None;
    }
    bytes.iter().try_fold(0_i64, |n, b| {
        if b.is_ascii_digit() {
            n.checked_mul(10)?.checked_add(i64::from(*b - b'0'))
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

// Mirrors Node v26.10.0 V8's significant-digit and token-width behavior.
fn read_milliseconds(fraction: &[u8]) -> Option<(i64, bool)> {
    let nonzero = fraction.iter().position(|b| *b != b'0');
    let significant = nonzero.map_or(&fraction[fraction.len()..], |i| &fraction[i..]);
    let token = &significant[..significant.len().min(9)];
    let value = if token.is_empty() { 0 } else { digits(token)? };
    let width = fraction.len().min(9);
    let ms = match width {
        1 => value * 100,
        2 => value * 10,
        3..=9 => value / 10_i64.pow(u32::try_from(width - 3).ok()?),
        _ => return None,
    };
    Some((ms, nonzero.is_some()))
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
        let strict_iso = b[pos] != b' ';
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
        let mut fraction_nonzero = false;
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
                (milli, fraction_nonzero) = read_milliseconds(&b[start..pos])?;
            }
        }
        if hour > 24
            || minute > 59
            || second > 59
            || (hour == 24
                && (minute != 0 || second != 0 || milli != 0 || (strict_iso && fraction_nonzero)))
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

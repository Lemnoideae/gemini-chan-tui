//! Experimental ES5 date scanner and legacy-parser handoff.
//! Derived from V8 `dateparser-inl.h`; V8 authors, Copyright 2011 and 2014.
//! See `LICENSE.v8`. Not connected to production parsing.
use super::composer::{Day, Time, Zone};
use super::lexer::{Keyword, Lexer, Token};

struct Scanner {
    lexer: Lexer,
    peek: Token,
}
impl Scanner {
    fn new(input: &str) -> Self {
        let mut lexer = Lexer::new(input);
        let peek = lexer.next();
        Self { lexer, peek }
    }
    fn next(&mut self) -> Token {
        let current = self.peek;
        self.peek = self.lexer.next();
        current
    }
    fn skip(&mut self, symbol: u8) -> bool {
        if self.peek == Token::Symbol(u16::from(symbol)) {
            self.next();
            true
        } else {
            false
        }
    }
    fn fixed(&self, width: usize, min: u32, max: u32) -> Option<u32> {
        match self.peek {
            Token::Number {
                value,
                width: actual,
            } if actual == width && (min..=max).contains(&value) => Some(value),
            _ => None,
        }
    }
    fn take_fixed(&mut self, width: usize, min: u32, max: u32) -> Option<i32> {
        let value = i32::try_from(self.fixed(width, min, max)?).ok()?;
        self.next();
        Some(value)
    }
}

#[derive(Default)]
struct Components {
    day: Day,
    time: Time,
    zone: Zone,
}

// Ok(None) means complete ISO; Ok(Some(token)) hands this token to legacy;
// Err means an ISO time was started and its syntax is invalid.
fn scan_es5(scan: &mut Scanner, out: &mut Components) -> Result<Option<Token>, ()> {
    if matches!(scan.peek, Token::Symbol(0x2b | 0x2d)) {
        let sign = scan.next();
        let Some(year) = scan.take_fixed(6, 0, 999_999) else {
            return Ok(Some(sign));
        };
        if sign == Token::Symbol(u16::from(b'-')) && year == 0 {
            return Ok(Some(sign));
        }
        out.day.add(if sign == Token::Symbol(u16::from(b'-')) {
            -year
        } else {
            year
        });
    } else if let Some(year) = scan.take_fixed(4, 0, 9999) {
        out.day.add(year);
    } else {
        return Ok(Some(scan.next()));
    }
    if scan.skip(b'-') {
        let Some(month) = scan.take_fixed(2, 1, 12) else {
            return Ok(Some(scan.next()));
        };
        out.day.add(month);
        if scan.skip(b'-') {
            let Some(day) = scan.take_fixed(2, 1, 31) else {
                return Ok(Some(scan.next()));
            };
            out.day.add(day);
        }
    }
    if matches!(
        scan.peek,
        Token::Word {
            keyword: Keyword::TimeSeparator,
            ..
        }
    ) {
        scan.next();
        scan_iso_time(scan, out)?;
        if scan.peek != Token::End {
            return Err(());
        }
    } else if scan.peek != Token::End {
        return Ok(Some(scan.next()));
    }
    if out.zone.is_empty() && out.time.is_empty() {
        out.zone.set(0);
    }
    out.day.iso = true;
    Ok(None)
}

fn scan_iso_time(scan: &mut Scanner, out: &mut Components) -> Result<(), ()> {
    let hour = scan.take_fixed(2, 0, 24).ok_or(())?;
    out.time.add(hour);
    if !scan.skip(b':') {
        return Err(());
    }
    let minute = scan.take_fixed(2, 0, 59).ok_or(())?;
    if hour == 24 && minute != 0 {
        return Err(());
    }
    out.time.add(minute);
    if scan.skip(b':') {
        let second = scan.take_fixed(2, 0, 59).ok_or(())?;
        if hour == 24 && second != 0 {
            return Err(());
        }
        out.time.add(second);
        if scan.skip(b'.') {
            let Token::Number { value, width } = scan.peek else {
                return Err(());
            };
            if hour == 24 && value != 0 {
                return Err(());
            }
            scan.next();
            let millis = match width.min(9) {
                1 => value * 100,
                2 => value * 10,
                n => value / 10_u32.pow(u32::try_from(n - 3).map_err(|_| ())?),
            };
            out.time.add(i32::try_from(millis).map_err(|_| ())?);
        }
    }
    if matches!(
        scan.peek,
        Token::Word {
            keyword: Keyword::Zone(0),
            width: 1
        }
    ) {
        scan.next();
        out.zone.set(0);
    } else if matches!(scan.peek, Token::Symbol(0x2b | 0x2d)) {
        let sign = if scan.next() == Token::Symbol(u16::from(b'-')) {
            -1
        } else {
            1
        };
        let (hours, minutes) = if let Some(combined) = scan.take_fixed(4, 0, 9999) {
            (combined / 100, combined % 100)
        } else {
            let hours = scan.take_fixed(2, 0, 23).ok_or(())?;
            if !scan.skip(b':') {
                return Err(());
            }
            (hours, scan.take_fixed(2, 0, 59).ok_or(())?)
        };
        if hours > 23 || minutes > 59 {
            return Err(());
        }
        out.zone.sign = Some(sign);
        out.zone.hour = Some(u32::try_from(hours).map_err(|_| ())?);
        out.zone.minute = Some(u32::try_from(minutes).map_err(|_| ())?);
    }
    Ok(())
}

// Continue the ES5 scanner's first unhandled token using V8's legacy rules.
fn scan_legacy(scan: &mut Scanner, out: &mut Components, first: Token) -> Result<(), ()> {
    let mut token = first;
    let mut read_number = !out.day.is_empty();
    while token != Token::End {
        match token {
            Token::Number { value, .. } => {
                read_number = true;
                let n = i32::try_from(value).map_err(|_| ())?;
                if scan.skip(b':') {
                    if scan.skip(b':') {
                        if !out.time.is_empty() {
                            return Err(());
                        }
                        out.time.add(n);
                        out.time.add(0);
                    } else {
                        if !out.time.add(n) {
                            return Err(());
                        }
                        scan.skip(b'.');
                    }
                } else if scan.skip(b'.') && out.time.expecting(n) {
                    out.time.add(n);
                    let Token::Number { value, width } = scan.next() else {
                        return Err(());
                    };
                    let ms = match width.min(9) {
                        1 => value * 100,
                        2 => value * 10,
                        width => value / 10_u32.pow(u32::try_from(width - 3).map_err(|_| ())?),
                    };
                    out.time.add_final(i32::try_from(ms).map_err(|_| ())?);
                } else if out.zone.expecting(n) {
                    out.zone.minute = Some(value);
                } else if out.time.expecting(n) {
                    out.time.add_final(n);
                    if !matches!(
                        scan.peek,
                        Token::End
                            | Token::Space
                            | Token::Symbol(0x2b | 0x2d)
                            | Token::Word {
                                keyword: Keyword::Zone(0),
                                width: 1
                            }
                    ) {
                        return Err(());
                    }
                } else {
                    if !out.day.add(n) {
                        return Err(());
                    }
                    scan.skip(b'-');
                }
            }
            Token::Word { keyword, .. } => match keyword {
                Keyword::Meridiem(value) if !out.time.is_empty() => {
                    out.time.hour_offset = Some(i32::from(value));
                }
                Keyword::Month(month) => {
                    out.day.named_month = Some(i32::from(month));
                    scan.skip(b'-');
                }
                Keyword::Zone(value) if read_number => out.zone.set(i32::from(value)),
                _ => {
                    if read_number || matches!(scan.peek, Token::Number { .. }) {
                        return Err(());
                    }
                }
            },
            Token::Symbol(sign @ (0x2b | 0x2d)) if out.zone.is_utc() || !out.time.is_empty() => {
                out.zone.sign = Some(if sign == 0x2d { -1 } else { 1 });
                let (n, width) = match scan.peek {
                    Token::Number { value, width } => {
                        scan.next();
                        (value, width)
                    }
                    _ => (0, 0),
                };
                read_number = true;
                if scan.peek == Token::Symbol(u16::from(b':')) {
                    out.zone.hour = Some(n);
                    out.zone.minute = None;
                } else if (1..=2).contains(&width) {
                    out.zone.hour = Some(n);
                    out.zone.minute = Some(0);
                } else if (3..=4).contains(&width) {
                    out.zone.hour = Some(n / 100);
                    out.zone.minute = Some(n % 100);
                } else {
                    return Err(());
                }
            }
            Token::Symbol(0x2b | 0x2d | 0x29) if read_number => return Err(()),
            Token::Symbol(_) | Token::Space | Token::Unknown => (),
            Token::End => unreachable!(),
        }
        token = scan.next();
    }
    Ok(())
}

fn scan_components(input: &str) -> Result<Components, ()> {
    let mut scan = Scanner::new(input);
    let mut out = Components::default();
    if let Some(first) = scan_es5(&mut scan, &mut out)? {
        scan_legacy(&mut scan, &mut out, first)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::lexer::Token;
    use super::{Components, Scanner, scan_components, scan_es5};
    #[test]
    fn completed_explicit_iso_cases_match_node_vectors() {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/vectors/date-parse.json")).unwrap();
        let mut count = 0;
        for row in data["rows"].as_array().unwrap() {
            let input = row["input"].as_str().unwrap();
            let mut out = Components::default();
            match scan_es5(&mut Scanner::new(input), &mut out) {
                Ok(None) => (),
                Ok(Some(_)) => continue,
                Err(()) => {
                    assert!(row["output"].is_null(), "{input}");
                    continue;
                }
            }
            let (year, month, day) = out.day.finish().unwrap();
            let [hour, minute, second, milli] = out.time.finish().unwrap();
            let offset = out.zone.finish().unwrap().unwrap_or(0);
            let ms =
                super::super::days_from_civil(i64::from(year), i64::from(month), i64::from(day))
                    * 86_400_000
                    + i64::from(((hour * 60 + minute) * 60 + second) * 1000 + milli)
                    - i64::from(offset) * 1000;
            let actual = if ms.abs() <= 8_640_000_000_000_000 {
                Some(ms)
            } else {
                None
            };
            assert_eq!(actual, row["output"].as_i64(), "{input}");
            count += 1;
        }
        assert!(count >= 15);
    }

    #[test]
    #[expect(
        clippy::cast_precision_loss,
        reason = "TimeClip integers are exactly representable"
    )]
    fn all_existing_node_date_vectors_match_experimental_scanner() {
        fn parse(input: &str, zone: &jiff::tz::TimeZone) -> Option<f64> {
            let out = scan_components(input).ok()?;
            let (year, month, day) = out.day.finish()?;
            // Even the largest V8 zone offset cannot bring such years into TimeClip.
            if !(-999_999..=999_999).contains(&year) {
                return None;
            }
            let [hour, minute, second, milli] = out.time.finish()?;
            let offset = out.zone.finish().ok()?;
            let ms = if let Some(offset) = offset {
                let date = super::super::days_from_civil(
                    i64::from(year),
                    i64::from(month),
                    i64::from(day),
                );
                let time = i64::from(((hour * 60 + minute) * 60 + second) * 1000 + milli);
                let ms = date * 86_400_000 + time - i64::from(offset) * 1000;
                if ms.abs() > 8_640_000_000_000_000 {
                    return None;
                }
                ms as f64
            } else {
                let y = if year < 0 {
                    format!("-{:06}", -year)
                } else if year > 9999 {
                    format!("+{year:06}")
                } else {
                    format!("{year:04}")
                };
                super::super::parse_iso_in_zone(
                    &format!(
                        "{y}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{milli:03}"
                    ),
                    zone,
                )?
            };
            Some(ms)
        }
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/vectors/date-parse.json")).unwrap();
        for row in data["rows"].as_array().unwrap() {
            assert_eq!(
                parse(row["input"].as_str().unwrap(), &jiff::tz::TimeZone::UTC),
                row["output"].as_f64(),
                "{row}"
            );
        }
        for kind in ["local", "slash", "fuzz"] {
            let mut current = String::new();
            let mut zone = jiff::tz::TimeZone::UTC;
            for row in data[kind].as_array().unwrap() {
                let name = row["zone"].as_str().unwrap();
                if name != current {
                    current = name.to_owned();
                    zone = jiff::tz::TimeZone::get(name).unwrap();
                }
                assert_eq!(
                    parse(row["input"].as_str().unwrap(), &zone),
                    row["output"].as_f64(),
                    "{row}"
                );
            }
        }
    }

    #[test]
    fn legacy_composition_handles_named_months_and_offsets() {
        let out = scan_components("1/1/2024 January").unwrap();
        assert_eq!(out.day.finish(), Some((2001, 1, 1)));
        let out = scan_components("1/1/2024 12:00 UT+09:00").unwrap();
        assert_eq!(out.day.finish(), Some((2024, 1, 1)));
        assert_eq!(out.time.finish(), Some([12, 0, 0, 0]));
        assert_eq!(out.zone.finish(), Ok(Some(32_400)));
        assert!(scan_components("1/1/2024 extra").is_err());
    }

    #[test]
    fn iso_scanner_preserves_legacy_fallback_and_invalid_time() {
        let mut out = Components::default();
        assert_eq!(
            scan_es5(&mut Scanner::new("2024-01-01"), &mut out),
            Ok(None)
        );
        assert_eq!(out.day.finish(), Some((2024, 1, 1)));
        assert_eq!(out.zone.finish(), Ok(Some(0)));
        let mut out = Components::default();
        assert_eq!(
            scan_es5(&mut Scanner::new("2024-01-01T12:34:56.1234+0930"), &mut out),
            Ok(None)
        );
        assert_eq!(out.time.finish(), Some([12, 34, 56, 123]));
        assert_eq!(out.zone.finish(), Ok(Some(34_200)));
        let mut out = Components::default();
        assert_eq!(
            scan_es5(&mut Scanner::new("2024-01-01T24:00:00.0001Z"), &mut out),
            Err(())
        );
        let mut out = Components::default();
        assert_eq!(
            scan_es5(&mut Scanner::new("2024-1-1"), &mut out),
            Ok(Some(Token::Number { value: 1, width: 1 }))
        );
        assert_eq!(out.day.finish(), Some((2024, 1, 1)));
        let mut out = Components::default();
        assert_eq!(
            scan_es5(&mut Scanner::new("-000000-01-01"), &mut out),
            Ok(Some(Token::Symbol(u16::from(b'-'))))
        );
        assert!(out.day.is_empty());
    }
}

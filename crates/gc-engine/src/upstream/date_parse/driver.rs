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

#[cfg(test)]
mod tests {
    use super::super::lexer::Token;
    use super::{Components, Scanner, scan_es5};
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

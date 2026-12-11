//! Experimental tokenizer for the Node v26.10.0 V8 date parser.
//!
//! Derived from V8 `src/date/dateparser{.h,-inl.h,.cc}`. V8 project authors,
//! Copyright 2011 and 2014; see `LICENSE.v8` alongside this file. This tokenizer
//! is not yet connected to the production date parser.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Keyword {
    Month(u8),
    Zone(i8),
    Meridiem(u8),
    TimeSeparator,
    Invalid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Token {
    Number { value: u32, width: usize },
    Word { keyword: Keyword, width: usize },
    Symbol(u16),
    Space,
    Unknown,
    End,
}

fn keyword(word: &[u16]) -> Keyword {
    let prefix = word
        .iter()
        .take(3)
        .map(|c| {
            if (u16::from(b'A')..=u16::from(b'Z')).contains(c) {
                c + 32
            } else {
                *c
            }
        })
        .collect::<Vec<_>>();
    let ascii = prefix
        .iter()
        .map(|c| u8::try_from(*c).unwrap_or(0))
        .collect::<Vec<_>>();
    let months: [&[u8]; 12] = [
        b"jan", b"feb", b"mar", b"apr", b"may", b"jun", b"jul", b"aug", b"sep", b"oct", b"nov",
        b"dec",
    ];
    if let Some(i) = months.iter().position(|month| *month == ascii) {
        return Keyword::Month(u8::try_from(i + 1).expect("month index fits"));
    }
    if word.len() > 3 {
        return Keyword::Invalid;
    }
    match ascii.as_slice() {
        b"am" => Keyword::Meridiem(0),
        b"pm" => Keyword::Meridiem(12),
        b"ut" | b"utc" | b"z" | b"gmt" => Keyword::Zone(0),
        b"cdt" | b"est" => Keyword::Zone(-5),
        b"cst" | b"mdt" => Keyword::Zone(-6),
        b"edt" => Keyword::Zone(-4),
        b"mst" | b"pdt" => Keyword::Zone(-7),
        b"pst" => Keyword::Zone(-8),
        b"t" => Keyword::TimeSeparator,
        _ => Keyword::Invalid,
    }
}

fn whitespace(c: u16) -> bool {
    matches!(c, 0x09..=0x0d | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff)
}

pub(super) struct Lexer {
    chars: Vec<u16>,
    pos: usize,
}
impl Lexer {
    pub(super) fn new(input: &str) -> Self {
        Self {
            chars: input.encode_utf16().collect(),
            pos: 0,
        }
    }
    fn current(&self) -> u16 {
        self.chars.get(self.pos).copied().unwrap_or(0)
    }
    pub(super) fn next(&mut self) -> Token {
        let c = self.current();
        if c == 0 {
            return Token::End;
        }
        if (u16::from(b'0')..=u16::from(b'9')).contains(&c) {
            let start = self.pos;
            while self.current() == u16::from(b'0') {
                self.pos += 1;
            }
            let mut value = 0_u32;
            let mut significant = 0;
            while (u16::from(b'0')..=u16::from(b'9')).contains(&self.current()) {
                if significant < 9 {
                    value = value * 10 + u32::from(self.current() - u16::from(b'0'));
                }
                significant += 1;
                self.pos += 1;
            }
            return Token::Number {
                value,
                width: self.pos - start,
            };
        }
        if b":-+.)".contains(&u8::try_from(c).unwrap_or(0)) {
            self.pos += 1;
            return Token::Symbol(c);
        }
        if c >= u16::from(b'A') && (!whitespace(c) || matches!(c, 0x2028 | 0x2029)) {
            let start = self.pos;
            while self.current() >= u16::from(b'A')
                && (!whitespace(self.current()) || matches!(self.current(), 0x2028 | 0x2029))
            {
                self.pos += 1;
            }
            let word = &self.chars[start..self.pos];
            return Token::Word {
                keyword: keyword(word),
                width: word.len(),
            };
        }
        if whitespace(c) {
            self.pos += 1;
            return Token::Space;
        }
        if c == u16::from(b'(') {
            let mut depth = 0_usize;
            loop {
                match self.current() {
                    0 => break,
                    0x28 => depth += 1,
                    0x29 => depth -= 1,
                    _ => (),
                }
                self.pos += 1;
                if depth == 0 {
                    break;
                }
            }
            return Token::Unknown;
        }
        self.pos += 1;
        Token::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::{Keyword, Lexer, Token};

    #[test]
    fn tokenizer_tracks_digits_words_parentheses_and_utf16() {
        let mut lexer = Lexer::new("00000012345678999:January +UT (nested(x)) 😀 Z\0ignored");
        let expected = [
            Token::Number {
                value: 123_456_789,
                width: 17,
            },
            Token::Symbol(u16::from(b':')),
            Token::Word {
                keyword: Keyword::Month(1),
                width: 7,
            },
            Token::Space,
            Token::Symbol(u16::from(b'+')),
            Token::Word {
                keyword: Keyword::Zone(0),
                width: 2,
            },
            Token::Space,
            Token::Unknown,
            Token::Space,
            Token::Word {
                keyword: Keyword::Invalid,
                width: 2,
            },
            Token::Space,
            Token::Word {
                keyword: Keyword::Zone(0),
                width: 1,
            },
            Token::End,
        ];
        for token in expected {
            assert_eq!(lexer.next(), token);
        }
    }

    #[test]
    fn line_separator_is_part_of_a_word() {
        let mut lexer = Lexer::new("January\u{2028}x UTC\u{2028}x");
        assert_eq!(
            lexer.next(),
            Token::Word {
                keyword: Keyword::Month(1),
                width: 9
            }
        );
        assert_eq!(lexer.next(), Token::Space);
        assert_eq!(
            lexer.next(),
            Token::Word {
                keyword: Keyword::Invalid,
                width: 5
            }
        );
        assert_eq!(lexer.next(), Token::End);
    }

    #[test]
    fn tokenizer_requires_exact_zone_but_allows_month_prefix() {
        let mut lexer = Lexer::new("Januarybanana UTCfoo PM t 1(unfinished");
        let expected = [
            Token::Word {
                keyword: Keyword::Month(1),
                width: 13,
            },
            Token::Space,
            Token::Word {
                keyword: Keyword::Invalid,
                width: 6,
            },
            Token::Space,
            Token::Word {
                keyword: Keyword::Meridiem(12),
                width: 2,
            },
            Token::Space,
            Token::Word {
                keyword: Keyword::TimeSeparator,
                width: 1,
            },
            Token::Space,
            Token::Number { value: 1, width: 1 },
            Token::Unknown,
            Token::End,
        ];
        for token in expected {
            assert_eq!(lexer.next(), token);
        }
    }
}

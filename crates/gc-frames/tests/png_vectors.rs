//! PNG decoding against vectors from `decodePng` (`src/png.mjs`). Regenerate with:
//! `node tests/oracle/p1/gen-png.mjs > crates/gc-frames/tests/vectors/png.json`
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions; a malformed vector should fail the test"
)]

use gc_frames::decode::decode_png;
use serde_json::Value;

fn base64(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bytes = Vec::new();
    let (mut bits, mut count) = (0_u32, 0);
    for symbol in text.bytes().filter(|&b| b != b'=') {
        let value = ALPHABET.iter().position(|&a| a == symbol).unwrap();
        bits = (bits << 6) | u32::try_from(value).unwrap();
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push(u8::try_from((bits >> count) & 0xff).unwrap());
        }
    }
    bytes
}

#[test]
fn decode_png_should_match_decode_png_of_javascript() {
    let vectors: Value = serde_json::from_str(include_str!("vectors/png.json")).unwrap();
    let cases = vectors["cases"].as_array().unwrap();
    assert!(cases.len() >= 40);
    let mut failures = Vec::new();
    for case in cases {
        let actual = decode_png(&base64(case["png"].as_str().unwrap()));
        let same = match (&actual, case.get("error")) {
            (Err(_), Some(_)) => true,
            (Ok(frame), None) => {
                (frame.width, frame.height)
                    == (
                        u32::try_from(case["width"].as_u64().unwrap()).unwrap(),
                        u32::try_from(case["height"].as_u64().unwrap()).unwrap(),
                    )
                    && frame.rgba == base64(case["rgba"].as_str().unwrap())
            }
            _ => false,
        };
        if !same {
            failures.push(format!(
                "{}: {:?}",
                case["name"],
                actual.map(|frame| frame.width)
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

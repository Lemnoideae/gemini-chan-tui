//! Pango comparison for overlay text layout.

use gc_overlay::text::{TextRenderer, TextStyle};
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    id: String,
    text: String,
    width: f32,
    size: f32,
    lines: usize,
    center: bool,
    weight: u16,
    starts: Vec<usize>,
    missing: usize,
    ellipsized: bool,
}

fn required_fonts_present() -> Result<bool, Box<dyn std::error::Error>> {
    for (pattern, family) in [
        ("sans:style=Regular", "Noto Sans"),
        ("sans:charset=ac00:weight=bold", "Noto Sans CJK KR"),
        ("emoji", "Noto Color Emoji"),
    ] {
        let output = std::process::Command::new("fc-match")
            .args(["-f", "%{family}", pattern])
            .output()?;
        if !output.status.success() {
            return Err("fontconfig lookup failed".into());
        }
        if !String::from_utf8(output.stdout)?.contains(family) {
            eprintln!("SKIP: required reference family {family} unavailable");
            return Ok(false);
        }
    }
    Ok(true)
}

#[test]
fn corpus_comparison() -> Result<(), Box<dyn std::error::Error>> {
    if !required_fonts_present()? {
        return Ok(());
    }
    let cases: Vec<Case> = serde_json::from_str(include_str!("vectors/text.json"))?;
    assert!(cases.len() >= 40);
    let mut renderer = TextRenderer::new()?;
    let mut matched = 0;
    let mut total = 0;
    for case in cases {
        let layout = renderer.layout(
            &case.text,
            TextStyle {
                width: case.width,
                size: case.size,
                weight: case.weight,
                lines: case.lines,
                center: case.center,
                scale: 1.0,
            },
        );
        for (a, b) in layout.starts.iter().zip(&case.starts) {
            total += 1;
            if a == b {
                matched += 1;
            }
        }
        if layout.starts.len() != case.starts.len() {
            total += layout.starts.len().abs_diff(case.starts.len());
        }
        if layout.starts != case.starts {
            eprintln!(
                "{}: Pango {:?}, cosmic {:?}",
                case.id, case.starts, layout.starts
            );
        }
        assert!(
            layout.missing <= case.missing,
            "{}: missing {} glyphs (Pango {})",
            case.id,
            layout.missing,
            case.missing
        );
        assert_eq!(layout.ellipsized, case.ellipsized, "{} ellipsis", case.id);
        if case.id == "p0-long" {
            assert_eq!(layout.starts, case.starts, "P0 regression");
            let scaled = renderer.layout(
                &case.text,
                TextStyle {
                    width: case.width,
                    size: case.size,
                    weight: case.weight,
                    lines: case.lines,
                    center: case.center,
                    scale: 1.5,
                },
            );
            assert_eq!(scaled.starts, case.starts, "P0 regression at 1.5x");
        }
        for start in layout.starts.iter().skip(1) {
            assert!(
                !case
                    .text
                    .chars()
                    .nth(*start)
                    .is_some_and(char::is_whitespace),
                "{} starts with whitespace",
                case.id
            );
        }
    }
    eprintln!("matched {matched}/{total}");
    assert!(matched * 100 >= total * 95, "line break parity below 95%");
    Ok(())
}

#[test]
fn renders_centered_premultiplied_and_preserves_explicit_line_breaks()
-> Result<(), Box<dyn std::error::Error>> {
    if !required_fonts_present()? {
        return Ok(());
    }
    let mut renderer = TextRenderer::new()?;
    let style = TextStyle {
        width: 120.0,
        size: 14.0,
        weight: 700,
        lines: 2,
        center: false,
        scale: 1.0,
    };
    let mut left = renderer.layout("Hello", style);
    let mut centered = renderer.layout(
        "Hello",
        TextStyle {
            center: true,
            ..style
        },
    );
    let mut left_image = tiny_skia::Pixmap::new(120, 70).ok_or("pixmap")?;
    let mut centered_image = tiny_skia::Pixmap::new(120, 70).ok_or("pixmap")?;
    renderer.draw(&mut left, &mut left_image, 0.0, 0.0, [120, 180, 220, 128]);
    renderer.draw(
        &mut centered,
        &mut centered_image,
        0.0,
        0.0,
        [120, 180, 220, 128],
    );
    let first_x = |pixmap: &tiny_skia::Pixmap| {
        pixmap
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, pixel)| pixel[3] > 0)
            .map(|(i, _)| i % 120)
            .min()
    };
    assert!(first_x(&left_image).is_some());
    assert!(first_x(&centered_image) > first_x(&left_image));
    assert!(
        centered_image
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[..3].iter().all(|component| *component <= pixel[3]))
    );
    let newline = renderer.layout("first\nsecond", style);
    assert_eq!(newline.starts, [0, 6]);
    Ok(())
}

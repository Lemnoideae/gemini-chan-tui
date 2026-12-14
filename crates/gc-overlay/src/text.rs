//! Headless, family-limited text shaping and premultiplied rasterization.

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use cosmic_text::{
    Align, Attrs, Buffer, Color, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Hinting,
    Metrics, Shaping, SwashCache, Weight, Wrap, fontdb,
};
use tiny_skia::{Paint, Pixmap, Rect, Transform};

/// Parameters corresponding to the Python overlay's text helper.
#[derive(Clone, Copy, Debug)]
pub struct TextStyle {
    /// Width in logical pixels; must be finite and positive.
    pub width: f32,
    /// Absolute font size in logical pixels; must be finite and positive.
    pub size: f32,
    /// Numeric Pango-compatible weight (400 regular, 600 semibold, 700 bold).
    pub weight: u16,
    /// Maximum number of visible lines.
    pub lines: usize,
    /// Centre-align text within the width.
    pub center: bool,
    /// Device pixels per logical pixel; must be finite and positive.
    pub scale: f32,
}

/// A shaped text buffer, retaining original character positions.
pub struct TextLayout {
    buffer: Buffer,
    center: bool,
    /// Unicode scalar offsets of visual line starts.
    pub starts: Vec<usize>,
    /// Whether the layout contains an ellipsis glyph.
    pub ellipsized: bool,
    /// Number of missing glyphs after fallback.
    pub missing: usize,
}

impl TextLayout {
    /// Widest visual line in device pixels.
    #[must_use]
    pub fn width(&self) -> f32 {
        self.buffer
            .layout_runs()
            .fold(0.0, |widest, run| run.line_w.max(widest))
    }
}

/// A shared font database and raster cache. Startup loads only the system sans family.
pub struct TextRenderer {
    fonts: FontSystem,
    cache: SwashCache,
    /// Retained font faces as `(file, face index)`.
    loaded: HashSet<(PathBuf, u32)>,
}

fn font_match(pattern: &str) -> io::Result<(PathBuf, String, u32)> {
    let output = Command::new("fc-match")
        .args(["-f", "%{file}\n%{family[0]}\n%{index}\n", pattern])
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other("fontconfig lookup failed"));
    }
    let text = String::from_utf8(output.stdout).map_err(io::Error::other)?;
    let mut lines = text.lines();
    let path = lines
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::other("no font found"))?;
    let family = lines
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::other("no font family"))?;
    // Fontconfig packs a variable-font instance above the low 16 face-index bits.
    let index = lines
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .map_or(0, |index| index & 0xffff);
    Ok((PathBuf::from(path), family.to_owned(), index))
}

/// Load one face of a font file; other faces of a collection are dropped again
/// unless they were requested before.
fn load_face(
    db: &mut fontdb::Database,
    loaded: &mut HashSet<(PathBuf, u32)>,
    path: &Path,
    index: u32,
) -> io::Result<()> {
    if loaded.contains(&(path.to_path_buf(), index)) {
        return Ok(());
    }
    let existing: HashSet<fontdb::ID> = db.faces().map(|face| face.id).collect();
    db.load_font_file(path)?;
    let added: Vec<(fontdb::ID, u32)> = db
        .faces()
        .filter(|face| !existing.contains(&face.id))
        .map(|face| (face.id, face.index))
        .collect();
    // An unknown index keeps the whole file rather than losing the font.
    if added.iter().any(|(_, face)| *face == index) {
        for (id, face) in added {
            if face != index {
                db.remove_face(id);
            }
        }
    }
    loaded.insert((path.to_path_buf(), index));
    Ok(())
}

fn leading_advance(run: &cosmic_text::LayoutRun<'_>) -> f32 {
    let mut glyphs: Vec<_> = run.glyphs.iter().collect();
    glyphs.sort_by_key(|glyph| glyph.start);
    glyphs
        .into_iter()
        .take_while(|glyph| {
            run.text
                .get(glyph.start..glyph.end)
                .is_some_and(|s| !s.is_empty() && s.chars().all(char::is_whitespace))
        })
        .map(|glyph| glyph.w)
        .sum()
}

impl TextRenderer {
    /// Initialize a family-limited font system using fontconfig, without scanning system fonts.
    ///
    /// # Errors
    /// Returns an error if fontconfig or the matching base font cannot be read.
    pub fn new() -> io::Result<Self> {
        let (regular, family, regular_index) = font_match("sans:style=Regular")?;
        let (bold, _, bold_index) = font_match("sans:style=Bold")?;
        let mut db = fontdb::Database::new();
        let mut loaded = HashSet::new();
        for (path, index) in [(regular, regular_index), (bold, bold_index)] {
            load_face(&mut db, &mut loaded, &path, index)?;
        }
        db.set_sans_serif_family(family);
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
            .into_iter()
            .find_map(|key| std::env::var(key).ok().filter(|value| !value.is_empty()))
            .unwrap_or_else(|| "en-US".into());
        Ok(Self {
            fonts: FontSystem::new_with_locale_and_db(locale, db),
            cache: SwashCache::new(),
            loaded,
        })
    }

    fn create_buffer(&mut self, text: &str, style: TextStyle, correction: f32) -> Buffer {
        let mut buffer = Buffer::new(
            &mut self.fonts,
            Metrics::new(style.size * style.scale, style.size * style.scale * 1.38),
        );
        buffer.set_size(Some(style.width * style.scale), None);
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_hinting(Hinting::Disabled);
        buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(
            style.lines.max(1),
        )));
        let attrs = Attrs::new()
            .family(Family::SansSerif)
            .weight(Weight(style.weight));
        let spans: Vec<_> = text
            .char_indices()
            .map(|(i, ch)| {
                let span = &text[i..i + ch.len_utf8()];
                let hangul = ('\u{ac00}'..='\u{d7a3}').contains(&ch);
                let spacing = if hangul { correction } else { 0.0 };
                (span, attrs.clone().letter_spacing(spacing))
            })
            .collect();
        buffer.set_rich_text(spans, &attrs, Shaping::Advanced, None);
        if style.center {
            for line in &mut buffer.lines {
                line.set_align(Some(Align::Center));
            }
        }
        buffer.shape_until_scroll(&mut self.fonts, false);
        buffer
    }

    fn add_missing_fonts(&mut self, buffer: &Buffer, weight: u16) -> bool {
        // Probe one representative per script per pass, then reshape and retry remaining
        // missing glyphs. This avoids spawning fontconfig once per Korean syllable.
        let mut missing_chars = BTreeMap::new();
        for ch in buffer.layout_runs().flat_map(|run| {
            run.glyphs
                .iter()
                .filter(|glyph| glyph.glyph_id == 0)
                .filter_map(|glyph| run.text.get(glyph.start..glyph.end)?.chars().next())
        }) {
            let code = u32::from(ch);
            let script = match code {
                0xac00..=0xd7a3 => 1,
                0x3040..=0x30ff => 2,
                0x3400..=0x9fff => 3,
                0x1f000..=0x1faff => 4,
                _ => 5 + code / 256,
            };
            missing_chars.entry(script).or_insert(ch);
        }
        let mut added = false;
        for ch in missing_chars.into_values() {
            let pattern = format!(
                "sans:charset={:x}:weight={}",
                u32::from(ch),
                if weight >= 600 { "bold" } else { "regular" }
            );
            if let Ok((path, _, index)) = font_match(&pattern)
                && !self.loaded.contains(&(path.clone(), index))
                && load_face(self.fonts.db_mut(), &mut self.loaded, &path, index).is_ok()
            {
                added = true;
            }
        }
        added
    }

    /// Shape text, lazily loading fontconfig matches only for glyphs missing from loaded families.
    #[must_use]
    pub fn layout(&mut self, text: &str, style: TextStyle) -> TextLayout {
        let mut buffer = self.create_buffer(text, style, 0.0);
        for _ in 0..8 {
            if !self.add_missing_fonts(&buffer, style.weight) {
                break;
            }
            buffer = self.create_buffer(text, style, 0.0);
        }
        let advance = buffer
            .layout_runs()
            .flat_map(|run| {
                run.glyphs.iter().filter_map(|g| {
                    let ch = run.text.get(g.start..g.end)?.chars().next()?;
                    ('\u{ac00}'..='\u{d7a3}').contains(&ch).then_some(g.w)
                })
            })
            .next();
        // Pango's hinted advances are rounded before line breaking. Cosmic rounds only when
        // positioning after wrapping; compensate Hangul's measured advance before wrapping.
        let correction = advance.map_or(0.0, |advance| {
            ((advance / style.scale).round() * style.scale - advance) / (style.size * style.scale)
        });
        buffer = self.create_buffer(text, style, correction);
        let mut starts = Vec::new();
        let mut missing = 0;
        let mut ellipsized = false;
        let mut previous_line = None;
        for run in buffer.layout_runs() {
            let soft_wrap = previous_line == Some(run.line_i);
            previous_line = Some(run.line_i);
            let base: usize = text
                .split_inclusive('\n')
                .take(run.line_i)
                .map(str::len)
                .sum();
            let byte = base
                + run
                    .glyphs
                    .iter()
                    .map(|glyph| glyph.start)
                    .min()
                    .unwrap_or(0);
            let suffix = text.get(byte..).unwrap_or("");
            let trimmed = if soft_wrap {
                suffix.trim_start_matches(|ch: char| ch.is_whitespace() && ch != '\n' && ch != '\r')
            } else {
                suffix
            };
            let start = byte + suffix.len() - trimmed.len();
            starts.push(text.get(..start).unwrap_or("").chars().count());
            missing += run
                .glyphs
                .iter()
                .filter(|glyph| glyph.glyph_id == 0)
                .count();
            ellipsized |= run.glyphs.iter().any(|glyph| glyph.start == glyph.end);
        }
        TextLayout {
            buffer,
            center: style.center,
            starts,
            ellipsized,
            missing,
        }
    }

    /// Rasterize a shaped layout at device-pixel coordinates into a premultiplied pixmap.
    #[expect(
        clippy::cast_precision_loss,
        reason = "glyph coordinates and sizes are bounded by the pixmap"
    )]
    pub fn draw(
        &mut self,
        layout: &mut TextLayout,
        pixmap: &mut Pixmap,
        x: f32,
        y: f32,
        color: [u8; 4],
    ) {
        let base_color = Color::rgba(color[0], color[1], color[2], color[3]);
        let mut previous_line = None;
        for run in layout.buffer.layout_runs() {
            let soft_wrap = previous_line == Some(run.line_i);
            previous_line = Some(run.line_i);
            // Keep source offsets stable while removing the visible indentation of wrapped
            // whitespace. Wrapping itself still sees its advance, unlike Pango in some cases.
            let shift = if soft_wrap {
                leading_advance(&run) * if layout.center { 0.5 } else { 1.0 }
            } else {
                0.0
            };
            for glyph in run.glyphs {
                let physical = glyph.physical((-shift, run.line_y), 1.0);
                self.cache.with_pixels(
                    &mut self.fonts,
                    physical.cache_key,
                    glyph.color_opt.unwrap_or(base_color),
                    |gx, gy, color| {
                        let Some(rect) = Rect::from_xywh(
                            x + (physical.x + gx) as f32,
                            y + (physical.y + gy) as f32,
                            1.0,
                            1.0,
                        ) else {
                            return;
                        };
                        let mut paint = Paint::default();
                        paint.set_color_rgba8(color.r(), color.g(), color.b(), color.a());
                        pixmap.fill_rect(rect, &paint, Transform::identity(), None);
                    },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{TextRenderer, TextStyle, leading_advance};

    #[test]
    fn wrapped_leading_whitespace_has_zero_advance() -> Result<(), Box<dyn std::error::Error>> {
        let mut renderer = TextRenderer::new()?;
        let text = "Alpha beta    gamma delta    epsilon zeta eta theta iota kappa.";
        let mut checked = 0;
        for width in 40_u16..260 {
            let layout = renderer.layout(
                text,
                TextStyle {
                    width: f32::from(width),
                    size: 14.5,
                    weight: 600,
                    lines: 3,
                    center: false,
                    scale: 1.0,
                },
            );
            for run in layout.buffer.layout_runs().skip(1) {
                let shift = leading_advance(&run);
                if shift > 0.0 {
                    let first = run
                        .glyphs
                        .iter()
                        .filter(|glyph| {
                            run.text
                                .get(glyph.start..glyph.end)
                                .is_some_and(|s| s.chars().any(|ch| !ch.is_whitespace()))
                        })
                        .min_by_key(|glyph| glyph.start)
                        .ok_or("missing content")?;
                    assert!((first.x - shift).abs() < 0.01);
                    checked += 1;
                }
            }
        }
        assert!(checked > 0, "fixture must exercise leading whitespace");
        Ok(())
    }

    #[test]
    fn pango_hint_metrics_correct_hangul_advance() -> Result<(), Box<dyn std::error::Error>> {
        let (_, family, _) = super::font_match("sans:charset=ac00:weight=bold")?;
        if !family.contains("Noto Sans CJK KR") {
            eprintln!("SKIP: reference Korean family unavailable");
            return Ok(());
        }
        let mut renderer = TextRenderer::new()?;
        let layout = renderer.layout(
            "이",
            TextStyle {
                width: 248.0,
                size: 14.5,
                weight: 600,
                lines: 3,
                center: false,
                scale: 1.0,
            },
        );
        let advance = layout
            .buffer
            .layout_runs()
            .next()
            .and_then(|run| run.glyphs.first())
            .ok_or("missing glyph")?
            .w;
        assert!((advance - 13.0).abs() < 0.01, "hinted advance {advance}");
        Ok(())
    }

    #[test]
    fn fallback_fonts_load_only_on_missing_glyphs() -> Result<(), Box<dyn std::error::Error>> {
        let mut renderer = TextRenderer::new()?;
        let style = TextStyle {
            width: 248.0,
            size: 14.5,
            weight: 600,
            lines: 3,
            center: false,
            scale: 1.0,
        };
        let base_count = renderer.loaded.len();
        let latin = renderer.layout("Hello world", style);
        assert_eq!(latin.missing, 0);
        assert_eq!(renderer.loaded.len(), base_count);
        let fallback_already_loaded = super::font_match("sans:charset=ac00:weight=bold")
            .is_ok_and(|(path, _, index)| renderer.loaded.contains(&(path, index)));
        let korean = renderer.layout("안녕하세요", style);
        if korean.missing == 0 {
            assert!(fallback_already_loaded || renderer.loaded.len() > base_count);
            let after = renderer.loaded.len();
            let again = renderer.layout("안녕하세요", style);
            assert_eq!(again.missing, 0);
            assert_eq!(renderer.loaded.len(), after);
        }
        Ok(())
    }

    #[test]
    fn leading_whitespace_remains_zero_when_width_changes() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut renderer = TextRenderer::new()?;
        let text = "A longer message    can wrap onto another line    without losing its meaning. Again and again.";
        for width in 45_u16..200 {
            let layout = renderer.layout(
                text,
                TextStyle {
                    width: f32::from(width),
                    size: 14.5,
                    weight: 600,
                    lines: 3,
                    center: false,
                    scale: 1.0,
                },
            );
            for run in layout.buffer.layout_runs().skip(1) {
                let shift = leading_advance(&run);
                if shift > 0.0 {
                    let first = run
                        .glyphs
                        .iter()
                        .filter(|glyph| {
                            run.text
                                .get(glyph.start..glyph.end)
                                .is_some_and(|s| s.chars().any(|ch| !ch.is_whitespace()))
                        })
                        .min_by_key(|glyph| glyph.start)
                        .ok_or("missing content")?;
                    assert!(
                        (first.x - shift).abs() < 0.01,
                        "width {width}: leading indentation retained"
                    );
                }
            }
        }
        Ok(())
    }
}

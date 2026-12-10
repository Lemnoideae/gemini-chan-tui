//! PNG decoding to RGBA, byte-compatible with `decodePng` in `src/png.mjs`.
//!
//! The JavaScript decoder accepts 8-bit, non-interlaced PNGs of color types 0, 2, 3, 4 and 6,
//! skips chunk CRCs but verifies the zlib stream (`inflateSync`), and converts to RGBA itself:
//! `tRNS` applies to indexed images only, a palette index past `PLTE` reads as 0. This module
//! decodes the samples with the `png` crate and repeats the same conversion.

use std::fmt;
use std::io::Cursor;
use std::path::Path;

use png::{BitDepth, ColorType, DecodeOptions, Decoder, Transformations};

use crate::cache::Weighed;

/// A decoded frame: `width * height` straight-alpha RGBA pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedFrame {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Row-major RGBA bytes, `width * height * 4` long.
    pub rgba: Vec<u8>,
}

impl Weighed for DecodedFrame {
    fn weight(&self) -> usize {
        self.rgba.capacity()
    }
}

/// Why a PNG could not be decoded.
#[derive(Debug)]
pub enum DecodeError {
    /// The file could not be read.
    Io(std::io::Error),
    /// The `png` crate rejected the data (signature, chunks, zlib stream, filters).
    Png(png::DecodingError),
    /// A valid PNG that `decodePng` does not support (bit depth, interlacing, color type) or an
    /// indexed image without `PLTE`.
    Unsupported(&'static str),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "cannot read PNG: {error}"),
            Self::Png(error) => write!(f, "invalid PNG: {error}"),
            Self::Unsupported(what) => write!(f, "unsupported PNG: {what}"),
        }
    }
}

impl std::error::Error for DecodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Png(error) => Some(error),
            Self::Unsupported(_) => None,
        }
    }
}

impl From<png::DecodingError> for DecodeError {
    fn from(error: png::DecodingError) -> Self {
        Self::Png(error)
    }
}

/// Reads and decodes the PNG at `path`.
///
/// # Errors
///
/// Returns [`DecodeError`] when the file cannot be read or decoded.
pub fn load_png(path: &Path) -> Result<DecodedFrame, DecodeError> {
    decode_png(&std::fs::read(path).map_err(DecodeError::Io)?)
}

/// Decodes PNG bytes to RGBA exactly as `decodePng` does.
///
/// # Errors
///
/// Returns [`DecodeError`] for data `decodePng` rejects. Only well-formed files are known to
/// agree: a damaged file may be rejected here and decoded by `decodePng`, or the reverse.
pub fn decode_png(bytes: &[u8]) -> Result<DecodedFrame, DecodeError> {
    let mut options = DecodeOptions::default();
    options.set_ignore_crc(true);
    options.set_ignore_adler32(false);
    options.set_ignore_text_chunk(true);
    options.set_ignore_iccp_chunk(true);
    let mut decoder = Decoder::new_with_options(Cursor::new(bytes), options);
    decoder.set_transformations(Transformations::IDENTITY);
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    if info.bit_depth != BitDepth::Eight {
        return Err(DecodeError::Unsupported("bit depth other than 8"));
    }
    if info.interlaced {
        return Err(DecodeError::Unsupported("interlaced"));
    }
    let color_type = info.color_type;
    let palette = info.palette.as_deref().map(<[u8]>::to_vec);
    let trns = info.trns.as_deref().map(<[u8]>::to_vec);
    let mut samples = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or(DecodeError::Unsupported("size overflow"))?
    ];
    let output = reader.next_frame(&mut samples)?;
    samples.truncate(output.buffer_size());
    let mut rgba = match color_type {
        ColorType::Rgba => samples,
        ColorType::Rgb => samples
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        ColorType::Grayscale => samples.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        ColorType::GrayscaleAlpha => samples
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[g, a]| [g, g, g, a])
            .collect(),
        ColorType::Indexed => {
            let palette = palette.ok_or(DecodeError::Unsupported("indexed image without PLTE"))?;
            let trns = trns.unwrap_or_default();
            let channel = |at: usize| palette.get(at).copied().unwrap_or(0);
            samples
                .iter()
                .flat_map(|&index| {
                    let at = usize::from(index) * 3;
                    let alpha = trns.get(usize::from(index)).copied().unwrap_or(255);
                    [channel(at), channel(at + 1), channel(at + 2), alpha]
                })
                .collect()
        }
    };
    // `flat_map` cannot size the vector exactly; the cache weighs frames by capacity.
    rgba.shrink_to_fit();
    Ok(DecodedFrame {
        width: output.width,
        height: output.height,
        rgba,
    })
}

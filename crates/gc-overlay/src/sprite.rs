//! Premultiplied sprite pixels, sparse row spans, and a shared byte-budget cache.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufReader, Read as _};
use std::mem::size_of;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use gc_frames::decode::{DecodeError, DecodedFrame};
use png::{BitDepth, ColorType, DecodeOptions, Decoder, Transformations};

use crate::shadow::Preset;

/// Shared sprite and shadow allocation budget (M1).
pub const CACHE_BUDGET: usize = 16 * 1024 * 1024;
/// Maximum number of frames in a prefetch window (M2).
pub const PREFETCH_LIMIT: usize = 8;
/// Default byte budget for the on-disk decoded sprite cache (`overlay-sprites-v1`).
pub const DISK_CACHE_BUDGET: u64 = 512 * 1024 * 1024;
/// Disk sprite cache directory of the standard (392×252) frames.
pub const STANDARD_SPRITE_DIR: &str = "overlay-sprites-v1";
/// Disk sprite cache directory of the high-quality (560×360) frames.
pub const HQ_SPRITE_DIR: &str = "overlay-sprites-hq-v1";

/// The two supported native-endian `wl_shm` byte orders on little-endian hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelOrder {
    /// `Abgr8888`: R, G, B, A in memory.
    Rgba,
    /// `Argb8888`: B, G, R, A in memory.
    Bgra,
}

/// Scale a sprite to the requested height, optionally limiting its width, as Python does.
#[must_use]
pub fn sprite_dimensions(size: f64, width: i32, height: i32, max_width: Option<f64>) -> (f64, f64) {
    if width <= 0 || height <= 0 {
        return (size.trunc().max(1.0), size.trunc().max(1.0));
    }
    let mut scale = size / f64::from(height);
    if let Some(limit) = max_width.filter(|limit| *limit > 0.0) {
        scale = scale.min(limit / f64::from(width));
    }
    (
        (f64::from(width) * scale).round_ties_even().max(1.0),
        (f64::from(height) * scale).round_ties_even().max(1.0),
    )
}

fn multiply(channel: u8, alpha: u8) -> u8 {
    let value = u32::from(channel) * u32::from(alpha) + 128;
    u8::try_from((value + (value >> 8)) >> 8).unwrap_or(u8::MAX)
}

/// Convert straight RGBA pixels to premultiplied pixels in the requested memory order.
pub fn premultiply(pixels: &mut [u8], order: PixelOrder) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = [pixel[0], pixel[1], pixel[2], pixel[3]];
        let rgb = [multiply(r, a), multiply(g, a), multiply(b, a)];
        let bytes = match order {
            PixelOrder::Rgba => [rgb[0], rgb[1], rgb[2], a],
            PixelOrder::Bgra => [rgb[2], rgb[1], rgb[0], a],
        };
        pixel.copy_from_slice(&bytes);
    }
}

/// Buffers reused by every decode on a thread, so that a frame only allocates
/// its exact result.
#[derive(Default)]
struct Scratch {
    /// One scanline as stored in the file.
    line: Vec<u8>,
    /// The same scanline as straight RGBA.
    rgba: Vec<u8>,
    builder: Builder,
}

thread_local! {
    static SCRATCH: RefCell<Scratch> = RefCell::default();
}

/// Collects the visible runs of successive rows.
#[derive(Default)]
struct Builder {
    spans: Vec<Span>,
    pixels: Vec<u8>,
    bounds: Option<(u32, u32, u32, u32)>,
}

impl Builder {
    fn clear(&mut self) {
        self.spans.clear();
        self.pixels.clear();
        self.bounds = None;
    }

    /// Add row `y` of straight RGBA pixels.
    fn push_row(&mut self, y: usize, row: &[[u8; 4]]) -> Option<()> {
        let mut x = 0;
        while x < row.len() {
            if row[x][3] == 0 {
                x += 1;
                continue;
            }
            let start = x;
            while x < row.len() && row[x][3] != 0 {
                x += 1;
            }
            let offset = self.pixels.len();
            self.pixels.extend_from_slice(row[start..x].as_flattened());
            premultiply(&mut self.pixels[offset..], PixelOrder::Rgba);
            self.spans.push(Span {
                x: u16::try_from(start).ok()?,
                y: u16::try_from(y).ok()?,
                len: u16::try_from(x - start).ok()?,
                offset: u32::try_from(offset).ok()?,
            });
            let (left, right) = (u32::try_from(start).ok()?, u32::try_from(x).ok()?);
            let top = u32::try_from(y).ok()?;
            let (x0, y0, x1, y1) = self.bounds.unwrap_or((left, top, right, top + 1));
            self.bounds = Some((x0.min(left), y0.min(top), x1.max(right), y1.max(top + 1)));
        }
        Some(())
    }

    fn finish(&self, width: u32, height: u32) -> Sprite {
        Sprite {
            width,
            height,
            bounds: self
                .bounds
                .map(|(x0, y0, x1, y1)| (x0, y0, x1 - x0, y1 - y0)),
            // Exact sizes: growth would leave freed blocks behind for every frame.
            spans: self.spans.as_slice().to_vec(),
            pixels: self.pixels.as_slice().to_vec(),
        }
    }
}

/// The decoding of `gc_frames::decode::decode_png`, one row at a time.
fn decode_sparse(
    input: impl std::io::BufRead + std::io::Seek,
    scratch: &mut Scratch,
) -> Result<Sprite, DecodeError> {
    let mut options = DecodeOptions::default();
    options.set_ignore_crc(true);
    options.set_ignore_adler32(false);
    options.set_ignore_text_chunk(true);
    options.set_ignore_iccp_chunk(true);
    let mut decoder = Decoder::new_with_options(input, options);
    decoder.set_transformations(Transformations::IDENTITY);
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    if info.bit_depth != BitDepth::Eight {
        return Err(DecodeError::Unsupported("bit depth other than 8"));
    }
    if info.interlaced {
        return Err(DecodeError::Unsupported("interlaced"));
    }
    let (width, height) = (info.width, info.height);
    let color_type = info.color_type;
    let palette = info.palette.as_deref().map(<[u8]>::to_vec);
    let trns = info.trns.as_deref().map_or_else(Vec::new, <[u8]>::to_vec);
    if color_type == ColorType::Indexed && palette.is_none() {
        return Err(DecodeError::Unsupported("indexed image without PLTE"));
    }
    let palette = palette.unwrap_or_default();
    let line = reader
        .output_line_size(width)
        .ok_or(DecodeError::Unsupported("size overflow"))?;
    scratch.line.resize(line, 0);
    scratch.builder.clear();
    for y in 0..height as usize {
        if reader.read_row(&mut scratch.line)?.is_none() {
            return Err(DecodeError::Unsupported("truncated image"));
        }
        let samples = &scratch.line;
        let rgba = &mut scratch.rgba;
        rgba.clear();
        match color_type {
            ColorType::Rgba => rgba.extend_from_slice(samples),
            ColorType::Rgb => rgba.extend(
                samples
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|&[r, g, b]| [r, g, b, 255]),
            ),
            ColorType::Grayscale => {
                rgba.extend(samples.iter().flat_map(|&g| [g, g, g, 255]));
            }
            ColorType::GrayscaleAlpha => rgba.extend(
                samples
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .flat_map(|&[g, a]| [g, g, g, a]),
            ),
            ColorType::Indexed => {
                let channel = |at: usize| palette.get(at).copied().unwrap_or(0);
                rgba.extend(samples.iter().flat_map(|&index| {
                    let at = usize::from(index) * 3;
                    let alpha = trns.get(usize::from(index)).copied().unwrap_or(255);
                    [channel(at), channel(at + 1), channel(at + 2), alpha]
                }));
            }
        }
        scratch
            .builder
            .push_row(y, rgba.as_chunks::<4>().0)
            .ok_or(DecodeError::Unsupported("frame too large"))?;
    }
    Ok(scratch.builder.finish(width, height))
}

#[derive(Debug, Clone, Copy)]
struct Span {
    x: u16,
    y: u16,
    /// Length in pixels.
    len: u16,
    /// Byte offset into the pixel storage.
    offset: u32,
}

/// Sparse, premultiplied RGBA rows; fully transparent pixels consume no pixel storage.
#[derive(Debug)]
pub struct Sprite {
    width: u32,
    height: u32,
    bounds: Option<(u32, u32, u32, u32)>,
    spans: Vec<Span>,
    pixels: Vec<u8>,
}

impl Sprite {
    /// Build sparse spans from a decoded frame. Returns `None` for inconsistent dimensions.
    #[must_use]
    pub fn from_frame(frame: &DecodedFrame) -> Option<Self> {
        let width = usize::try_from(frame.width).ok()?;
        let height = usize::try_from(frame.height).ok()?;
        if width.checked_mul(height)?.checked_mul(4)? != frame.rgba.len() {
            return None;
        }
        SCRATCH.with_borrow_mut(|scratch| {
            scratch.builder.clear();
            for (y, row) in frame.rgba.chunks_exact(width.max(1) * 4).enumerate() {
                scratch.builder.push_row(y, row.as_chunks::<4>().0)?;
            }
            Some(scratch.builder.finish(frame.width, frame.height))
        })
    }

    /// Decode a PNG from disk row by row into sparse spans, without ever holding
    /// the full image. Accepts the files [`gc_frames::decode::load_png`] does and
    /// yields the pixels [`Self::from_frame`] would.
    ///
    /// # Errors
    /// Returns an error when the file cannot be read or decoded.
    pub fn load(path: &Path) -> Result<Self, DecodeError> {
        let file = File::open(path).map_err(DecodeError::Io)?;
        SCRATCH.with_borrow_mut(|scratch| decode_sparse(BufReader::new(file), scratch))
    }

    /// Tight bounding box around nontransparent pixels, or `None` for an empty sprite.
    #[must_use]
    pub fn bounds(&self) -> Option<(u32, u32, u32, u32)> {
        self.bounds
    }

    /// Pixel dimensions of the source frame.
    #[must_use]
    pub const fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Write the full premultiplied image into the start of `dst`, which may be longer.
    ///
    /// Returns `false`, leaving `dst` untouched, if it is too short.
    pub fn write_pixels(&self, dst: &mut [u8], order: PixelOrder) -> bool {
        let width = self.width as usize;
        let Some(image) = dst.get_mut(..width * self.height as usize * 4) else {
            return false;
        };
        image.fill(0);
        for span in &self.spans {
            let at = (usize::from(span.y) * width + usize::from(span.x)) * 4;
            let (from, len) = (span.offset as usize, usize::from(span.len) * 4);
            let target = &mut image[at..at + len];
            target.copy_from_slice(&self.pixels[from..from + len]);
            if order == PixelOrder::Bgra {
                for pixel in target.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
            }
        }
        true
    }

    /// Reconstruct a full premultiplied image in the requested memory order.
    #[must_use]
    pub fn pixels(&self, order: PixelOrder) -> Vec<u8> {
        let mut output = vec![0; self.width as usize * self.height as usize * 4];
        // The buffer has exactly the required length.
        let _ = self.write_pixels(&mut output, order);
        output
    }

    /// Visible runs as `(x, y, premultiplied RGBA pixels)`.
    pub(crate) fn rows(&self) -> impl Iterator<Item = (u32, u32, &[[u8; 4]])> {
        self.spans.iter().map(|span| {
            let from = span.offset as usize;
            let bytes = &self.pixels[from..from + usize::from(span.len) * 4];
            (
                u32::from(span.x),
                u32::from(span.y),
                bytes.as_chunks::<4>().0,
            )
        })
    }

    fn heap_bytes(&self) -> usize {
        self.spans.capacity() * size_of::<Span>() + self.pixels.capacity()
    }
}

const DISK_MAGIC: [u8; 8] = *b"GCSPR01\0";
/// Magic, source stamp, dimensions, bounds and the two body lengths.
const DISK_HEADER: usize = 8 + 8 + 8 + 4 + 4 + 4 + 1 + 16 + 4 + 4;
/// Bytes per span in a disk entry.
const DISK_SPAN: usize = 10;
/// Larger disk entries are neither read nor written.
const DISK_LIMIT: usize = 16 * 1024 * 1024;

thread_local! {
    static DISK_SCRATCH: RefCell<Vec<u8>> = RefCell::default();
}

/// What identifies the version of a source file.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    length: u64,
    seconds: i64,
    nanos: u32,
}

impl Stamp {
    /// `None` when the file system reports no usable modification time.
    fn of(metadata: &std::fs::Metadata) -> Option<Self> {
        let modified = metadata.modified().ok()?;
        let (seconds, nanos) = match modified.duration_since(UNIX_EPOCH) {
            Ok(after) => (i64::try_from(after.as_secs()).ok()?, after.subsec_nanos()),
            Err(error) => {
                let before = error.duration();
                (
                    i64::try_from(before.as_secs()).ok()?.checked_neg()?,
                    before.subsec_nanos(),
                )
            }
        };
        Some(Self {
            length: metadata.len(),
            seconds,
            nanos,
        })
    }
}

/// Little-endian reader over the fixed header.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
}

/// Rebuild a sprite from a disk entry of the given source version; `None` if the
/// entry is stale or anything about it is inconsistent.
fn from_disk(bytes: &[u8], stamp: Stamp) -> Option<Sprite> {
    let mut fields = Fields(bytes);
    if fields.take::<8>()? != DISK_MAGIC
        || u64::from_le_bytes(fields.take()?) != stamp.length
        || i64::from_le_bytes(fields.take()?) != stamp.seconds
        || fields.u32()? != stamp.nanos
    {
        return None;
    }
    let (width, height) = (fields.u32()?, fields.u32()?);
    let largest = u32::from(u16::MAX);
    if width == 0 || height == 0 || width > largest || height > largest {
        return None;
    }
    let [has_bounds] = fields.take::<1>()?;
    let bounds = [fields.u32()?, fields.u32()?, fields.u32()?, fields.u32()?];
    let span_count = usize::try_from(fields.u32()?).ok()?;
    let pixel_bytes = usize::try_from(fields.u32()?).ok()?;
    let span_bytes = span_count.checked_mul(DISK_SPAN)?;
    if has_bounds > 1
        || pixel_bytes % 4 != 0
        || fields.0.len() != span_bytes.checked_add(pixel_bytes)?
    {
        return None;
    }
    let [x, y, w, h] = bounds;
    if has_bounds == 1
        && (w == 0
            || h == 0
            || u64::from(x) + u64::from(w) > u64::from(width)
            || u64::from(y) + u64::from(h) > u64::from(height))
    {
        return None;
    }
    let (table, pixels) = fields.0.split_at(span_bytes);
    let mut spans = Vec::with_capacity(span_count);
    for row in table.as_chunks::<DISK_SPAN>().0 {
        let [x0, x1, y0, y1, l0, l1, o0, o1, o2, o3] = *row;
        let span = Span {
            x: u16::from_le_bytes([x0, x1]),
            y: u16::from_le_bytes([y0, y1]),
            len: u16::from_le_bytes([l0, l1]),
            offset: u32::from_le_bytes([o0, o1, o2, o3]),
        };
        let offset = usize::try_from(span.offset).ok()?;
        if u32::from(span.x) + u32::from(span.len) > width
            || u32::from(span.y) >= height
            || offset % 4 != 0
            || offset.checked_add(usize::from(span.len) * 4)? > pixels.len()
        {
            return None;
        }
        spans.push(span);
    }
    Some(Sprite {
        width,
        height,
        bounds: (has_bounds == 1).then_some((x, y, w, h)),
        spans,
        pixels: pixels.to_vec(),
    })
}

/// Serialize a disk entry; `false` if the sprite is too large for one.
fn to_disk(sprite: &Sprite, stamp: Stamp, out: &mut Vec<u8>) -> bool {
    let size = DISK_HEADER + sprite.spans.len() * DISK_SPAN + sprite.pixels.len();
    let (Ok(span_count), Ok(pixel_bytes)) = (
        u32::try_from(sprite.spans.len()),
        u32::try_from(sprite.pixels.len()),
    ) else {
        return false;
    };
    if size > DISK_LIMIT {
        return false;
    }
    out.clear();
    out.reserve(size);
    out.extend_from_slice(&DISK_MAGIC);
    out.extend_from_slice(&stamp.length.to_le_bytes());
    out.extend_from_slice(&stamp.seconds.to_le_bytes());
    for value in [stamp.nanos, sprite.width, sprite.height] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.push(u8::from(sprite.bounds.is_some()));
    let (x, y, w, h) = sprite.bounds.unwrap_or_default();
    for value in [x, y, w, h, span_count, pixel_bytes] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    for span in &sprite.spans {
        for value in [span.x, span.y, span.len] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&span.offset.to_le_bytes());
    }
    out.extend_from_slice(&sprite.pixels);
    true
}

/// Decoded sprites kept on disk, so that a frame is decompressed from PNG once.
///
/// Every failure to read or write an entry falls back to the PNG.
#[derive(Debug, Clone)]
pub struct DiskSpriteCache {
    source_root: PathBuf,
    cache_root: PathBuf,
    budget: u64,
    written_since_prune: Arc<AtomicU64>,
}

impl DiskSpriteCache {
    /// Cache the PNGs below `source_root` as files below `cache_root` with the
    /// default [`DISK_CACHE_BUDGET`].
    #[must_use]
    pub fn new(source_root: PathBuf, cache_root: PathBuf) -> Self {
        Self::with_budget(source_root, cache_root, DISK_CACHE_BUDGET)
    }

    /// Cache the PNGs below `source_root` as files below `cache_root` up to `budget` bytes.
    #[must_use]
    pub fn with_budget(source_root: PathBuf, cache_root: PathBuf, budget: u64) -> Self {
        Self {
            source_root,
            cache_root,
            budget,
            written_since_prune: Arc::new(AtomicU64::new(0)),
        }
    }

    /// The maximum number of bytes retained on disk for cached sprites.
    #[must_use]
    pub fn budget(&self) -> u64 {
        self.budget
    }

    /// The cache next to the extracted frames, never inside them.
    #[must_use]
    pub fn from_frame_cache_dir(frame_cache_dir: &Path) -> Option<Self> {
        Self::from_frame_cache_dir_named(frame_cache_dir, STANDARD_SPRITE_DIR)
    }

    /// The cache named `dir_name` next to the extracted frames, so that each frame
    /// quality keeps its own entries and budget.
    #[must_use]
    pub fn from_frame_cache_dir_named(frame_cache_dir: &Path, dir_name: &str) -> Option<Self> {
        Some(Self::new(
            frame_cache_dir.to_path_buf(),
            frame_cache_dir.parent()?.join(dir_name),
        ))
    }

    /// The entry of a source path; `None` for paths outside the source root.
    fn entry_path(&self, path: &Path) -> Option<PathBuf> {
        let relative = path.strip_prefix(&self.source_root).ok()?;
        // `..` would leave the cache root.
        relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
            .then(|| self.cache_root.join(relative).with_extension("gcspr"))
    }

    /// [`Sprite::load`] through the cache.
    ///
    /// # Errors
    /// Returns an error when the source PNG cannot be read or decoded.
    pub fn load(&self, path: &Path) -> Result<Sprite, DecodeError> {
        let Some(entry) = self.entry_path(path) else {
            return Sprite::load(path);
        };
        let metadata = std::fs::metadata(path).map_err(DecodeError::Io)?;
        let Some(stamp) = Stamp::of(&metadata) else {
            return Sprite::load(path);
        };
        DISK_SCRATCH.with_borrow_mut(|scratch| {
            scratch.clear();
            let read = File::open(&entry)
                .and_then(|file| file.take(DISK_LIMIT as u64 + 1).read_to_end(scratch));
            if read.is_ok_and(|length| length <= DISK_LIMIT)
                && let Some(sprite) = from_disk(scratch, stamp)
            {
                return Ok(sprite);
            }
            let sprite = Sprite::load(path)?;
            if to_disk(&sprite, stamp, scratch) {
                let written = u64::try_from(scratch.len()).unwrap_or(u64::MAX);
                if written <= self.budget && store(&entry, scratch) {
                    let since_prune = self
                        .written_since_prune
                        .fetch_add(written, Ordering::Relaxed)
                        .saturating_add(written);
                    let threshold = (self.budget / 16).max(1);
                    if since_prune >= threshold {
                        self.written_since_prune.store(0, Ordering::Relaxed);
                        let _ = self.prune_keeping(Some(&entry));
                    }
                }
            }
            Ok(sprite)
        })
    }

    /// Remove orphaned cache entries, enforce [`Self::budget`] by deleting the
    /// oldest `.gcspr` files, and remove any empty subdirectories left behind.
    ///
    /// Returns the total number of bytes freed from disk.
    ///
    /// # Errors
    /// Returns an error if reading the cache root directory fails.
    pub fn prune(&self) -> std::io::Result<u64> {
        self.prune_keeping(None)
    }

    fn prune_keeping(&self, keep: Option<&Path>) -> std::io::Result<u64> {
        if !self.cache_root.is_dir() {
            return Ok(0);
        }
        // Only remove orphans when source_root exists, so an unmounted cache source
        // never wipes valid sprites.
        let source_available = self.source_root.is_dir();
        let mut dirs = vec![self.cache_root.clone()];
        let mut postorder_dirs = Vec::new();
        let mut entries: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
        let mut total_bytes: u64 = 0;
        let mut removed_bytes: u64 = 0;

        while let Some(dir) = dirs.pop() {
            let read_dir = match std::fs::read_dir(&dir) {
                Ok(iter) => iter,
                Err(err) if dir == self.cache_root => return Err(err),
                Err(_) => continue,
            };
            for item in read_dir {
                let Ok(item) = item else { continue };
                let Ok(file_type) = item.file_type() else {
                    continue;
                };
                if file_type.is_symlink() {
                    continue;
                }
                let path = item.path();
                if file_type.is_dir() {
                    postorder_dirs.push(path.clone());
                    dirs.push(path);
                    continue;
                }
                if !file_type.is_file()
                    || path.extension().and_then(|ext| ext.to_str()) != Some("gcspr")
                {
                    continue;
                }
                let Ok(meta) = item.metadata() else { continue };
                let len = meta.len();
                let kept = keep.is_some_and(|candidate| candidate == path);
                if !kept
                    && source_available
                    && let Ok(rel) = path.strip_prefix(&self.cache_root)
                    && !self.source_root.join(rel).with_extension("png").is_file()
                {
                    if std::fs::remove_file(&path).is_ok() {
                        removed_bytes = removed_bytes.saturating_add(len);
                    }
                    continue;
                }
                total_bytes = total_bytes.saturating_add(len);
                if !kept {
                    let modified = meta.modified().unwrap_or(UNIX_EPOCH);
                    entries.push((modified, len, path));
                }
            }
        }

        if total_bytes > self.budget {
            entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
            for (_modified, len, path) in entries {
                if total_bytes <= self.budget {
                    break;
                }
                if std::fs::remove_file(&path).is_ok() {
                    total_bytes = total_bytes.saturating_sub(len);
                    removed_bytes = removed_bytes.saturating_add(len);
                }
            }
        }

        for dir in postorder_dirs.into_iter().rev() {
            let _ = std::fs::remove_dir(dir);
        }
        Ok(removed_bytes)
    }
}

/// Replace a disk entry atomically. A read-only or full file system only costs
/// the decode next time.
fn store(entry: &Path, bytes: &[u8]) -> bool {
    let Some(parent) = entry.parent() else {
        return false;
    };
    let mut temporary = entry.as_os_str().to_owned();
    temporary.push(format!(".tmp.{}", std::process::id()));
    if std::fs::create_dir_all(parent).is_ok()
        && std::fs::write(&temporary, bytes)
            .and_then(|()| std::fs::rename(&temporary, entry))
            .is_ok()
    {
        return true;
    }
    // Nothing to clean up if the write never created the file.
    let _ = std::fs::remove_file(&temporary);
    false
}

/// A cached allocation; shadow data shares the same budget as sprites.
#[derive(Debug)]
pub enum CachedImage {
    /// Sparse premultiplied sprite.
    Sprite(Sprite),
    /// Low-resolution alpha map and its dimensions.
    Shadow {
        /// Map width in pixels.
        width: u32,
        /// Map height in pixels.
        height: u32,
        /// Row-major alpha bytes.
        alpha: Vec<u8>,
    },
}
impl CachedImage {
    fn heap_bytes(&self) -> usize {
        match self {
            Self::Sprite(sprite) => sprite.heap_bytes(),
            Self::Shadow { alpha, .. } => alpha.capacity(),
        }
    }
}

/// Distinguishes a frame from shadows derived from the same path.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CacheKey {
    /// A decoded sprite frame.
    Sprite(PathBuf),
    /// A silhouette for a specific geometry, preset, and device scale.
    Shadow {
        /// Source frame path.
        path: PathBuf,
        /// Preset name.
        preset: String,
        /// Scaled sprite dimensions in logical pixels.
        draw_size: (u32, u32),
        /// Device scale on each axis, in thousandths.
        scale_milli: (u32, u32),
    },
}
impl CacheKey {
    fn heap_bytes(&self) -> usize {
        match self {
            Self::Sprite(path) => path.capacity(),
            Self::Shadow { path, preset, .. } => path.capacity() + preset.capacity(),
        }
    }
}

/// Evicted keys remembered for re-admission.
const GHOSTS: usize = 256;
/// A key returning within this many sprite accesses of its eviction belongs to a
/// loop, not to a single pass.
const GHOST_WINDOW: u64 = 140;

#[derive(Debug)]
struct Node {
    image: CachedImage,
    prefetched: bool,
    protected: bool,
    /// Clock value of the last use; the smallest of a segment leaves first.
    used: u64,
}

#[derive(Debug)]
struct ShadowNode {
    preset: String,
    draw_size: (u32, u32),
    scale_milli: (u32, u32),
    node: Node,
}
impl ShadowNode {
    fn heap_bytes(&self) -> usize {
        self.preset.capacity() + self.node.image.heap_bytes()
    }
}

/// Everything cached for one frame path, so that lookups need only the path.
#[derive(Debug, Default)]
struct Slot {
    sprite: Option<Node>,
    shadows: Vec<ShadowNode>,
}
impl Slot {
    fn heap_bytes(&self) -> usize {
        self.sprite
            .as_ref()
            .map_or(0, |node| node.image.heap_bytes())
            + self.shadows.capacity() * size_of::<ShadowNode>()
            + self
                .shadows
                .iter()
                .map(ShadowNode::heap_bytes)
                .sum::<usize>()
    }
    fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.sprite
            .iter()
            .chain(self.shadows.iter().map(|shadow| &shadow.node))
    }
    fn nodes_mut(&mut self) -> impl Iterator<Item = &mut Node> {
        self.sprite
            .iter_mut()
            .chain(self.shadows.iter_mut().map(|shadow| &mut shadow.node))
    }
    fn find_shadow(
        &self,
        preset: &str,
        draw_size: (u32, u32),
        scale_milli: (u32, u32),
    ) -> Option<usize> {
        self.shadows.iter().position(|shadow| {
            shadow.preset == preset
                && shadow.draw_size == draw_size
                && shadow.scale_milli == scale_milli
        })
    }
}

/// The preset part of a shadow key, written without allocating.
#[derive(Default)]
struct PresetName {
    bytes: [u8; 24],
    len: usize,
}
impl std::fmt::Write for PresetName {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        let end = self.len + text.len();
        self.bytes
            .get_mut(self.len..end)
            .ok_or(std::fmt::Error)?
            .copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}
impl PresetName {
    fn new(preset: Preset) -> Self {
        let mut name = Self::default();
        // Two `u32` values and a slash always fit.
        let _ = std::fmt::write(
            &mut name,
            format_args!("{}/{}", preset.radius, preset.downscale),
        );
        name
    }
    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or_default()
    }
}

/// Which entry of a slot is meant.
#[derive(Clone, Copy)]
enum Which {
    Sprite,
    Shadow(usize),
}

/// The shadow part of a key: preset, draw size and scale.
type ShadowParts<'a> = (&'a str, (u32, u32), (u32, u32));

fn ghost_hash(path: &Path, shadow: Option<ShadowParts<'_>>) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    shadow.hash(&mut hasher);
    hasher.finish()
}

/// A scan-resistant cache whose accounted heap allocations stay within M1.
///
/// New entries are probationary and leave first. An entry used again, or one that
/// returns shortly after being evicted, moves to the protected segment, so a
/// clip shown once cannot push out the loop that keeps playing.
#[derive(Debug)]
pub struct RenderCache {
    slots: HashMap<PathBuf, Slot>,
    /// Orders uses for eviction.
    clock: u64,
    /// Counts sprite uses, which pass at the frame rate.
    access_seq: u64,
    heap: usize,
    protected_bytes: usize,
    ghosts: Vec<(u64, u64)>,
    next_ghost: usize,
    budget: usize,
}
impl Default for RenderCache {
    fn default() -> Self {
        Self::with_budget(CACHE_BUDGET)
    }
}
impl RenderCache {
    /// Create an empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// An empty cache limited to `budget` bytes, never more than [`CACHE_BUDGET`].
    #[must_use]
    pub fn with_budget(budget: usize) -> Self {
        Self {
            slots: HashMap::new(),
            clock: 0,
            access_seq: 0,
            heap: 0,
            protected_bytes: 0,
            ghosts: Vec::new(),
            next_ghost: 0,
            budget: budget.min(CACHE_BUDGET),
        }
    }
    /// Bytes of a hash table able to hold `capacity` entries: a power-of-two
    /// bucket array, at most 7/8 full, with one control byte per bucket.
    fn table_bytes(capacity: usize) -> usize {
        if capacity == 0 {
            return 0;
        }
        let buckets = (capacity.saturating_mul(8) / 7).next_power_of_two().max(4);
        buckets * (size_of::<(PathBuf, Slot)>() + 1) + 16
    }
    /// Account the hash table, the ghost ring, path allocations, spans, pixels
    /// and shadow maps.
    #[must_use]
    pub fn bytes(&self) -> usize {
        Self::table_bytes(self.slots.capacity())
            + self.ghosts.capacity() * size_of::<(u64, u64)>()
            + self.heap
    }
    /// Number of currently resident prefetched frames.
    #[must_use]
    pub fn prefetched(&self) -> usize {
        self.slots
            .values()
            .flat_map(Slot::nodes)
            .filter(|node| node.prefetched)
            .count()
    }
    /// The resident sprite of `path`, without counting it as a use.
    #[must_use]
    pub fn peek_sprite(&self, path: &Path) -> Option<&Sprite> {
        match &self.slots.get(path)?.sprite.as_ref()?.image {
            CachedImage::Sprite(sprite) => Some(sprite),
            CachedImage::Shadow { .. } => None,
        }
    }
    /// Get a cache entry and count the use.
    pub fn get(&mut self, key: &CacheKey) -> Option<&CachedImage> {
        match key {
            CacheKey::Sprite(path) => self.get_sprite(path),
            CacheKey::Shadow {
                path,
                preset,
                draw_size,
                scale_milli,
            } => self.shadow(path, preset, *draw_size, *scale_milli),
        }
    }
    /// [`Self::get`] of a sprite without building a key.
    pub fn get_sprite(&mut self, path: &Path) -> Option<&CachedImage> {
        self.hit(path, Which::Sprite)
    }
    /// [`Self::get`] of a shadow without building a key.
    pub fn get_shadow(
        &mut self,
        path: &Path,
        preset: Preset,
        draw_size: [u32; 2],
        scale_milli: (u32, u32),
    ) -> Option<&CachedImage> {
        self.shadow(
            path,
            PresetName::new(preset).as_str(),
            (draw_size[0], draw_size[1]),
            scale_milli,
        )
    }
    fn shadow(
        &mut self,
        path: &Path,
        preset: &str,
        draw_size: (u32, u32),
        scale_milli: (u32, u32),
    ) -> Option<&CachedImage> {
        let index = self
            .slots
            .get(path)?
            .find_shadow(preset, draw_size, scale_milli)?;
        self.hit(path, Which::Shadow(index))
    }
    fn hit(&mut self, path: &Path, which: Which) -> Option<&CachedImage> {
        let slot = self.slots.get_mut(path)?;
        let node = match which {
            Which::Sprite => slot.sprite.as_mut()?,
            Which::Shadow(index) => &mut slot.shadows.get_mut(index)?.node,
        };
        // Drawn now, so the next prefetch window must not drop it.
        node.prefetched = false;
        // Using the entry that was used last, as when a frame is drawn right
        // after it was decoded, is still the same use.
        let repeat = node.used == self.clock;
        if !repeat {
            self.clock += 1;
            node.used = self.clock;
            if matches!(which, Which::Sprite) {
                self.access_seq += 1;
            }
            if !node.protected {
                node.protected = true;
                self.protected_bytes += node.image.heap_bytes();
                self.demote();
            }
        }
        let slot = self.slots.get(path)?;
        match which {
            Which::Sprite => slot.sprite.as_ref().map(|node| &node.image),
            Which::Shadow(index) => slot.shadows.get(index).map(|shadow| &shadow.node.image),
        }
    }
    /// Share of the budget for reused entries. The rest stays free for more
    /// than a prefetch window of new frames even in a small cache.
    const fn protected_budget(&self) -> usize {
        self.budget / 4 * 3
    }
    /// Move the oldest protected entries back until the segment fits.
    fn demote(&mut self) {
        while self.protected_bytes > self.protected_budget() {
            let Some(oldest) = self
                .slots
                .values_mut()
                .flat_map(Slot::nodes_mut)
                .filter(|node| node.protected)
                .min_by_key(|node| node.used)
            else {
                break;
            };
            self.clock += 1;
            oldest.used = self.clock;
            oldest.protected = false;
            self.protected_bytes -= oldest.image.heap_bytes();
        }
    }
    /// Drop every entry of `path` that `remove` selects, returning the removed ones.
    fn remove_where(&mut self, path: &Path, remove: impl Fn(&Node) -> bool) {
        let Some(slot) = self.slots.get_mut(path) else {
            return;
        };
        let before = slot.heap_bytes();
        let mut freed = 0;
        if let Some(node) = slot.sprite.take_if(|node| remove(node))
            && node.protected
        {
            freed += node.image.heap_bytes();
        }
        slot.shadows.retain(|shadow| {
            let drop = remove(&shadow.node);
            if drop && shadow.node.protected {
                freed += shadow.node.image.heap_bytes();
            }
            !drop
        });
        self.protected_bytes -= freed;
        let empty = slot.sprite.is_none() && slot.shadows.is_empty();
        let after = if empty { 0 } else { slot.heap_bytes() };
        self.heap = self.heap + after - before;
        if empty && let Some((path, _)) = self.slots.remove_entry(path) {
            self.heap -= path.capacity();
        }
    }
    /// Evict the entry used at `used`, remembering its key.
    fn evict(&mut self, path: &Path, used: u64) {
        let Some(slot) = self.slots.get(path) else {
            return;
        };
        let hash = if slot.sprite.as_ref().is_some_and(|node| node.used == used) {
            ghost_hash(path, None)
        } else if let Some(shadow) = slot.shadows.iter().find(|s| s.node.used == used) {
            ghost_hash(
                path,
                Some((&shadow.preset, shadow.draw_size, shadow.scale_milli)),
            )
        } else {
            return;
        };
        if self.ghosts.capacity() == 0 {
            self.ghosts.reserve_exact(GHOSTS);
        }
        let ghost = (hash, self.access_seq);
        if self.ghosts.len() < GHOSTS {
            self.ghosts.push(ghost);
        } else {
            self.ghosts[self.next_ghost] = ghost;
        }
        self.next_ghost = (self.next_ghost + 1) % GHOSTS;
        self.remove_where(path, |node| node.used == used);
    }
    /// The next entry to give up: probationary before protected, oldest first.
    fn victim(&self, keep: u64) -> Option<(PathBuf, u64)> {
        self.slots
            .iter()
            .flat_map(|(path, slot)| slot.nodes().map(move |node| (path, node)))
            .filter(|(_, node)| node.used != keep)
            .min_by_key(|(_, node)| (node.protected, node.used))
            .map(|(path, node)| (path.clone(), node.used))
    }
    /// Insert an entry, evicting others. Oversized or mismatched values are rejected.
    pub fn insert(&mut self, key: CacheKey, image: CachedImage) -> bool {
        let is_sprite = match (&key, &image) {
            (CacheKey::Sprite(_), CachedImage::Sprite(_)) => true,
            (CacheKey::Shadow { .. }, CachedImage::Shadow { .. }) => false,
            _ => return false,
        };
        let weight = image.heap_bytes();
        if weight
            .saturating_add(key.heap_bytes())
            .saturating_add(Self::table_bytes(1))
            > self.budget
        {
            return false;
        }
        let (path, shadow) = match key {
            CacheKey::Sprite(path) => (path, None),
            CacheKey::Shadow {
                path,
                preset,
                draw_size,
                scale_milli,
            } => (path, Some((preset, draw_size, scale_milli))),
        };
        let hash = ghost_hash(
            &path,
            shadow
                .as_ref()
                .map(|(preset, size, scale)| (preset.as_str(), *size, *scale)),
        );
        if is_sprite {
            self.access_seq += 1;
        }
        let looping = self
            .ghosts
            .iter()
            .any(|(ghost, evicted)| *ghost == hash && self.access_seq - evicted <= GHOST_WINDOW);
        let protected = looping && weight <= self.protected_budget();
        self.clock += 1;
        let node = Node {
            image,
            prefetched: false,
            protected,
            used: self.clock,
        };
        let used = node.used;
        if let Some(slot) = self.slots.get(&path) {
            let replaced = match &shadow {
                None => slot.sprite.as_ref().map(|node| node.used),
                Some((preset, size, scale)) => slot
                    .find_shadow(preset, *size, *scale)
                    .map(|index| slot.shadows[index].node.used),
            };
            if let Some(replaced) = replaced {
                self.remove_where(&path, |node| node.used == replaced);
            }
        }
        let fresh = !self.slots.contains_key(&path);
        if fresh {
            self.heap += path.capacity();
        }
        let slot = self.slots.entry(path).or_default();
        let before = slot.heap_bytes();
        match shadow {
            None => slot.sprite = Some(node),
            Some((preset, draw_size, scale_milli)) => {
                slot.shadows.reserve_exact(1);
                slot.shadows.push(ShadowNode {
                    preset,
                    draw_size,
                    scale_milli,
                    node,
                });
            }
        }
        self.heap = self.heap + slot.heap_bytes() - before;
        if protected {
            self.protected_bytes += weight;
            self.demote();
        }
        while self.bytes() > self.budget {
            // The new entry goes only when nothing else is left.
            let Some((path, victim)) = self.victim(used).or_else(|| self.victim(0)) else {
                self.slots.shrink_to_fit();
                self.ghosts = Vec::new();
                self.next_ghost = 0;
                break;
            };
            self.evict(&path, victim);
        }
        self.slots
            .values()
            .flat_map(Slot::nodes)
            .any(|node| node.used == used)
    }
    /// Replace the prefetch window with up to eight distinct pose-ahead paths.
    ///
    /// Already cached entries are reused; failed loads are omitted.
    pub fn prefetch(&mut self, paths: &[PathBuf], mut load: impl FnMut(&Path) -> Option<Sprite>) {
        let mut window = Vec::new();
        for path in paths {
            if !window.contains(path) {
                window.push(path.clone());
                if window.len() == PREFETCH_LIMIT {
                    break;
                }
            }
        }
        let stale: Vec<PathBuf> = self
            .slots
            .iter()
            .filter(|(path, slot)| {
                !window.contains(path) && slot.nodes().any(|node| node.prefetched)
            })
            .map(|(path, _)| path.clone())
            .collect();
        for path in stale {
            self.remove_where(&path, |node| node.prefetched);
        }
        for path in window {
            if self.peek_sprite(&path).is_none()
                && let Some(sprite) = load(&path)
            {
                self.insert(CacheKey::Sprite(path.clone()), CachedImage::Sprite(sprite));
            }
            if let Some(node) = self.slots.get_mut(&path).and_then(|s| s.sprite.as_mut()) {
                node.prefetched = true;
            }
        }
    }
}

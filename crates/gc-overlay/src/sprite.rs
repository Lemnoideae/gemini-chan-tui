//! Premultiplied sprite pixels, sparse row spans, and a shared byte-budget cache.

use std::collections::VecDeque;
use std::mem::size_of;
use std::path::{Path, PathBuf};

use gc_frames::decode::{DecodeError, DecodedFrame, load_png};

/// Shared sprite and shadow allocation budget (M1).
pub const CACHE_BUDGET: usize = 16 * 1024 * 1024;
/// Maximum number of frames in a prefetch window (M2).
pub const PREFETCH_LIMIT: usize = 8;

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

#[derive(Debug)]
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
        let mut result = Self {
            width: frame.width,
            height: frame.height,
            bounds: None,
            spans: Vec::with_capacity(
                frame
                    .rgba
                    .chunks_exact(width.max(1) * 4)
                    .map(|row| {
                        let mut runs = 0;
                        let mut inside = false;
                        for pixel in row.as_chunks::<4>().0 {
                            runs += usize::from(!inside && pixel[3] != 0);
                            inside = pixel[3] != 0;
                        }
                        runs
                    })
                    .sum(),
            ),
            // Exact sizes: growth would leave freed blocks behind for every frame.
            pixels: Vec::with_capacity(
                frame
                    .rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|pixel| pixel[3] != 0)
                    .count()
                    * 4,
            ),
        };
        let mut min_x = frame.width;
        let mut min_y = frame.height;
        let mut max_x = 0;
        let mut max_y = 0;
        for y in 0..height {
            let mut x = 0;
            while x < width {
                if frame.rgba[(y * width + x) * 4 + 3] == 0 {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < width && frame.rgba[(y * width + x) * 4 + 3] != 0 {
                    x += 1;
                }
                let offset = result.pixels.len();
                result
                    .pixels
                    .extend_from_slice(&frame.rgba[(y * width + start) * 4..(y * width + x) * 4]);
                premultiply(&mut result.pixels[offset..], PixelOrder::Rgba);
                let sx = u32::try_from(start).ok()?;
                let end = u32::try_from(x).ok()?;
                let sy = u32::try_from(y).ok()?;
                let span = Span {
                    x: u16::try_from(start).ok()?,
                    y: u16::try_from(y).ok()?,
                    len: u16::try_from(x - start).ok()?,
                    offset: u32::try_from(offset).ok()?,
                };
                min_x = min_x.min(sx);
                min_y = min_y.min(sy);
                max_x = max_x.max(end);
                max_y = max_y.max(sy + 1);
                result.spans.push(span);
            }
        }
        if !result.spans.is_empty() {
            result.bounds = Some((min_x, min_y, max_x - min_x, max_y - min_y));
        }
        Some(result)
    }

    /// Decode a PNG from disk and construct sparse spans.
    ///
    /// # Errors
    /// Returns an error when the file cannot be decoded or its dimensions are inconsistent.
    pub fn load(path: &Path) -> Result<Self, DecodeError> {
        Self::from_frame(&load_png(path)?)
            .ok_or(DecodeError::Unsupported("inconsistent frame dimensions"))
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

    fn heap_bytes(&self) -> usize {
        self.spans.capacity() * size_of::<Span>() + self.pixels.capacity()
    }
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
#[derive(Clone, Debug, PartialEq, Eq)]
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

#[derive(Debug)]
struct Entry {
    key: CacheKey,
    image: CachedImage,
    prefetched: bool,
}
impl Entry {
    fn heap_bytes(&self) -> usize {
        self.key.heap_bytes() + self.image.heap_bytes()
    }
}

/// A least-recently-used cache whose accounted heap allocations stay within M1.
#[derive(Debug)]
pub struct RenderCache {
    entries: VecDeque<Entry>,
    heap: usize,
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
            entries: VecDeque::new(),
            heap: 0,
            budget: budget.min(CACHE_BUDGET),
        }
    }
    /// Account allocated entry storage, path allocations, spans, pixels and shadow maps.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.entries.capacity() * size_of::<Entry>() + self.heap
    }
    /// Number of currently resident prefetched frames.
    #[must_use]
    pub fn prefetched(&self) -> usize {
        self.entries.iter().filter(|entry| entry.prefetched).count()
    }
    /// Get and mark a cache entry as most recently used.
    pub fn get(&mut self, key: &CacheKey) -> Option<&CachedImage> {
        let index = self.entries.iter().position(|entry| &entry.key == key)?;
        let entry = self.entries.remove(index)?;
        self.entries.push_back(entry);
        self.entries.back().map(|entry| &entry.image)
    }
    /// Insert an entry, evicting least-recently-used entries. Oversized or mismatched values are rejected.
    pub fn insert(&mut self, key: CacheKey, image: CachedImage) -> bool {
        if !matches!(
            (&key, &image),
            (CacheKey::Sprite(_), CachedImage::Sprite(_))
                | (CacheKey::Shadow { .. }, CachedImage::Shadow { .. })
        ) {
            return false;
        }
        let entry = Entry {
            key,
            image,
            prefetched: false,
        };
        let weight = entry.heap_bytes();
        if weight.saturating_add(size_of::<Entry>()) > self.budget {
            return false;
        }
        if let Some(index) = self.entries.iter().position(|old| old.key == entry.key)
            && let Some(old) = self.entries.remove(index)
        {
            self.heap -= old.heap_bytes();
        }
        self.heap += weight;
        self.entries.push_back(entry);
        while self.bytes() > self.budget {
            if let Some(old) = self.entries.pop_front() {
                self.heap -= old.heap_bytes();
            } else {
                self.entries.shrink_to_fit();
                break;
            }
        }
        self.entries
            .back()
            .is_some_and(|entry| entry.heap_bytes() == weight)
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
        self.entries.retain(|entry| {
            let keep = !entry.prefetched
                || matches!(&entry.key, CacheKey::Sprite(path) if window.contains(path));
            if !keep {
                self.heap -= entry.heap_bytes();
            }
            keep
        });
        for path in window {
            let key = CacheKey::Sprite(path.clone());
            if !self.entries.iter().any(|entry| entry.key == key)
                && let Some(sprite) = load(&path)
            {
                self.insert(key.clone(), CachedImage::Sprite(sprite));
            }
            if let Some(entry) = self.entries.iter_mut().find(|entry| entry.key == key) {
                entry.prefetched = true;
            }
        }
    }
}

//! Sprite and shared-cache regression tests.

use std::path::PathBuf;

use gc_frames::decode::DecodedFrame;
use gc_overlay::sprite::{
    CACHE_BUDGET, CacheKey, CachedImage, DISK_CACHE_BUDGET, DiskSpriteCache, HQ_SPRITE_DIR,
    PREFETCH_LIMIT, PixelOrder, RenderCache, STANDARD_SPRITE_DIR, Sprite, premultiply,
    sprite_dimensions,
};

#[test]
fn spans_round_trip_and_channel_orders() {
    let frame = DecodedFrame {
        width: 3,
        height: 2,
        rgba: vec![
            9, 8, 7, 0, 200, 100, 50, 128, 10, 20, 30, 255, 1, 2, 3, 0, 4, 5, 6, 0, 3, 2, 1, 0,
        ],
    };
    let Some(sprite) = Sprite::from_frame(&frame) else {
        panic!("valid frame")
    };
    assert_eq!(sprite.bounds(), Some((1, 0, 2, 1)));
    let mut direct = frame.rgba.clone();
    premultiply(&mut direct, PixelOrder::Rgba);
    assert_eq!(sprite.pixels(PixelOrder::Rgba), direct);
    assert_eq!(&direct[4..8], &[100, 50, 25, 128]);
    let mut bgra = frame.rgba;
    premultiply(&mut bgra, PixelOrder::Bgra);
    assert_eq!(sprite.pixels(PixelOrder::Bgra), bgra);
    assert_eq!(&bgra[4..8], &[25, 50, 100, 128]);
}

#[test]
fn dimensions_follow_python_rounding() {
    assert_eq!(sprite_dimensions(5.0, 1, 2, None), (2.0, 5.0));
    assert_eq!(
        sprite_dimensions(100.0, 1000, 100, Some(200.0)),
        (200.0, 20.0)
    );
    assert_eq!(sprite_dimensions(7.9, 0, 1, None), (7.0, 7.0));
}

#[test]
fn cache_budget_and_prefetch_hold_across_skin_switches() {
    let mut cache = RenderCache::new();
    for skin in 0..4 {
        let paths: Vec<_> = (0..20)
            .map(|n| PathBuf::from(format!("skin-{skin}/{n}.png")))
            .collect();
        cache.prefetch(&paths, |path| {
            let mut bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut bytes, 512, 512);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                let mut writer = encoder.write_header().ok()?;
                let color = path
                    .as_os_str()
                    .as_encoded_bytes()
                    .iter()
                    .fold(0_u8, |sum, byte| sum.wrapping_add(*byte));
                writer.write_image_data(&vec![color; 512 * 512 * 4]).ok()?;
            }
            Sprite::from_frame(&gc_frames::decode::decode_png(&bytes).ok()?)
        });
        assert!(cache.bytes() <= CACHE_BUDGET);
        assert_eq!(cache.prefetched(), PREFETCH_LIMIT);
        for n in 0..5 {
            cache.insert(
                CacheKey::Shadow {
                    path: PathBuf::from(format!("shadow-{skin}-{n}")),
                    preset: "medium".into(),
                    draw_size: (512, 512),
                    scale_milli: (1000, 1000),
                },
                CachedImage::Shadow {
                    width: 2048,
                    height: 2048,
                    alpha: vec![0; 2048 * 2048],
                },
            );
            assert!(cache.bytes() <= CACHE_BUDGET);
        }
    }
}

#[test]
fn typed_keys_and_lru_do_not_collide() {
    let mut cache = RenderCache::new();
    let path = PathBuf::from("frame.png");
    let frame = DecodedFrame {
        width: 1,
        height: 1,
        rgba: vec![10, 20, 30, 255],
    };
    let Some(sprite) = Sprite::from_frame(&frame) else {
        panic!("sprite")
    };
    let sprite_key = CacheKey::Sprite(path.clone());
    let shadow_key = CacheKey::Shadow {
        path,
        preset: "soft".into(),
        draw_size: (1, 1),
        scale_milli: (1000, 1000),
    };
    assert!(cache.insert(sprite_key.clone(), CachedImage::Sprite(sprite)));
    assert!(cache.insert(
        shadow_key.clone(),
        CachedImage::Shadow {
            width: 1,
            height: 1,
            alpha: vec![77]
        }
    ));
    assert!(matches!(
        cache.get(&sprite_key),
        Some(CachedImage::Sprite(_))
    ));
    assert!(
        matches!(cache.get(&shadow_key), Some(CachedImage::Shadow { alpha, .. }) if alpha == &[77])
    );
    let before = cache.bytes();
    assert!(!cache.insert(
        shadow_key.clone(),
        CachedImage::Shadow {
            width: 1,
            height: 1,
            alpha: vec![0; CACHE_BUDGET + 1]
        }
    ));
    assert_eq!(cache.bytes(), before);
    assert!(cache.get(&sprite_key).is_some());
    assert!(cache.get(&shadow_key).is_some());
}

#[test]
fn lru_access_changes_eviction_order() {
    let mut cache = RenderCache::new();
    let key = |name: &str| CacheKey::Shadow {
        path: name.into(),
        preset: "soft".into(),
        draw_size: (1, 1),
        scale_milli: (1000, 1000),
    };
    let shadow = || CachedImage::Shadow {
        width: 1,
        height: 1,
        alpha: vec![0; 7 * 1024 * 1024],
    };
    assert!(cache.insert(key("a"), shadow()));
    assert!(cache.insert(key("b"), shadow()));
    assert!(cache.get(&key("a")).is_some());
    assert!(cache.insert(key("c"), shadow()));
    assert!(cache.get(&key("b")).is_none());
    assert!(cache.get(&key("a")).is_some());
    assert!(cache.get(&key("c")).is_some());
    assert!(cache.bytes() <= CACHE_BUDGET);
}

#[test]
fn a_whole_idle_clip_stays_resident() -> Result<(), Box<dyn std::error::Error>> {
    // 120 frames of 392x252 with a fifth of the pixels opaque, like the bundled idle clip.
    let mut rgba = vec![0_u8; 392 * 252 * 4];
    for row in rgba.as_chunks_mut::<{ 392 * 4 }>().0 {
        for pixel in row.as_chunks_mut::<4>().0.iter_mut().skip(150).take(82) {
            pixel.fill(255);
        }
    }
    let frame = DecodedFrame {
        width: 392,
        height: 252,
        rgba,
    };
    let mut cache = RenderCache::with_budget(gc_overlay::app::APP_CACHE_BUDGET);
    let key = |index: u8| CacheKey::Sprite(format!("/frames/idle/{index:03}.png").into());
    for index in 0..120 {
        let sprite = Sprite::from_frame(&frame).ok_or("sprite")?;
        assert!(cache.insert(key(index), CachedImage::Sprite(sprite)));
    }
    assert!(cache.get(&key(0)).is_some(), "{} bytes", cache.bytes());
    Ok(())
}

#[test]
fn write_pixels_clears_and_fills_in_both_orders() -> Result<(), Box<dyn std::error::Error>> {
    let frame = DecodedFrame {
        width: 2,
        height: 1,
        rgba: vec![10, 20, 30, 255, 0, 0, 0, 0],
    };
    let sprite = Sprite::from_frame(&frame).ok_or("sprite")?;
    let mut canvas = [9_u8; 12];
    assert!(sprite.write_pixels(&mut canvas, PixelOrder::Rgba));
    assert_eq!(canvas, [10, 20, 30, 255, 0, 0, 0, 0, 9, 9, 9, 9]);
    assert!(sprite.write_pixels(&mut canvas, PixelOrder::Bgra));
    assert_eq!(canvas[..8], [30, 20, 10, 255, 0, 0, 0, 0]);
    assert_eq!(sprite.pixels(PixelOrder::Bgra), canvas[..8]);
    assert!(!sprite.write_pixels(&mut canvas[..7], PixelOrder::Rgba));
    Ok(())
}

#[test]
fn a_cache_budget_never_exceeds_m1() {
    let alpha = |length| CachedImage::Shadow {
        width: 1,
        height: 1,
        alpha: vec![0; length],
    };
    let key = CacheKey::Sprite("/unused".into());
    let shadow = CacheKey::Shadow {
        path: "/frame".into(),
        preset: "soft".to_owned(),
        draw_size: (1, 1),
        scale_milli: (1, 1),
    };
    assert!(!RenderCache::with_budget(1024).insert(shadow.clone(), alpha(2048)));
    assert!(!RenderCache::with_budget(usize::MAX).insert(shadow, alpha(CACHE_BUDGET)));
    assert!(RenderCache::with_budget(0).get(&key).is_none());
}

fn encode(
    color: png::ColorType,
    width: u32,
    height: u32,
    palette: Option<(Vec<u8>, Vec<u8>)>,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let channels = match color {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Grayscale | png::ColorType::Indexed => 1,
    };
    let data: Vec<u8> = (0..width * height * channels)
        .map(|i| {
            // Gaps of zeros make several runs and empty rows.
            if (i / 7) % 3 == 0 || (i / (width * channels)) % 5 == 2 {
                0
            } else {
                u8::try_from(i.wrapping_mul(37) % 251).unwrap_or(0)
            }
        })
        .collect();
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        if let Some((palette, trns)) = palette {
            encoder.set_palette(palette);
            encoder.set_trns(trns);
        }
        encoder.write_header()?.write_image_data(&data)?;
    }
    Ok(bytes)
}

fn assert_same_sprite(a: &Sprite, b: &Sprite, what: &str) {
    assert_eq!(a.dimensions(), b.dimensions(), "{what}");
    assert_eq!(a.bounds(), b.bounds(), "{what}");
    assert_eq!(
        a.pixels(PixelOrder::Rgba),
        b.pixels(PixelOrder::Rgba),
        "{what}"
    );
}

#[test]
fn streaming_load_matches_the_full_frame_decode() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("frame.png");
    let palette: Vec<u8> = (0..=255).flat_map(|i: u8| [i, 255 - i, i / 2]).collect();
    // A short `tRNS` leaves the rest opaque.
    let trns: Vec<u8> = (0..100).collect();
    for (color, table) in [
        (png::ColorType::Rgba, None),
        (png::ColorType::Rgb, None),
        (png::ColorType::Grayscale, None),
        (png::ColorType::GrayscaleAlpha, None),
        (png::ColorType::Indexed, Some((palette, trns))),
    ] {
        std::fs::write(&path, encode(color, 61, 23, table)?)?;
        let full = Sprite::from_frame(&gc_frames::decode::load_png(&path)?).ok_or("sprite")?;
        assert_same_sprite(&Sprite::load(&path)?, &full, &format!("{color:?}"));
    }
    std::fs::write(&path, b"not a png")?;
    assert!(Sprite::load(&path).is_err());
    Ok(())
}

fn shadow_key(name: &str) -> CacheKey {
    CacheKey::Shadow {
        path: name.into(),
        preset: "10/4".into(),
        draw_size: (8, 8),
        scale_milli: (1000, 1000),
    }
}

fn map(length: usize) -> CachedImage {
    CachedImage::Shadow {
        width: 1,
        height: 1,
        alpha: vec![1; length],
    }
}

#[test]
fn a_single_pass_scan_does_not_evict_the_protected_set() {
    let mut cache = RenderCache::with_budget(1024 * 1024);
    let working: Vec<_> = (0..8).map(|i| shadow_key(&format!("idle-{i}"))).collect();
    for key in &working {
        assert!(cache.insert(key.clone(), map(64 * 1024)));
    }
    for key in &working {
        assert!(cache.get(key).is_some());
    }
    for i in 0..100 {
        assert!(cache.insert(shadow_key(&format!("once-{i}")), map(64 * 1024)));
        assert!(cache.bytes() <= 1024 * 1024);
    }
    assert!(working.iter().all(|key| cache.get(key).is_some()));
    assert!(cache.get(&shadow_key("once-0")).is_none());
}

#[test]
fn a_returning_loop_is_admitted_past_a_stale_protected_set() {
    let mut cache = RenderCache::with_budget(1024 * 1024);
    for i in 0..14 {
        cache.insert(shadow_key(&format!("old-{i}")), map(64 * 1024));
    }
    for i in 0..14 {
        cache.get(&shadow_key(&format!("old-{i}")));
    }
    // A longer loop than the probationary share: its second round is protected.
    let loop_keys: Vec<_> = (0..10).map(|i| shadow_key(&format!("new-{i}"))).collect();
    for _ in 0..3 {
        for key in &loop_keys {
            if cache.get(key).is_none() {
                cache.insert(key.clone(), map(64 * 1024));
            }
        }
    }
    assert!(loop_keys.iter().all(|key| cache.get(key).is_some()));
}

#[test]
fn keyless_lookups_behave_like_keyed_ones() -> Result<(), Box<dyn std::error::Error>> {
    let preset = gc_overlay::shadow::preset("medium").ok_or("preset")?;
    let frame = DecodedFrame {
        width: 1,
        height: 1,
        rgba: vec![1, 2, 3, 255],
    };
    let survivors = |keyless: bool| -> Result<Vec<bool>, Box<dyn std::error::Error>> {
        let mut cache = RenderCache::with_budget(1024 * 1024);
        let path = PathBuf::from("frame.png");
        let sprite = Sprite::from_frame(&frame).ok_or("sprite")?;
        cache.insert(CacheKey::Sprite(path.clone()), CachedImage::Sprite(sprite));
        cache.insert(shadow_key("frame.png"), map(600 * 1024));
        cache.insert(shadow_key("other"), map(300 * 1024));
        if keyless {
            assert!(cache.get_sprite(&path).is_some());
            assert!(
                cache
                    .get_shadow(&path, preset, [8, 8], (1000, 1000))
                    .is_some()
            );
            assert!(
                cache
                    .get_shadow(&path, preset, [8, 9], (1000, 1000))
                    .is_none()
            );
        } else {
            assert!(cache.get(&CacheKey::Sprite(path.clone())).is_some());
            assert!(cache.get(&shadow_key("frame.png")).is_some());
        }
        cache.insert(shadow_key("third"), map(300 * 1024));
        Ok(["frame.png", "other", "third"]
            .map(|name| cache.get(&shadow_key(name)).is_some())
            .to_vec())
    };
    assert_eq!(survivors(true)?, survivors(false)?);
    assert_eq!(survivors(true)?, [true, false, true]);
    Ok(())
}

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// A source directory with one frame, and the cache over it.
fn disk_fixture()
-> Result<(tempfile::TempDir, PathBuf, PathBuf, DiskSpriteCache), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("frames");
    std::fs::create_dir_all(source.join("idle"))?;
    let png = source.join("idle/000.png");
    std::fs::write(&png, encode(png::ColorType::Rgba, 61, 23, None)?)?;
    let cache = DiskSpriteCache::from_frame_cache_dir(&source).ok_or("cache")?;
    let entry = dir.path().join("overlay-sprites-v1/idle/000.gcspr");
    Ok((dir, png, entry, cache))
}

#[test]
fn each_frame_quality_has_its_own_disk_cache() -> TestResult {
    let dir = tempfile::tempdir()?;
    let mut caches = Vec::new();
    for (frames, name) in [
        ("frames", STANDARD_SPRITE_DIR),
        ("frames-hq", HQ_SPRITE_DIR),
    ] {
        let source = dir.path().join(frames);
        std::fs::create_dir_all(source.join("idle"))?;
        let png = source.join("idle/000.png");
        std::fs::write(&png, encode(png::ColorType::Rgba, 61, 23, None)?)?;
        let cache = DiskSpriteCache::from_frame_cache_dir_named(&source, name).ok_or("cache")?;
        assert_eq!(cache.budget(), DISK_CACHE_BUDGET);
        cache.load(&png)?;
        caches.push((source, cache, dir.path().join(name).join("idle/000.gcspr")));
    }
    assert_eq!(STANDARD_SPRITE_DIR, "overlay-sprites-v1");
    assert_eq!(HQ_SPRITE_DIR, "overlay-sprites-hq-v1");
    let [
        (standard_source, standard, standard_entry),
        (_, hq, hq_entry),
    ] = <[_; 2]>::try_from(caches).map_err(|_| "two caches")?;
    assert!(standard_entry.is_file() && hq_entry.is_file());
    // The unnamed constructor is the standard cache.
    let default = DiskSpriteCache::from_frame_cache_dir(&standard_source).ok_or("cache")?;
    default.load(&standard_source.join("idle/000.png"))?;
    assert!(standard_entry.is_file());
    // Pruning orphans of one quality leaves the other untouched.
    std::fs::remove_dir_all(&standard_source)?;
    std::fs::create_dir_all(&standard_source)?;
    standard.prune()?;
    assert!(!standard_entry.exists());
    assert!(hq_entry.is_file());
    hq.prune()?;
    assert!(hq_entry.is_file());
    Ok(())
}

#[test]
fn disk_cache_round_trips_and_is_reused() -> TestResult {
    let (_dir, png, entry, cache) = disk_fixture()?;
    let direct = Sprite::load(&png)?;
    assert_same_sprite(&cache.load(&png)?, &direct, "miss");
    let written = (
        std::fs::read(&entry)?,
        std::fs::metadata(&entry)?.modified()?,
    );
    assert_eq!(&written.0[..8], b"GCSPR01\0");
    assert_same_sprite(&cache.load(&png)?, &direct, "hit");
    assert_eq!(
        (
            std::fs::read(&entry)?,
            std::fs::metadata(&entry)?.modified()?
        ),
        written
    );
    // A hit really comes from the entry: a changed pixel shows through.
    let mut altered = written.0;
    *altered.last_mut().ok_or("empty")? ^= 0xff;
    std::fs::write(&entry, altered)?;
    assert_ne!(
        cache.load(&png)?.pixels(PixelOrder::Rgba),
        direct.pixels(PixelOrder::Rgba)
    );
    Ok(())
}

#[test]
fn disk_cache_follows_a_changed_source() -> TestResult {
    let (_dir, png, entry, cache) = disk_fixture()?;
    cache.load(&png)?;
    let first = std::fs::read(&entry)?;
    // Another length.
    std::fs::write(&png, encode(png::ColorType::Rgb, 40, 9, None)?)?;
    assert_same_sprite(&cache.load(&png)?, &Sprite::load(&png)?, "length");
    let second = std::fs::read(&entry)?;
    assert_ne!(first, second);
    // Only another modification time.
    let time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000);
    std::fs::File::options()
        .write(true)
        .open(&png)?
        .set_modified(time)?;
    cache.load(&png)?;
    assert_ne!(std::fs::read(&entry)?, second);
    Ok(())
}

#[test]
fn a_damaged_disk_entry_is_decoded_again_and_repaired() -> TestResult {
    let (_dir, png, entry, cache) = disk_fixture()?;
    let direct = Sprite::load(&png)?;
    cache.load(&png)?;
    let good = std::fs::read(&entry)?;
    // Magic, width, `has_bounds`, bounds, span count, pixel count, first span's
    // x, y, length and offset.
    let damage = [0, 31, 36, 37, 53, 57, 61, 63, 65, 67].map(|at| {
        let mut bytes = good.clone();
        bytes[at] = 0xff;
        bytes
    });
    let truncated = [
        good[..good.len() - 1].to_vec(),
        good[..20].to_vec(),
        Vec::new(),
    ];
    for (index, bytes) in damage.into_iter().chain(truncated).enumerate() {
        std::fs::write(&entry, &bytes)?;
        assert_same_sprite(&cache.load(&png)?, &direct, &format!("case {index}"));
        assert_eq!(std::fs::read(&entry)?, good, "case {index} not repaired");
    }
    Ok(())
}

#[test]
fn disk_cache_ignores_paths_outside_its_source() -> TestResult {
    let (dir, png, _entry, cache) = disk_fixture()?;
    let outside = dir.path().join("elsewhere.png");
    std::fs::copy(&png, &outside)?;
    for path in [outside, dir.path().join("frames/../elsewhere.png")] {
        assert_same_sprite(&cache.load(&path)?, &Sprite::load(&png)?, "outside");
    }
    assert!(!dir.path().join("overlay-sprites-v1").exists());
    Ok(())
}

#[test]
fn an_unwritable_disk_cache_still_loads() -> TestResult {
    let (dir, png, _entry, cache) = disk_fixture()?;
    std::fs::write(dir.path().join("overlay-sprites-v1"), b"in the way")?;
    for _ in 0..2 {
        assert_same_sprite(&cache.load(&png)?, &Sprite::load(&png)?, "blocked");
    }
    Ok(())
}

#[test]
fn disk_cache_evicts_oldest_entries_when_over_budget() -> TestResult {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("frames");
    let cache_dir = dir.path().join("overlay-sprites-v1");
    std::fs::create_dir_all(source.join("idle"))?;

    let mut pngs = Vec::new();
    let mut entries = Vec::new();
    for idx in 0..3 {
        let png = source.join(format!("idle/{idx:03}.png"));
        std::fs::write(&png, encode(png::ColorType::Rgba, 61, 23, None)?)?;
        pngs.push(png);
        entries.push(cache_dir.join(format!("idle/{idx:03}.gcspr")));
    }

    // Measure one `.gcspr` entry size first with the default 512 MiB budget.
    let probe = DiskSpriteCache::new(source.clone(), cache_dir.clone());
    assert_eq!(probe.budget(), DISK_CACHE_BUDGET);
    probe.load(&pngs[0])?;
    let single_size = std::fs::metadata(&entries[0])?.len();
    assert!(single_size > 0);
    std::fs::remove_dir_all(&cache_dir)?;

    // Allow at most 2 entries on disk (`2 * single_size`).
    let cache = DiskSpriteCache::with_budget(source, cache_dir, single_size * 2);
    let base = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(10_000);
    for (idx, (png, entry)) in pngs.iter().zip(&entries).enumerate() {
        cache.load(png)?;
        let mtime = base + std::time::Duration::from_secs(u64::try_from(idx)? * 100);
        std::fs::File::options()
            .write(true)
            .open(entry)?
            .set_modified(mtime)?;
    }

    // Oldest entry (`000.gcspr`) must have been evicted while the newest two remain.
    assert!(!entries[0].exists());
    assert!(entries[1].exists());
    assert!(entries[2].exists());
    Ok(())
}

#[test]
fn disk_cache_prune_removes_orphans_and_empty_dirs() -> TestResult {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("frames");
    let cache_dir = dir.path().join("overlay-sprites-v1");
    std::fs::create_dir_all(source.join("idle"))?;
    let png = source.join("idle/000.png");
    std::fs::write(&png, encode(png::ColorType::Rgba, 61, 23, None)?)?;

    let cache = DiskSpriteCache::new(source, cache_dir.clone());
    cache.load(&png)?;
    let live_entry = cache_dir.join("idle/000.gcspr");
    assert!(live_entry.exists());

    // Add an orphaned cache file in an unused action directory plus a staging temp file.
    let orphan_dir = cache_dir.join("removed_action");
    std::fs::create_dir_all(&orphan_dir)?;
    let orphan_entry = orphan_dir.join("000.gcspr");
    std::fs::write(&orphan_entry, b"orphan-gcspr-bytes")?;
    let temp_staging = cache_dir.join("idle/000.gcspr.tmp.99999");
    std::fs::write(&temp_staging, b"staging")?;

    let freed = cache.prune()?;
    assert_eq!(freed, u64::try_from(b"orphan-gcspr-bytes".len())?);
    assert!(!orphan_entry.exists());
    assert!(!orphan_dir.exists());
    assert!(live_entry.exists());
    assert!(temp_staging.exists());
    assert!(cache_dir.exists());
    Ok(())
}

#[test]
fn disk_cache_zero_budget_skips_storing() -> TestResult {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("frames");
    let cache_dir = dir.path().join("overlay-sprites-v1");
    std::fs::create_dir_all(source.join("idle"))?;
    let png = source.join("idle/000.png");
    std::fs::write(&png, encode(png::ColorType::Rgba, 61, 23, None)?)?;

    let cache = DiskSpriteCache::with_budget(source, cache_dir.clone(), 0);
    assert_same_sprite(&cache.load(&png)?, &Sprite::load(&png)?, "zero budget");
    assert!(!cache_dir.exists());
    Ok(())
}

/// Frame paths of both characters and a duet share names but never cache entries, and
/// switching between them stays within M1 and within the disk budget (M3).
#[test]
fn switching_characters_keeps_m1_and_prunes_within_the_disk_budget() -> TestResult {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("frames");
    let cache_dir = dir.path().join("overlay-sprites-v1");
    let sets = ["idle", "_characters/claude/idle", "_duets/highfive"];
    let mut pngs = Vec::new();
    for set in sets {
        std::fs::create_dir_all(source.join(set))?;
        for frame in 0..24 {
            let png = source.join(format!("{set}/{frame:03}.png"));
            std::fs::write(&png, encode(png::ColorType::Rgba, 392, 252, None)?)?;
            pngs.push(png);
        }
    }
    let probe = DiskSpriteCache::new(source.clone(), cache_dir.clone());
    probe.load(&pngs[0])?;
    let size = std::fs::metadata(cache_dir.join("idle/000.gcspr"))?.len();
    let budget = size * 30;
    let disk = DiskSpriteCache::with_budget(source.clone(), cache_dir.clone(), budget);
    let mut memory = RenderCache::new();
    for _round in 0..3 {
        for window in pngs.chunks(PREFETCH_LIMIT) {
            memory.prefetch(window, |path| disk.load(path).ok());
            assert!(memory.bytes() <= CACHE_BUDGET);
        }
    }
    for png in pngs.iter().rev().take(PREFETCH_LIMIT) {
        assert!(memory.peek_sprite(png).is_some());
    }
    disk.prune()?;
    let stored = |root: &std::path::Path| -> std::io::Result<u64> {
        let mut total = 0;
        for set in sets {
            let Ok(entries) = std::fs::read_dir(root.join(set)) else {
                continue;
            };
            for entry in entries {
                total += entry?.metadata()?.len();
            }
        }
        Ok(total)
    };
    assert!(stored(&cache_dir)? <= budget);
    // Frames that disappear from a character's namespace are orphans.
    std::fs::remove_dir_all(source.join("_characters"))?;
    disk.prune()?;
    assert!(!cache_dir.join("_characters").exists());
    assert_eq!(disk.budget(), budget);
    assert_eq!(probe.budget(), DISK_CACHE_BUDGET);
    Ok(())
}

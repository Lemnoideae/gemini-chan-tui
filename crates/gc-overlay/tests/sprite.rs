//! Sprite and shared-cache regression tests.

use std::path::PathBuf;

use gc_frames::decode::DecodedFrame;
use gc_overlay::sprite::{
    CACHE_BUDGET, CacheKey, CachedImage, PREFETCH_LIMIT, PixelOrder, RenderCache, Sprite,
    premultiply, sprite_dimensions,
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

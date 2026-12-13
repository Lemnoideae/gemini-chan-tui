//! Sprite and shared-cache regression tests.

use std::path::PathBuf;

use gc_frames::decode::DecodedFrame;
use gc_overlay::sprite::{
    CACHE_BUDGET, CachedImage, PREFETCH_LIMIT, PixelOrder, RenderCache, Sprite, premultiply,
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
                PathBuf::from(format!("shadow-{skin}-{n}")),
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

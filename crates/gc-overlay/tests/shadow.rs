//! Tests for presets and the bounded low-resolution blur.

use gc_frames::decode::DecodedFrame;
use gc_overlay::shadow::{
    Preset, ShadowMap, draw_circle_shadow, draw_rounded_shadow, layers, preset, sprite_shadow_pad,
};
use gc_overlay::sprite::{PixelOrder, Sprite};

#[test]
fn presets_match_python() {
    assert_eq!(preset("off"), None);
    let (Some(soft), Some(medium), Some(strong)) =
        (preset("soft"), preset("medium"), preset("strong"))
    else {
        panic!("presets")
    };
    assert!(soft.alpha < medium.alpha && medium.alpha < strong.alpha);
    assert_eq!(
        (soft.offset_y, soft.radius, soft.layers, soft.downscale),
        (3, 6, 4, 3)
    );
    assert_eq!(
        (
            medium.offset_y,
            medium.radius,
            medium.layers,
            medium.downscale
        ),
        (5, 10, 6, 4)
    );
    assert_eq!(
        (
            strong.offset_y,
            strong.radius,
            strong.layers,
            strong.downscale
        ),
        (7, 14, 8, 5)
    );
    assert_eq!(preset("unexpected"), Some(medium));
    assert_eq!(layers(soft).len(), 4);
    assert!((layers(soft)[0].grow + 2.1).abs() < 1e-12);
}

#[test]
fn blur_is_bounded_symmetric_and_downscaled() {
    let params = Preset {
        alpha: 0.4,
        offset_y: 0,
        radius: 0,
        layers: 1,
        downscale: 1,
    };
    let mut pixels = vec![0; 9 * 9 * 4];
    pixels[(4 * 9 + 4) * 4 + 3] = 255;
    let Some(map) = ShadowMap::build(&pixels, 9, 9, (0, 0), params) else {
        panic!("map")
    };
    assert_eq!((map.width, map.height), (9, 9));
    assert!(map.alpha.iter().any(|value| *value > 0));
    for y in 0..9 {
        for x in 0..9 {
            assert_eq!(map.alpha[y * 9 + x], map.alpha[(8 - y) * 9 + x]);
            assert_eq!(map.alpha[y * 9 + x], map.alpha[y * 9 + 8 - x]);
        }
    }
    let Some(down) = ShadowMap::build(
        &pixels,
        9,
        9,
        (3, 3),
        Preset {
            downscale: 3,
            ..params
        },
    ) else {
        panic!("map")
    };
    assert_eq!((down.width, down.height), (5, 5));
    assert!(ShadowMap::build(&pixels[..4], 9, 9, (0, 0), params).is_none());
    let Some(asymmetric) = ShadowMap::build(
        &pixels,
        9,
        9,
        (2, 5),
        Preset {
            downscale: 4,
            ..params
        },
    ) else {
        panic!("map")
    };
    assert_eq!((asymmetric.width, asymmetric.height), (4, 5));
    // Rounded-up dimensions must map the whole source evenly, not use fixed three-pixel bins.
    let full = vec![255; 8 * 8 * 4];
    let Some(nondivisible) = ShadowMap::build(
        &full,
        8,
        8,
        (0, 0),
        Preset {
            downscale: 3,
            ..params
        },
    ) else {
        panic!("map")
    };
    assert_eq!((nondivisible.width, nondivisible.height), (3, 3));
    for y in 0..3 {
        for x in 0..3 {
            assert_eq!(
                nondivisible.alpha[y * 3 + x],
                nondivisible.alpha[y * 3 + 2 - x]
            );
            assert_eq!(
                nondivisible.alpha[y * 3 + x],
                nondivisible.alpha[(2 - y) * 3 + x]
            );
        }
    }
}

#[test]
fn fractional_scale_padding_and_geometric_raster() {
    let Some(p) = preset("medium") else {
        panic!("preset")
    };
    let Some(padding) = sprite_shadow_pad(p, 1.5, 1.25) else {
        panic!("padding")
    };
    assert_eq!((padding.logical, padding.x, padding.y), (15, 23, 19));
    assert!(sprite_shadow_pad(p, 0.0, 1.0).is_none());
    let Some(mut empty) = tiny_skia::Pixmap::new(100, 100) else {
        panic!("pixmap")
    };
    let Some(rect) = tiny_skia::Rect::from_xywh(25.0, 25.0, 50.0, 40.0) else {
        panic!("rect")
    };
    draw_rounded_shadow(
        &mut empty,
        rect,
        10.0,
        None,
        tiny_skia::Transform::identity(),
    );
    draw_circle_shadow(
        &mut empty,
        (50.0, 50.0),
        20.0,
        None,
        tiny_skia::Transform::identity(),
    );
    assert!(empty.data().iter().all(|byte| *byte == 0));
    draw_rounded_shadow(
        &mut empty,
        rect,
        10.0,
        Some(p),
        tiny_skia::Transform::identity(),
    );
    assert!(
        empty
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] > 0)
    );
    let Some(mut circle) = tiny_skia::Pixmap::new(100, 100) else {
        panic!("pixmap")
    };
    draw_circle_shadow(
        &mut circle,
        (50.0, 50.0),
        20.0,
        Some(p),
        tiny_skia::Transform::identity(),
    );
    assert!(
        circle
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] > 0)
    );
    let mut totals = Vec::new();
    for name in ["soft", "medium", "strong"] {
        let Some(mut image) = tiny_skia::Pixmap::new(100, 100) else {
            panic!("pixmap")
        };
        draw_circle_shadow(
            &mut image,
            (50.0, 50.0),
            20.0,
            preset(name),
            tiny_skia::Transform::identity(),
        );
        totals.push(
            image
                .data()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|pixel| u64::from(pixel[3]))
                .sum::<u64>(),
        );
    }
    assert!(totals[0] < totals[1] && totals[1] < totals[2]);
}

fn scattered_sprite(width: u32, height: u32) -> Option<Sprite> {
    let mut state = 0x9e37_79b9_u32;
    let rgba = (0..width * height)
        .flat_map(|index| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let alpha = match (state >> 24) % 4 {
                0 => 0,
                1 => 255,
                _ => u8::try_from((state >> 8) % 256).unwrap_or(0),
            };
            // Runs and gaps, including fully transparent rows.
            let alpha = if (index / width) % 7 == 3 { 0 } else { alpha };
            [200, 100, 50, alpha]
        })
        .collect();
    Sprite::from_frame(&DecodedFrame {
        width,
        height,
        rgba,
    })
}

#[test]
fn a_map_from_sparse_rows_equals_the_full_image_map() -> Result<(), Box<dyn std::error::Error>> {
    for (width, height) in [(1, 1), (7, 3), (64, 40), (131, 97), (392, 252)] {
        let sprite = scattered_sprite(width, height).ok_or("sprite")?;
        let rgba = sprite.pixels(PixelOrder::Rgba);
        for name in ["soft", "medium", "strong"] {
            let params = preset(name).ok_or("preset")?;
            for pad in [(0, 0), (params.radius, params.radius + 3), (23, 19)] {
                let full = ShadowMap::build(&rgba, width, height, pad, params).ok_or("full")?;
                let sparse = ShadowMap::build_from_sprite(&sprite, pad, params).ok_or("sparse")?;
                assert_eq!(sparse, full, "{width}x{height} {name} {pad:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn sprite_shadows_darken_with_the_preset_at_any_scale() -> Result<(), Box<dyn std::error::Error>> {
    let sprite = Sprite::from_frame(&DecodedFrame {
        width: 80,
        height: 80,
        rgba: vec![255; 80 * 80 * 4],
    })
    .ok_or("sprite")?;
    for scale in [1.0, 1.5] {
        let mut totals = Vec::new();
        for name in ["soft", "medium", "strong"] {
            let params = preset(name).ok_or("preset")?;
            let pad = sprite_shadow_pad(params, scale, scale).ok_or("pad")?;
            let map = ShadowMap::build_from_sprite(&sprite, (pad.x, pad.y), params).ok_or("map")?;
            // Opacity applied as the compositor buffer is tinted, over source pixels.
            let total: f64 = map.alpha.iter().map(|a| f64::from(*a)).sum::<f64>()
                * params.alpha
                * f64::from(params.downscale * params.downscale);
            totals.push(total);
        }
        assert!(
            totals[0] < totals[1] && totals[1] < totals[2],
            "{scale}: {totals:?}"
        );
    }
    Ok(())
}

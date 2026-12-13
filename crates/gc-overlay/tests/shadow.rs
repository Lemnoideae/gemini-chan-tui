//! Tests for presets and the bounded low-resolution blur.

use gc_overlay::shadow::{Preset, ShadowMap, layers, preset};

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
    let Some(map) = ShadowMap::build(&pixels, 9, 9, 0, params) else {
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
        3,
        Preset {
            downscale: 3,
            ..params
        },
    ) else {
        panic!("map")
    };
    assert_eq!((down.width, down.height), (5, 5));
    assert!(ShadowMap::build(&pixels[..4], 9, 9, 0, params).is_none());
}

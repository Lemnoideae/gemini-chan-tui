//! Ring draw-key and offscreen rendering tests.

use gc_overlay::rings::{RingDrawKey, RingKind, RingRenderer, api_rows, ring_geometry};
use serde_json::json;

#[test]
fn keys_only_track_visible_ring_fields() {
    let mut snap = json!({"overlayConfig":{"anchor":"bottom-right","shadow":"medium","ctxReadout":"percent"},"context":{"available":true,"percent":37,"usedText":"37k","limitText":"100k"},"quota":{"selected":{"id":"pro","percent":42},"lowQuota":false,"pools":[{"id":"pro","percent":42,"countdown":"1h"}]},"labels":{"ctxCardTitle":"Context","quotaCardTitle":"Quota"},"frameIndex":1});
    let ctx = RingDrawKey::new(&snap, RingKind::Context, true, 1.0);
    let quota = RingDrawKey::new(&snap, RingKind::Quota, true, 1.0);
    snap["frameIndex"] = json!(20);
    snap["quota"]["selected"]["percent"] = json!(50);
    assert_eq!(ctx, RingDrawKey::new(&snap, RingKind::Context, true, 1.0));
    assert_ne!(quota, RingDrawKey::new(&snap, RingKind::Quota, true, 1.0));
    snap["context"]["usedText"] = json!("38k");
    assert_ne!(ctx, RingDrawKey::new(&snap, RingKind::Context, true, 1.0));
    assert_ne!(ctx, RingDrawKey::new(&snap, RingKind::Context, false, 1.0));
    assert_ne!(ctx, RingDrawKey::new(&snap, RingKind::Context, true, 1.5));
}

#[test]
fn all_reference_key_fields_invalidate_only_their_ring() -> Result<(), Box<dyn std::error::Error>> {
    let base = json!({"overlayConfig":{"anchor":"bottom-right","shadow":"medium","ctxReadout":"percent"},"context":{"available":true,"percent":37,"usedText":"37k","limitText":"100k","cacheHitPct":12,"modelName":"context model"},"quota":{"lowQuota":false,"selected":{"id":"pro","percent":42},"pools":[{"id":"pro","percent":42,"countdown":"1h"}]},"labels":{"ctxCardTitle":"Context","quotaCardTitle":"Quota","noData":"None","cacheHit":"Cache"},"modelName":"Model"});
    let ctx = RingDrawKey::new(&base, RingKind::Context, true, 1.0);
    let quota = RingDrawKey::new(&base, RingKind::Quota, true, 1.0);
    let cases = [
        ("/overlayConfig/anchor", json!("top-left"), true, true),
        ("/overlayConfig/shadow", json!("strong"), true, true),
        ("/overlayConfig/ctxReadout", json!("tokens"), true, false),
        ("/context/available", json!(false), true, false),
        ("/context/percent", json!(38), true, false),
        ("/context/usedText", json!("38k"), true, false),
        ("/context/limitText", json!("200k"), true, false),
        ("/context/cacheHitPct", json!(13), true, false),
        ("/context/modelName", json!("other"), true, false),
        ("/modelName", json!("other"), true, false),
        ("/labels/ctxCardTitle", json!("Context2"), true, false),
        ("/labels/cacheHit", json!("Cache2"), true, false),
        ("/labels/noData", json!("No data"), true, true),
        ("/labels/quotaCardTitle", json!("Quota2"), false, true),
        ("/quota/lowQuota", json!(true), false, true),
        ("/quota/selected/id", json!("other"), false, true),
        ("/quota/selected/percent", json!(43), false, true),
        ("/quota/pools/0/id", json!("other"), false, true),
        ("/quota/pools/0/percent", json!(43), false, true),
        ("/quota/pools/0/countdown", json!("2h"), false, true),
    ];
    for (pointer, value, ctx_changed, quota_changed) in cases {
        let mut modified = base.clone();
        *modified
            .pointer_mut(pointer)
            .ok_or("missing fixture field")? = value;
        assert_eq!(
            ctx != RingDrawKey::new(&modified, RingKind::Context, true, 1.0),
            ctx_changed,
            "{pointer}"
        );
        assert_eq!(
            quota != RingDrawKey::new(&modified, RingKind::Quota, true, 1.0),
            quota_changed,
            "{pointer}"
        );
    }
    Ok(())
}

#[test]
fn renders_badges_cards_and_deduplicates() -> Result<(), Box<dyn std::error::Error>> {
    let mut renderer = RingRenderer::new()?;
    let mut snap = json!({"overlayConfig":{"anchor":"top-left","shadow":"off","ctxReadout":"tokens"},"context":{"available":true,"percent":0,"usedText":"37k","limitText":"100k","cacheHitPct":12},"quota":{"selected":{"id":"pro","percent":37},"pools":[{"id":"pro","percent":37,"countdown":"1h"}]},"labels":{"ctxCardTitle":"Context","quotaCardTitle":"Quota","cacheHit":"Cache"},"modelName":"model"});
    let first = renderer
        .render(&snap, RingKind::Context, false, 1.0)
        .ok_or("pixmap")?;
    assert_eq!((first.width(), first.height()), (92, 92));
    assert!(first.data().iter().any(|v| *v > 0));
    assert_eq!(renderer.generation(), 1);
    assert!(
        renderer
            .render(&snap, RingKind::Context, false, 1.0)
            .is_some()
    );
    assert_eq!(renderer.generation(), 1);
    snap["context"]["percent"] = json!(100);
    assert!(
        renderer
            .render(&snap, RingKind::Context, false, 1.0)
            .is_some()
    );
    assert_eq!(renderer.generation(), 2);
    let card = renderer
        .render(&snap, RingKind::Context, true, 1.5)
        .ok_or("card")?;
    assert_eq!((card.width(), card.height()), (378, 390));
    assert!(renderer.render(&snap, RingKind::Quota, true, 1.0).is_some());
    Ok(())
}

#[test]
fn open_card_places_ring_on_requested_anchor() -> Result<(), Box<dyn std::error::Error>> {
    let mut renderer = RingRenderer::new()?;
    let mut snap =
        json!({"overlayConfig":{"shadow":"off"},"context":{"available":true,"percent":37}});
    for (anchor, x, y) in [
        ("top-left", 46, 46),
        ("top-right", 206, 46),
        ("bottom-left", 46, 214),
        ("bottom-right", 206, 214),
    ] {
        snap["overlayConfig"]["anchor"] = json!(anchor);
        let geometry = ring_geometry(&snap, RingKind::Context, true);
        assert_eq!((geometry.width, geometry.height), (252, 260));
        assert_eq!(
            (geometry.ring.0 + 38, geometry.ring.1 + 38),
            (i32::try_from(x)?, i32::try_from(y)?)
        );
        let card = geometry.card.ok_or("card geometry")?;
        assert_eq!(
            card,
            (
                10,
                if anchor.starts_with("bottom") {
                    10
                } else {
                    100
                },
                232,
                150
            )
        );
        let image = renderer
            .render(&snap, RingKind::Context, true, 1.0)
            .ok_or("card")?;
        let alpha = |px: usize, py: usize| image.data()[(py * 252 + px) * 4 + 3];
        assert_eq!(alpha(x, y), 255, "{anchor} ring center");
        assert_eq!(alpha(252 - x, y), 0, "{anchor} empty opposite side");
    }
    Ok(())
}

#[test]
fn quota_card_height_tracks_pool_rows() {
    for (count, card_height) in [(0, 100), (1, 100), (2, 136), (5, 262)] {
        let pools: Vec<_> = (0..count).map(|i| json!({"id":i})).collect();
        let snap = json!({"overlayConfig":{"anchor":"top-left"},"quota":{"pools":pools}});
        let geometry = ring_geometry(&snap, RingKind::Quota, true);
        assert_eq!(geometry.height, 110 + card_height);
        assert_eq!(geometry.card, Some((10, 100, 232, card_height)));
    }
}

#[test]
fn alternating_rings_keep_independent_draw_caches() -> Result<(), Box<dyn std::error::Error>> {
    let mut renderer = RingRenderer::new()?;
    let snap = json!({"overlayConfig":{"shadow":"off"},"context":{"available":true,"percent":37},"quota":{"selected":{"percent":42}}});
    for kind in [
        RingKind::Context,
        RingKind::Quota,
        RingKind::Context,
        RingKind::Quota,
    ] {
        assert!(renderer.render(&snap, kind, false, 1.0).is_some());
    }
    assert_eq!(renderer.generation(), 2);
    Ok(())
}

#[test]
fn progress_arc_sweeps_clockwise_and_clamps() -> Result<(), Box<dyn std::error::Error>> {
    let mut renderer = RingRenderer::new()?;
    let mut snap = json!({"overlayConfig":{"anchor":"top-left","shadow":"off"},"context":{"available":true,"percent":0}});
    let pixels = |image: &tiny_skia::Pixmap| -> ([u8; 4], [u8; 4]) {
        let data = image.data();
        let pixel = |x: usize, y: usize| -> [u8; 4] {
            let at = (y * 92 + x) * 4;
            [data[at], data[at + 1], data[at + 2], data[at + 3]]
        };
        (pixel(73, 46), pixel(46, 73))
    };
    let (right_zero, bottom_zero) = pixels(
        renderer
            .render(&snap, RingKind::Context, false, 1.0)
            .ok_or("zero")?,
    );
    snap["context"]["percent"] = json!(37);
    let (right_partial, bottom_partial) = pixels(
        renderer
            .render(&snap, RingKind::Context, false, 1.0)
            .ok_or("partial")?,
    );
    assert_ne!(right_zero, right_partial, "37% must cover the right side");
    assert_eq!(bottom_zero, bottom_partial, "37% must not reach the bottom");
    snap["context"]["percent"] = json!(100);
    let (right_full, bottom_full) = pixels(
        renderer
            .render(&snap, RingKind::Context, false, 1.0)
            .ok_or("full")?,
    );
    assert_eq!(right_partial, right_full);
    assert_ne!(bottom_zero, bottom_full);
    snap["context"]["percent"] = json!(500);
    let (_, bottom_clamped) = pixels(
        renderer
            .render(&snap, RingKind::Context, false, 1.0)
            .ok_or("clamped")?,
    );
    assert_eq!(bottom_full, bottom_clamped);
    Ok(())
}

/// The strongest pixel in a rectangle, as straight RGB of an opaque result.
fn contains_rgb(
    image: &tiny_skia::Pixmap,
    (x, y, w, h): (u32, u32, u32, u32),
    rgb: [u8; 3],
) -> bool {
    (y..y + h).any(|py| {
        (x..x + w).any(|px| {
            let at = ((py * image.width() + px) * 4) as usize;
            let pixel = &image.data()[at..at + 4];
            pixel[3] == 255 && pixel[..3].iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 6)
        })
    })
}

#[test]
fn quota_countdown_is_muted() -> Result<(), Box<dyn std::error::Error>> {
    let mut renderer = RingRenderer::new()?;
    let snap = json!({"overlayConfig":{"anchor":"top-left","shadow":"off"},
        "quota":{"selected":{"id":"other"},"pools":[{"id":"pro","percent":37,"countdown":"MMMMMMMM"}]}});
    let card = renderer
        .render(&snap, RingKind::Quota, true, 2.0)
        .ok_or("card")?;
    let geometry = ring_geometry(&snap, RingKind::Quota, true);
    let (x, y, _, _) = geometry.card.ok_or("card geometry")?;
    // First pool row: the countdown starts 57 px below the top of the card.
    let row = |top: i32| -> Result<(u32, u32, u32, u32), Box<dyn std::error::Error>> {
        Ok((
            u32::try_from((x + 12) * 2)?,
            u32::try_from((y + top) * 2)?,
            200,
            22,
        ))
    };
    assert!(contains_rgb(card, row(57)?, [179, 189, 204]));
    // The pool name above it uses the brighter text colour.
    assert!(contains_rgb(card, row(34)?, [230, 235, 242]));
    assert!(!contains_rgb(card, row(57)?, [230, 235, 242]));
    Ok(())
}

#[test]
fn nothing_is_painted_outside_the_ring() -> Result<(), Box<dyn std::error::Error>> {
    let mut renderer = RingRenderer::new()?;
    let snap = json!({"overlayConfig":{"anchor":"top-left","shadow":"off"},
        "context":{"available":true,"percent":37},"quota":{"selected":{"percent":90}}});
    for kind in [RingKind::Context, RingKind::Quota] {
        let image = renderer.render(&snap, kind, false, 1.0).ok_or("badge")?;
        for (index, pixel) in image.data().as_chunks::<4>().0.iter().enumerate() {
            let x = f64::from(u32::try_from(index)? % image.width()) + 0.5;
            let y = f64::from(u32::try_from(index)? / image.width()) + 0.5;
            // The badge is a disc of radius 31.5 around (46, 46).
            if (x - 46.0).hypot(y - 46.0) > 33.0 {
                assert_eq!(pixel[3], 0, "{kind:?} stray pixel at {x},{y}");
            }
        }
    }
    Ok(())
}

#[test]
fn ring_badge_and_card_shadows_darken_with_the_preset() -> Result<(), Box<dyn std::error::Error>> {
    let mut renderer = RingRenderer::new()?;
    let (mut badge, mut card) = (Vec::new(), Vec::new());
    for shadow in ["off", "soft", "medium", "strong"] {
        let snap = json!({"overlayConfig":{"anchor":"top-left","shadow":shadow},
            "context":{"available":true,"percent":37}});
        let alpha = |image: &tiny_skia::Pixmap, x: u32, y: u32| {
            u64::from(image.data()[((y * image.width() + x) * 4 + 3) as usize])
        };
        let image = renderer
            .render(&snap, RingKind::Context, false, 1.0)
            .ok_or("badge")?;
        // Just below the disc centred at (46, 46).
        badge.push(alpha(image, 46, 79) + alpha(image, 46, 81));
        let image = renderer
            .render(&snap, RingKind::Context, true, 1.0)
            .ok_or("card")?;
        // Just below the card, which spans y = 100..250.
        card.push(alpha(image, 120, 250) + alpha(image, 120, 252));
    }
    for totals in [badge, card] {
        assert_eq!(totals[0], 0, "{totals:?}");
        assert!(totals[1] < totals[2] && totals[2] < totals[3], "{totals:?}");
    }
    Ok(())
}

#[test]
fn a_released_ring_pixmap_is_painted_again() -> Result<(), Box<dyn std::error::Error>> {
    let mut renderer = RingRenderer::new()?;
    let snap = json!({"overlayConfig":{"shadow":"off"},"context":{"available":true,"percent":37}});
    let first = renderer
        .render(&snap, RingKind::Context, false, 1.0)
        .ok_or("first")?
        .clone();
    renderer.release_pixmaps();
    let again = renderer
        .render(&snap, RingKind::Context, false, 1.0)
        .ok_or("again")?;
    assert_eq!(again.data(), first.data());
    assert_eq!(renderer.generation(), 2);
    Ok(())
}

fn quota_snapshot(provider: &str, percent: u32, segments: u32) -> serde_json::Value {
    let meter = json!({"segments":segments,"expected":0.5,"pace":3,"status":"Today +3%"});
    let pool = json!({"id":format!("{provider}:weekly"),"provider":provider,"percent":percent,
        "countdown":"1d 2h","meter":meter});
    json!({"overlayConfig":{"anchor":"top-left","shadow":"off"},
        "quota":{"selected":pool,"pools":[pool]}})
}

#[test]
fn quota_key_tracks_provider_and_meter_of_pools_and_selection()
-> Result<(), Box<dyn std::error::Error>> {
    let base = quota_snapshot("gemini", 80, 7);
    let key = RingDrawKey::new(&base, RingKind::Quota, true, 1.0);
    for root in ["/quota/selected", "/quota/pools/0"] {
        for (field, value) in [
            ("/provider", json!("claude")),
            ("/meter/segments", json!(10)),
            ("/meter/expected", json!(0.25)),
            ("/meter/pace", json!(-3)),
            ("/meter/status", json!("Over −3%")),
        ] {
            let pointer = format!("{root}{field}");
            let mut changed = base.clone();
            *changed.pointer_mut(&pointer).ok_or("field")? = value;
            assert_ne!(
                key,
                RingDrawKey::new(&changed, RingKind::Quota, true, 1.0),
                "{pointer}"
            );
        }
    }
    Ok(())
}

#[test]
fn segmented_rings_render_and_cut_gaps() -> Result<(), Box<dyn std::error::Error>> {
    let mut renderer = RingRenderer::new()?;
    let continuous = renderer
        .render(
            &quota_snapshot("gemini", 100, 0),
            RingKind::Quota,
            false,
            2.0,
        )
        .ok_or("continuous")?
        .clone();
    for segments in [2, 7, 10, 11, 20] {
        let snap = quota_snapshot("gemini", 100, segments);
        for open in [false, true] {
            assert!(
                renderer.render(&snap, RingKind::Quota, open, 2.0).is_some(),
                "{segments}"
            );
        }
        let badge = renderer
            .render(&snap, RingKind::Quota, false, 2.0)
            .ok_or("badge")?;
        assert_ne!(badge.data(), continuous.data(), "{segments}");
    }
    Ok(())
}

#[test]
fn quota_arc_color_follows_provider_and_low_override() -> Result<(), Box<dyn std::error::Error>> {
    let mut renderer = RingRenderer::new()?;
    // A pixel on the arc at three o'clock of the badge centred at (46, 46).
    let mut arc = |provider: &str, percent: u32| -> Result<[u8; 3], Box<dyn std::error::Error>> {
        let image = renderer
            .render(
                &quota_snapshot(provider, percent, 0),
                RingKind::Quota,
                false,
                1.0,
            )
            .ok_or("badge")?;
        let at = (46 * 92 + 73) * 4;
        Ok([image.data()[at], image.data()[at + 1], image.data()[at + 2]])
    };
    let gemini = arc("gemini", 80)?;
    let claude = arc("claude", 80)?;
    assert_ne!(gemini, claude);
    assert!(claude[0] > claude[2], "warm orange {claude:?}");
    // 15% does not reach three o'clock, so compare the dot at twelve o'clock instead.
    let mut dot = |provider: &str| -> Result<[u8; 3], Box<dyn std::error::Error>> {
        let image = renderer
            .render(
                &quota_snapshot(provider, 19, 0),
                RingKind::Quota,
                false,
                1.0,
            )
            .ok_or("badge")?;
        let at = (19 * 92 + 46) * 4;
        Ok([image.data()[at], image.data()[at + 1], image.data()[at + 2]])
    };
    let low = dot("gemini")?;
    assert_eq!(low, dot("claude")?, "low quota ignores the provider");
    assert!(low[0] > 180 && low[2] < 140, "red {low:?}");
    Ok(())
}

fn api_snapshot(unpriced: u32) -> serde_json::Value {
    let estimate = |cost: f64| {
        json!({"costUsd":cost,"savingsUsd":0.45,"hitRate":0.8,"unpricedCalls":unpriced,
            "name":"Gemini · Weekly"})
    };
    let mut snap = quota_snapshot("gemini", 80, 0);
    snap["context"] = json!({"available":true,"percent":37,"usedText":"37k","limitText":"100k"});
    snap["apiValue"] = json!({"provider":"auto","period":"weekly",
        "conversation":estimate(1.23),"cycle":estimate(4.56)});
    snap
}

#[test]
fn api_estimate_changes_invalidate_the_ring_that_shows_them() {
    let base = api_snapshot(0);
    for (kind, shown, other) in [
        (RingKind::Context, "conversation", "cycle"),
        (RingKind::Quota, "cycle", "conversation"),
    ] {
        let key = RingDrawKey::new(&base, kind, true, 1.0);
        for field in ["provider", "period"] {
            let mut changed = base.clone();
            changed["apiValue"][field] = json!("other");
            assert_ne!(key, RingDrawKey::new(&changed, kind, true, 1.0), "{field}");
        }
        for field in ["costUsd", "savingsUsd", "hitRate", "unpricedCalls"] {
            let mut changed = base.clone();
            changed["apiValue"][shown][field] = json!(9);
            assert_ne!(key, RingDrawKey::new(&changed, kind, true, 1.0), "{field}");
            let mut hidden = base.clone();
            hidden["apiValue"][other][field] = json!(9);
            assert_eq!(key, RingDrawKey::new(&hidden, kind, true, 1.0), "{field}");
        }
    }
}

#[test]
fn api_estimate_rows_extend_the_cards_and_mark_unpriced_calls()
-> Result<(), Box<dyn std::error::Error>> {
    let mut renderer = RingRenderer::new()?;
    let priced = api_snapshot(0);
    let partly = api_snapshot(3);
    let rows = |snap, kind| api_rows(snap, kind).ok_or("rows");
    assert_eq!(
        rows(&priced, RingKind::Context)?,
        ["API $1.23", "Saved $0.45 · Cache hits 80%"]
    );
    let marked = rows(&partly, RingKind::Quota)?;
    assert_eq!(marked[0], "Gemini · Weekly · API $4.56");
    assert_eq!(marked[2], "+3 unpriced");
    let mut without = priced.clone();
    without["apiValue"] = json!({"provider":"auto","period":"weekly",
        "conversation":null,"cycle":null});
    for (kind, extra) in [(RingKind::Context, 12), (RingKind::Quota, 36)] {
        assert_eq!(api_rows(&without, kind), None);
        let tall = ring_geometry(&priced, kind, true);
        let short = ring_geometry(&without, kind, true);
        assert_eq!(tall.height, short.height + extra, "{kind:?}");
        let marked = ring_geometry(&partly, kind, true);
        assert_eq!(marked.height, tall.height + 16, "{kind:?}");
        let image = renderer.render(&partly, kind, true, 1.0).ok_or("card")?;
        assert_eq!(i32::try_from(image.height())?, marked.height);
    }
    Ok(())
}

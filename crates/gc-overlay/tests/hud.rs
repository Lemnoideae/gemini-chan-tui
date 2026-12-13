//! HUD caching, geometry, and offscreen raster tests.

use gc_overlay::hud::{HudDrawKey, HudRenderer};
use serde_json::json;

#[test]
fn draw_key_ignores_unrelated_snapshot_fields() {
    let mut snap = json!({"overlayConfig":{"size":220,"shadow":"soft","showCharacter":true,"showBubble":true},"bubble":{"text":"Hello","style":"love"},"toy":{"kind":"yarn"},"frameIndex":1});
    let key = HudDrawKey::new(&snap, 284, 330, 1.0);
    snap["frameIndex"] = json!(42);
    assert_eq!(key, HudDrawKey::new(&snap, 284, 330, 1.0));
    snap["bubble"]["style"] = json!("thought");
    assert_ne!(key, HudDrawKey::new(&snap, 284, 330, 1.0));
    assert_ne!(key, HudDrawKey::new(&snap, 284, 330, 1.5));
}

#[test]
fn caches_layouts_and_only_redraws_when_needed() -> Result<(), Box<dyn std::error::Error>> {
    let mut hud = HudRenderer::new()?;
    let mut snap = json!({"overlayConfig":{"size":220,"shadow":"off","showCharacter":true,"showBubble":true},"bubble":{"text":"Hello!","style":"love"},"toy":{"kind":"yarn"}});
    let image = hud.render(&snap, 284, 330, 1.0).ok_or("pixmap")?;
    assert_eq!((image.width(), image.height()), (284, 330));
    assert!(image.data().iter().any(|b| *b != 0));
    assert!(
        image
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
    );
    assert_eq!(hud.generation(), 1);
    let layouts = hud.layout_count();
    assert_eq!(layouts, 3);
    assert!(hud.render(&snap, 284, 330, 1.0).is_some());
    assert_eq!(hud.generation(), 1);
    assert_eq!(hud.layout_count(), layouts);
    snap["overlayConfig"]["shadow"] = json!("soft");
    assert!(hud.render(&snap, 284, 330, 1.0).is_some());
    assert_eq!(hud.generation(), 2);
    assert_eq!(hud.layout_count(), layouts);
    let boxes = hud.boxes().ok_or("boxes")?;
    assert_eq!(boxes.bubble, Some((8, 10, 268, 76)));
    assert_eq!(boxes.toy, Some((96, 308, 92, 16)));
    snap["overlayConfig"]["showCharacter"] = json!(false);
    let blank = hud.render(&snap, 284, 330, 1.0).ok_or("blank")?;
    assert!(blank.data().iter().all(|b| *b == 0));
    assert_eq!(hud.boxes().ok_or("boxes")?.bubble, None);
    Ok(())
}

#[test]
fn device_scale_changes_pixels_not_logical_hitboxes() -> Result<(), Box<dyn std::error::Error>> {
    let mut hud = HudRenderer::new()?;
    let snap = json!({"overlayConfig":{"size":220,"shadow":"off"},"bubble":{"text":"Hi","style":"thought"},"toy":{"kind":"ball"}});
    let normal = hud.render(&snap, 284, 330, 1.0).ok_or("normal")?;
    assert_eq!((normal.width(), normal.height()), (284, 330));
    let logical_boxes = hud.boxes().ok_or("boxes")?.clone();
    let scaled = hud.render(&snap, 284, 330, 1.5).ok_or("scaled")?;
    assert_eq!((scaled.width(), scaled.height()), (426, 495));
    assert!(scaled.data().iter().any(|channel| *channel != 0));
    assert_eq!(hud.boxes(), Some(&logical_boxes));
    Ok(())
}

#[test]
fn floating_json_size_matches_integer_geometry() -> Result<(), Box<dyn std::error::Error>> {
    let integer = json!({"overlayConfig":{"size":160,"shadow":"off"},"toy":{"kind":"ball"}});
    let mut float = integer.clone();
    float["overlayConfig"]["size"] = json!(160.0);
    assert_eq!(
        HudDrawKey::new(&integer, 284, 200, 1.0),
        HudDrawKey::new(&float, 284, 200, 1.0)
    );
    let mut hud = HudRenderer::new()?;
    let image = hud.render(&float, 284, 200, 1.0).ok_or("pixmap")?;
    assert_eq!((image.width(), image.height()), (284, 270));
    assert_eq!(hud.boxes().ok_or("boxes")?.toy, Some((96, 248, 92, 16)));
    Ok(())
}

#[test]
fn missing_glyph_does_not_cause_reshaping_on_unrelated_redraw()
-> Result<(), Box<dyn std::error::Error>> {
    let mut hud = HudRenderer::new()?;
    let mut snap =
        json!({"overlayConfig":{"size":220,"shadow":"off"},"bubble":{"text":"\u{10ffff}"}});
    assert!(hud.render(&snap, 284, 330, 1.0).is_some());
    let layouts = hud.layout_count();
    snap["overlayConfig"]["shadow"] = json!("strong");
    assert!(hud.render(&snap, 284, 330, 1.0).is_some());
    assert_eq!(hud.layout_count(), layouts);
    Ok(())
}

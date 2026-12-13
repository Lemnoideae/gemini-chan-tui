//! Headless tests for surface layout and input-region tracking.
use gc_overlay::surfaces::{
    DEFAULT_SCALE120, LayoutOptions, RegionTracker, SurfaceTracking, layout, sprite_left,
};
use serde_json::{Value, json};

fn snapshot() -> Value {
    json!({"characterVisible":true,"framePath":"/fixture.png","poseLayout":{"srcWidth":512,"srcHeight":512},"overlayConfig":{"size":220,"anchor":"bottom-right","marginX":24,"marginY":24,"shadow":"medium","showCharacter":true,"showBubble":true,"ctxRingDisplay":"always","quotaRingDisplay":"click"},"bubble":{"text":"hello"},"toy":{"kind":"yarn"}})
}
fn options() -> LayoutOptions {
    LayoutOptions {
        output: Some((1920, 1080)),
        frame_size: Some((512, 512)),
        ..LayoutOptions::default()
    }
}

#[test]
fn anchors_and_negative_margins_are_preserved_when_visible()
-> Result<(), Box<dyn std::error::Error>> {
    let mut snap = snapshot();
    snap["overlayConfig"]["marginX"] = json!(-8);
    snap["overlayConfig"]["marginY"] = json!(-10);
    for (name, top, right) in [
        ("top-left", true, false),
        ("top-right", true, true),
        ("bottom-left", false, false),
        ("bottom-right", false, true),
    ] {
        snap["overlayConfig"]["anchor"] = json!(name);
        let result = layout(&snap, options()).ok_or("layout")?;
        assert_eq!(result.character.anchor.top, top);
        assert_eq!(result.character.anchor.right, right);
        assert_eq!(result.character.margins.0, -8);
        assert_eq!(result.character.margins.1, if top { -10 } else { 0 });
    }
    Ok(())
}

#[test]
fn scale_changes_only_the_buffers() -> Result<(), Box<dyn std::error::Error>> {
    for (scale, expected) in [
        (1.0, (284, 330)),
        (1.25, (355, 412)),
        (1.5, (426, 495)),
        (2.0, (568, 660)),
    ] {
        let result = layout(&snapshot(), LayoutOptions { scale, ..options() }).ok_or("layout")?;
        assert_eq!(result.character.size, (284, 330));
        assert_eq!(result.character.buffer_size, expected);
        assert_eq!(
            result.character.input,
            vec![(32, 86, 220, 220), (8, 10, 268, 76), (96, 308, 92, 16)]
        );
    }
    Ok(())
}

#[test]
fn docking_aligns_the_clipped_right_edge() -> Result<(), Box<dyn std::error::Error>> {
    let mut snap = snapshot();
    snap["poseLayout"]["clipRightRatio"] = json!(0.25);
    snap["poseLayout"]["align"] = json!("right");
    let undocked = layout(&snap, options()).ok_or("undocked")?;
    assert!(!undocked.edge_docked);
    assert_eq!(undocked.sprite.ok_or("sprite")?.visible, (87, 86, 165, 220));
    snap["overlayConfig"]["marginX"] = json!(-4);
    let docked = layout(&snap, options()).ok_or("docked")?;
    assert!(docked.edge_docked);
    let sprite = docked.sprite.ok_or("sprite")?;
    assert_eq!(sprite.visible, (115, 86, 165, 220));
    assert_eq!(sprite.source, (0.0, 0.0, 384.0, 512.0));
    assert_eq!(docked.edge_right_x, Some(280));
    Ok(())
}

#[test]
fn ring_modes_and_character_visibility_are_independent() -> Result<(), Box<dyn std::error::Error>> {
    let mut snap = snapshot();
    let mut opts = options();
    let result = layout(&snap, opts).ok_or("layout")?;
    assert!(result.context.visible);
    assert!(!result.quota.visible);
    opts.rings_revealed = true;
    opts.quota_card = true;
    let result = layout(&snap, opts).ok_or("layout")?;
    assert!(result.quota.visible);
    assert_eq!(result.quota.input.len(), 2);
    snap["overlayConfig"]["showCharacter"] = json!(false);
    let result = layout(&snap, opts).ok_or("layout")?;
    assert!(!result.character.visible);
    assert!(result.context.visible);
    assert!(!result.quota.visible);
    snap["characterVisible"] = json!(false);
    let result = layout(&snap, opts).ok_or("layout")?;
    assert!(!result.context.visible);
    Ok(())
}

#[test]
fn output_resize_reclamps_and_regions_deduplicate() -> Result<(), Box<dyn std::error::Error>> {
    let mut snap = snapshot();
    snap["overlayConfig"]["marginX"] = json!(1000);
    snap["overlayConfig"]["marginY"] = json!(1000);
    let initial = layout(&snap, options()).ok_or("layout")?;
    let resized = layout(
        &snap,
        LayoutOptions {
            output: Some((500, 400)),
            ..options()
        },
    )
    .ok_or("layout")?;
    assert_eq!(initial.character.margins, (1000, 760));
    assert_eq!(resized.character.margins, (224, 80));
    let mut tracker = RegionTracker::default();
    assert!(tracker.update(&initial.character.input));
    assert!(!tracker.update(&resized.character.input));
    assert!(tracker.update(&resized.context.input));
    tracker.invalidate();
    assert!(tracker.update(&resized.context.input));
    Ok(())
}

#[test]
fn docked_sprite_without_a_known_edge_uses_right_alignment() {
    assert_eq!(
        sprite_left(true, true, Some(280), 32.0, 220.0, 165.0),
        115.0
    );
    assert_eq!(sprite_left(true, true, None, 32.0, 220.0, 165.0), 87.0);
    assert_eq!(
        sprite_left(true, false, Some(280), 32.0, 220.0, 165.0),
        87.0
    );
    assert_eq!(
        sprite_left(false, true, Some(280), 32.0, 220.0, 165.0),
        32.0
    );
}

#[test]
fn scale_and_outputs_are_tracked_per_surface() {
    let sizes = |output: &u8| match output {
        1 => Some((1920, 1080)),
        2 => Some((1707, 1067)),
        _ => None,
    };
    let mut tracking = SurfaceTracking::<u8, u8>::default();
    tracking.register(10);
    tracking.register(11);
    assert!(tracking.set_scale(&10, 180));
    assert!(!tracking.set_scale(&10, 180));
    assert!(!tracking.set_scale(&10, 0));
    assert_eq!(tracking.scale120(&10), 180);
    assert_eq!(tracking.scale120(&11), DEFAULT_SCALE120);
    assert_eq!(tracking.output_size(&10, [1, 2], sizes), Some((1920, 1080)));
    assert!(tracking.enter(&10, 2));
    assert!(!tracking.enter(&10, 2));
    assert_eq!(tracking.entered(&10), [2]);
    assert_eq!(tracking.entered(&11), [] as [u8; 0]);
    assert_eq!(tracking.output_size(&10, [1, 2], sizes), Some((1707, 1067)));
    assert_eq!(tracking.output_size(&11, [1, 2], sizes), Some((1920, 1080)));
    assert!(tracking.enter(&11, 2));
    assert!(tracking.leave(&11, &2));
    assert!(!tracking.leave(&11, &2));
    tracking.remove_output(&2);
    assert_eq!(tracking.output_size(&10, [1], sizes), Some((1920, 1080)));
    tracking.remove_surface(&10);
    assert_eq!(tracking.scale120(&10), DEFAULT_SCALE120);
    assert!(!tracking.set_scale(&10, 150));
    assert!(!tracking.enter(&10, 1));
}

#[test]
fn drag_margins_override_a_window_and_rings_follow_the_character()
-> Result<(), Box<dyn std::error::Error>> {
    let snap = snapshot();
    let still = layout(&snap, options()).ok_or("still")?;
    let mut opts = options();
    opts.drag_margins[0] = Some((124, 24));
    let moved = layout(&snap, opts).ok_or("moved")?;
    assert_eq!(moved.character.margins, (124, 24));
    assert_eq!(moved.context.margins.0, still.context.margins.0 + 100);
    opts.drag_margins[2] = Some((5, 6));
    let moved = layout(&snap, opts).ok_or("moved")?;
    assert_eq!(moved.quota.margins, (5, 6));
    assert_eq!(moved.hits.regions(), moved.character.input);
    Ok(())
}

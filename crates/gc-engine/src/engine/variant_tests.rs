//! Work variation regression sensors on a synthetic plugin.
use super::wake_tests::{Error, NOW, loop_end_setup, step};
use super::*;

/// A working engine in immediate mode whose plugin ships the `coding` clips and variation.
fn coding_engine() -> Result<(PathBuf, Engine<crate::random::Mulberry32>), Error> {
    let (root, mut e) = loop_end_setup()?;
    let videos = root.join("plugin/assets/videos");
    std::fs::create_dir_all(&videos)?;
    for id in ["coding", "coding_laptop"] {
        std::fs::write(videos.join(format!("{id}.webm")), [])?;
    }
    e.refresh_rotation();
    e.config.config["transitionMode"] = json!("immediate");
    std::fs::write(
        root.join("state.json"),
        json!({"latestConversationId":"conv","sessions":{"conv":{"conversationId":"conv","event":"PreToolUse","state":"coding","turnId":"turn","updatedAt":NOW}}})
            .to_string(),
    )?;
    Ok((root, e))
}

#[test]
fn coding_rotates_into_its_variation_after_five_seconds() -> Result<(), Error> {
    let (root, mut e) = coding_engine()?;
    assert_eq!(step(&mut e, NOW)?.pose, "coding");
    assert_eq!(step(&mut e, NOW + 4_900.0)?.pose, "coding");
    let tick = step(&mut e, NOW + 5_000.0)?;
    assert_eq!(tick.pose, "coding_laptop");
    // The variation has no extracted cache here, so it shows the parent's static frames.
    assert_eq!(
        tick.frame.as_deref(),
        Some(root.join("plugin/assets/states/coding.png").as_path())
    );
    let parent = e
        .actions
        .iter()
        .position(|a| a.id == "coding")
        .ok_or("coding")?;
    assert_eq!(tick.snapshot.action, Some(e.action_views[parent].clone()));
    assert!(e.actions().iter().all(|a| a["id"] != "coding_laptop"));
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn a_variation_without_its_video_is_never_chosen() -> Result<(), Error> {
    let (root, mut e) = coding_engine()?;
    std::fs::remove_file(root.join("plugin/assets/videos/coding_laptop.webm"))?;
    e.refresh_rotation();
    for second in 0..30 {
        let pose = step(&mut e, NOW + f64::from(second) * 1_000.0)?.pose;
        assert_eq!(pose, "coding");
    }
    std::fs::remove_dir_all(root)?;
    Ok(())
}

/// Extract a fake `count`-frame cache for `id`.
fn put_cache(e: &Engine<crate::random::Mulberry32>, id: &str) -> Result<(), Error> {
    let dir = e.cache.join(id);
    std::fs::create_dir_all(&dir)?;
    let frames: Vec<_> = (0..50).map(|i| format!("{i}.png")).collect();
    for frame in &frames {
        std::fs::write(dir.join(frame), [])?;
    }
    std::fs::write(
        dir.join(".manifest.json"),
        json!({"version":2,"fps":24,"frames":frames}).to_string(),
    )?;
    Ok(())
}

#[test]
fn an_uncached_variation_does_not_downgrade_a_cached_parent() -> Result<(), Error> {
    let (root, mut e) = coding_engine()?;
    put_cache(&e, "coding")?;
    e.refresh_rotation();
    for second in 0..30 {
        let tick = step(&mut e, NOW + f64::from(second) * 1_000.0)?;
        assert_eq!(tick.pose, "coding");
        assert!(
            tick.frame
                .is_some_and(|frame| frame.starts_with(e.cache.join("coding")))
        );
    }
    // A variation that is already on screen also falls back to the parent's cache.
    assert_eq!(
        e.skin_frames("coding_laptop").paths,
        e.skin_frames("coding").paths
    );
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn a_cached_variation_plays_its_own_clip() -> Result<(), Error> {
    let (root, mut e) = coding_engine()?;
    put_cache(&e, "coding")?;
    put_cache(&e, "coding_laptop")?;
    e.refresh_rotation();
    assert_eq!(step(&mut e, NOW)?.pose, "coding");
    let tick = step(&mut e, NOW + 5_000.0)?;
    assert_eq!(tick.pose, "coding_laptop");
    assert_eq!(tick.frame, Some(e.cache.join("coding_laptop/0.png")));
    std::fs::remove_dir_all(root)?;
    Ok(())
}

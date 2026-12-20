//! Resolve static and extracted animation frames in JavaScript priority order.
use crate::{actions::ActionDef, manifest::read_manifest, skins::SkinPack};
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Origin of a resolved sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameSource {
    /// Extracted video frames.
    WebmCache,
    /// Bundled or skin PNG files.
    StaticPng,
}
/// Layout interpretation for the returned images.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropKind {
    /// Widescreen source.
    Wide,
    /// Square source.
    Square,
}
/// Ordered paths and presentation information.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedFrames {
    /// Existing frame paths, in display order.
    pub paths: Vec<PathBuf>,
    /// Delay in milliseconds.
    pub frame_ms: f64,
    /// The winning source.
    pub source: FrameSource,
    /// Frame width in pixels.
    pub width: f64,
    /// Frame height in pixels.
    pub height: f64,
    /// Whether to apply wide or square layout.
    pub crop_kind: CropKind,
}
fn relative_to(root: &Path, path: &Path) -> PathBuf {
    let cwd = std::env::current_dir().unwrap_or_default();
    let root = crate::normalize(&if root.is_absolute() {
        root.to_path_buf()
    } else {
        cwd.join(root)
    });
    let path = crate::normalize(&if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    });
    let root_components: Vec<_> = root.components().collect();
    let path_components: Vec<_> = path.components().collect();
    let shared = root_components
        .iter()
        .zip(&path_components)
        .take_while(|(a, b)| a == b)
        .count();
    let mut result = PathBuf::new();
    for _ in shared..root_components.len() {
        result.push("..");
    }
    for component in &path_components[shared..] {
        result.push(component.as_os_str());
    }
    result
}
impl ResolvedFrames {
    /// Converts to the JavaScript comparison shape with paths relative to `root`.
    #[must_use]
    pub fn to_js_value(&self, root: &Path) -> Value {
        let paths: Vec<_> = self
            .paths
            .iter()
            .map(|p| relative_to(root, p).to_string_lossy().into_owned())
            .collect();
        json!({"paths": paths, "frameMs": self.frame_ms,
            "source": if self.source == FrameSource::WebmCache {"webm-cache"} else {"static-png"},
            "width":self.width, "height":self.height,
            "cropKind":if self.crop_kind == CropKind::Wide {"wide"} else {"square"}})
    }
}

/// The extracted frames in `dir`, played at their native rate.
#[must_use]
pub fn resolve_cached_clip(dir: &Path) -> Option<ResolvedFrames> {
    let name = dir.file_name()?.to_str()?;
    let action = ActionDef {
        id: name.to_owned(),
        frames: None,
        frame_ms: None,
        playback_rate: None,
        extra: serde_json::Map::new(),
    };
    cache(&action, dir.parent()?)
}

/// Read the first PNG header only; missing, malformed and zero-sized headers yield 512×512.
#[must_use]
pub fn png_dimensions(path: &Path) -> (f64, f64) {
    let mut bytes = [0u8; 24];
    let Ok(mut file) = std::fs::File::open(path) else {
        return (512.0, 512.0);
    };
    if file.read_exact(&mut bytes).is_err() || bytes[..8] != [137, 80, 78, 71, 13, 10, 26, 10] {
        return (512.0, 512.0);
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if w == 0 || h == 0 {
        (512.0, 512.0)
    } else {
        (f64::from(w), f64::from(h))
    }
}
fn truthy(value: Option<f64>, fallback: f64) -> f64 {
    value
        .filter(|v| *v != 0.0 && !v.is_nan())
        .unwrap_or(fallback)
}
#[expect(
    clippy::float_cmp,
    reason = "manifest version uses JavaScript strict numeric equality"
)]
fn cache(action: &ActionDef, root: &Path) -> Option<ResolvedFrames> {
    let dir = crate::js_join(root, &action.id);
    let m = read_manifest(&dir)?;
    if m.version != 1.0 && m.version != 2.0 || m.frames.is_empty() {
        return None;
    }
    let paths: Vec<_> = m
        .frames
        .iter()
        .map(|f| crate::js_join(&dir, f))
        .filter(|p| p.exists())
        .collect();
    if paths.is_empty() {
        return None;
    }
    let wide = m.version == 2.0;
    Some(ResolvedFrames {
        paths,
        frame_ms: (1000.0 / (truthy(m.fps, 24.0) * action.rate())).max(16.0),
        source: FrameSource::WebmCache,
        width: truthy(m.width, if wide { 392.0 } else { 256.0 }),
        height: truthy(m.height, if wide { 252.0 } else { 256.0 }),
        crop_kind: if wide {
            CropKind::Wide
        } else {
            CropKind::Square
        },
    })
}
/// Resolves the first available skin override, base cache, or bundled static sequence.
#[must_use]
pub fn resolve_action_frames(
    action: Option<&ActionDef>,
    plugin_dir: &Path,
    cache_dir: Option<&Path>,
    skin: Option<&SkinPack>,
) -> ResolvedFrames {
    resolve_frames_in(action, &plugin_dir.join("assets/states"), cache_dir, skin)
}

/// [`resolve_action_frames`] with the directory holding the bundled static frames, which
/// differs by character. `cache_dir` is the character's own cache root.
#[must_use]
pub fn resolve_frames_in(
    action: Option<&ActionDef>,
    states_dir: &Path,
    cache_dir: Option<&Path>,
    skin: Option<&SkinPack>,
) -> ResolvedFrames {
    let cache_dir = cache_dir.filter(|path| !path.as_os_str().is_empty());
    if let (Some(action), Some(pack)) = (action, skin)
        && let Some(override_) = pack.action(&action.id)
    {
        if override_.video.as_ref().is_some_and(|v| !v.is_empty())
            && let Some(root) = cache_dir
            && let Some(result) = cache(action, &crate::js_join(&root.join("_skins"), &pack.id))
        {
            return result;
        }
        let paths: Vec<_> = override_
            .frames
            .as_deref()
            .unwrap_or_default()
            .iter()
            .filter_map(|name| pack.files.get(name))
            .map(|file| file.path.clone())
            .filter(|p| p.exists())
            .collect();
        if let Some(first) = paths.first() {
            let (width, height) = png_dimensions(first);
            return ResolvedFrames {
                paths,
                frame_ms: action.static_frame_ms(),
                source: FrameSource::StaticPng,
                width,
                height,
                crop_kind: if width > height {
                    CropKind::Wide
                } else {
                    CropKind::Square
                },
            };
        }
    }
    if let (Some(action), Some(root)) = (action, cache_dir)
        && let Some(found) = cache(action, root)
    {
        return found;
    }
    let fallback = ["idle_01.png".to_owned(), "idle_02.png".to_owned()];
    let names = action
        .and_then(|a| a.frames.as_deref())
        .unwrap_or(&fallback);
    let paths = names
        .iter()
        .map(|f| crate::js_join(states_dir, f))
        .filter(|p| p.exists())
        .collect();
    ResolvedFrames {
        paths,
        frame_ms: action.map_or(450.0, ActionDef::static_frame_ms),
        source: FrameSource::StaticPng,
        width: 512.0,
        height: 512.0,
        crop_kind: CropKind::Square,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relative_paths_support_siblings() {
        assert_eq!(
            relative_to(Path::new("/tmp/root"), Path::new("/tmp/other/file")),
            PathBuf::from("../other/file")
        );
    }
    #[test]
    fn png_header_fallbacks() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x");
        assert_eq!(png_dimensions(&p), (512.0, 512.0));
        std::fs::write(&p, b"short").unwrap();
        assert_eq!(png_dimensions(&p), (512.0, 512.0));
        let mut h = [0u8; 24];
        std::fs::write(&p, h).unwrap();
        assert_eq!(png_dimensions(&p), (512.0, 512.0));
        h[..8].copy_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
        std::fs::write(&p, h).unwrap();
        assert_eq!(png_dimensions(&p), (512.0, 512.0));
        h[16..20].copy_from_slice(&640u32.to_be_bytes());
        h[20..24].copy_from_slice(&360u32.to_be_bytes());
        std::fs::write(&p, h).unwrap();
        assert_eq!(png_dimensions(&p), (640.0, 360.0));
    }
}

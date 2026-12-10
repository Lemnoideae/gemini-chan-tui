//! Sequential `WebM` frame extraction compatible with `extractWebmFrames`.
use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::{
    actions::load_actions,
    manifest::{Crop, FrameManifest, SourceStat, read_manifest},
    skins::discover_skin_packs,
};
use gc_core::json::{WriteStyle, write_json_atomic};

/// Default frame rate.
pub const DEFAULT_FPS: u32 = 24;
/// Default output width.
pub const DEFAULT_WIDTH: u32 = 392;
/// Default output height.
pub const DEFAULT_HEIGHT: u32 = 252;

/// Parameters for one sequential extraction run.
#[derive(Debug, Clone)]
pub struct ExtractOptions<'a> {
    /// Installed plugin directory.
    pub plugin_dir: &'a Path,
    /// Output frame cache.
    pub cache_dir: &'a Path,
    /// User skin-pack root.
    pub skin_packs_dir: &'a Path,
    /// Output frame rate.
    pub fps: u32,
    /// Output width.
    pub width: u32,
    /// Output height; `None` computes the standard aspect ratio.
    pub height: Option<u32>,
    /// Re-extract even if a matching cache exists.
    pub force: bool,
}
/// One discovered action or skin override.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractEntry {
    /// Action id or `pack/action`.
    pub id: String,
    /// Input video.
    pub webm_path: PathBuf,
    /// Action output directory.
    pub cache: PathBuf,
    /// Whether to probe and preserve a nonstandard aspect ratio.
    pub skin: bool,
}
/// Final extraction state for an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtractStatus {
    /// Created PNG files and manifest.
    Extracted,
    /// An existing manifest and all frames are reusable.
    Cached,
    /// The input `WebM` does not exist.
    MissingWebm,
}
/// Result for one entry in processing order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractResult {
    /// Entry identifier.
    pub id: String,
    /// Result state.
    pub status: ExtractStatus,
    /// Number of frames, or zero if missing.
    pub frames: usize,
}
/// Returns the default height with JS positive-number rounding.
#[must_use]
pub fn height_for_width(width: u32) -> u32 {
    // Integer arithmetic is exact for this u32 input and reproduces Math.round(x) for x >= 0.
    let numerator = u64::from(width) * u64::from(DEFAULT_HEIGHT);
    u32::try_from(
        ((numerator * 2 + u64::from(DEFAULT_WIDTH)) / (2 * u64::from(DEFAULT_WIDTH))).max(1),
    )
    .unwrap_or(u32::MAX)
}
/// Lists actions followed by valid video overrides in discovered pack order.
///
/// # Errors
/// Returns an error when the catalog is missing, invalid, or not an array.
pub fn entries(
    options: &ExtractOptions<'_>,
) -> Result<Vec<ExtractEntry>, Box<dyn std::error::Error>> {
    let actions = load_actions(options.plugin_dir)?;
    let video_dir = options.plugin_dir.join("assets/videos");
    let mut result: Vec<_> = actions
        .into_iter()
        .map(|action| ExtractEntry {
            webm_path: crate::js_join(&video_dir, &format!("{}.webm", action.id)),
            cache: crate::js_join(options.cache_dir, &action.id),
            id: action.id,
            skin: false,
        })
        .collect();
    let bundled = options.plugin_dir.join("assets/skins");
    for pack in discover_skin_packs(&[&bundled, options.skin_packs_dir]) {
        for (id, override_) in &pack.actions {
            if let Some(file) = override_
                .video
                .as_ref()
                .and_then(|name| pack.files.get(name))
            {
                let base = crate::js_join(&options.cache_dir.join("_skins"), &pack.id);
                result.push(ExtractEntry {
                    id: format!("{}/{id}", pack.id),
                    webm_path: file.path.clone(),
                    cache: crate::js_join(&base, id),
                    skin: true,
                });
            }
        }
    }
    Ok(result)
}
fn mkdir(path: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o755).create(path)
}
fn stderr_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn remove_existing(path: &Path) -> io::Result<()> {
    if path.exists() {
        if fs::symlink_metadata(path)?.file_type().is_dir() {
            fs::remove_dir_all(path)?;
        } else {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}
fn process_output(program: &str, args: &[&std::ffi::OsStr]) -> io::Result<std::process::Output> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;
    if !out.status.success() {
        return Err(io::Error::other(format!(
            "{program} failed: {}",
            stderr_line(&out.stderr)
        )));
    }
    Ok(out)
}
fn standard_video(path: &Path) -> io::Result<bool> {
    let output = process_output(
        "ffprobe",
        &[
            "-v".as_ref(),
            "error".as_ref(),
            "-select_streams".as_ref(),
            "v:0".as_ref(),
            "-show_entries".as_ref(),
            "stream=width,height".as_ref(),
            "-of".as_ref(),
            "csv=s=x:p=0".as_ref(),
            path.as_os_str(),
        ],
    )?;
    let text = String::from_utf8_lossy(&output.stdout);
    let probe = text.trim();
    let valid = probe.split_once('x').is_some_and(|(w, h)| {
        !w.is_empty()
            && !h.is_empty()
            && w.bytes().all(|x| x.is_ascii_digit())
            && h.bytes().all(|x| x.is_ascii_digit())
    });
    if !valid {
        return Err(io::Error::other(format!(
            "Could not probe {}",
            path.display()
        )));
    }
    Ok(probe == "640x360")
}
fn frame_names(dir: &Path) -> io::Result<Vec<String>> {
    let mut frames = Vec::new();
    for item in fs::read_dir(dir)? {
        let name = item?.file_name();
        if let Some(s) = name.to_str()
            && let Some(stem) = s.strip_suffix(".png")
            && !stem.is_empty()
            && stem.bytes().all(|b| b.is_ascii_digit())
        {
            frames.push(s.to_owned());
        }
    }
    frames.sort_unstable();
    Ok(frames)
}
fn extract_one(
    entry: &ExtractEntry,
    opts: &ExtractOptions<'_>,
    height: u32,
) -> Result<ExtractResult, Box<dyn std::error::Error>> {
    let result = |status, frames| ExtractResult {
        id: entry.id.clone(),
        status,
        frames,
    };
    if !entry.webm_path.exists() {
        return Ok(result(ExtractStatus::MissingWebm, 0));
    }
    let stat = SourceStat::from_metadata(&fs::metadata(&entry.webm_path)?);
    if !opts.force
        && let Some(m) = read_manifest(&entry.cache)
        && m.is_reusable(
            f64::from(opts.fps),
            f64::from(opts.width),
            f64::from(height),
            &stat,
            &entry.cache,
        )
    {
        return Ok(result(ExtractStatus::Cached, m.frames.len()));
    }
    remove_existing(&entry.cache)?;
    mkdir(&entry.cache)?;
    let standard = if entry.skin {
        standard_video(&entry.webm_path)?
    } else {
        true
    };
    let w = opts.width;
    let transform = if standard {
        format!("crop=560:360:40:0,scale={w}:{height}:flags=lanczos")
    } else {
        format!(
            "scale={w}:{height}:force_original_aspect_ratio=decrease,format=rgba,pad={w}:{height}:(ow-iw)/2:(oh-ih)/2:color=0x00000000"
        )
    };
    let vf = format!("fps={},{}", opts.fps, transform);
    let out = entry.cache.join("%03d.png");
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-c:v", "libvpx-vp9", "-i"])
        .arg(&entry.webm_path)
        .arg("-vf")
        .arg(vf)
        .args(["-pix_fmt", "rgba"])
        .arg(out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()?;
    if !output.status.success() {
        return Err(
            io::Error::other(format!("ffmpeg failed: {}", stderr_line(&output.stderr))).into(),
        );
    }
    let frames = frame_names(&entry.cache)?;
    if frames.is_empty() {
        return Err(io::Error::other(format!("ffmpeg produced 0 frames for {}", entry.id)).into());
    }
    let count = frames.len();
    let manifest = FrameManifest {
        version: 2.0,
        fps: Some(f64::from(opts.fps)),
        width: Some(f64::from(w)),
        height: Some(f64::from(height)),
        crop: standard.then_some(Crop {
            x: 40.0,
            y: 0.0,
            w: 560.0,
            h: 360.0,
        }),
        source_mtime_ms: Some(stat.mtime_ms),
        source_size: Some(stat.size),
        frames,
        invalid_source_fields: false,
    };
    write_json_atomic(
        &entry.cache.join(".manifest.json"),
        &manifest.to_value(),
        WriteStyle::Tui,
    )?;
    Ok(result(ExtractStatus::Extracted, count))
}
/// Extracts all entries sequentially; progress is called only for newly extracted entries.
///
/// # Errors
/// Stops at the first catalog, I/O, probing, encoding, or manifest-write error.
pub fn extract_webm_frames(
    options: &ExtractOptions<'_>,
    mut progress: impl FnMut(usize, usize, &str, usize),
) -> Result<Vec<ExtractResult>, Box<dyn std::error::Error>> {
    let list = entries(options)?;
    mkdir(options.cache_dir)?;
    let height = options
        .height
        .unwrap_or_else(|| height_for_width(options.width));
    let mut results = Vec::with_capacity(list.len());
    for (i, entry) in list.iter().enumerate() {
        let result = extract_one(entry, options, height)?;
        if result.status == ExtractStatus::Extracted {
            progress(i + 1, list.len(), &result.id, result.frames);
        }
        results.push(result);
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn heights_match_default_ratio() {
        assert_eq!(height_for_width(392), 252);
        assert_eq!(height_for_width(1), 1);
        assert_eq!(height_for_width(196), 126);
        assert_eq!(height_for_width(100), 64);
    }
    #[test]
    fn removing_cache_handles_files_and_symlinks_without_deleting_target() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cache");
        fs::write(&path, b"old").unwrap();
        remove_existing(&path).unwrap();
        assert!(!path.exists());
        let target = dir.path().join("target");
        mkdir(&target).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        remove_existing(&path).unwrap();
        assert!(!path.exists());
        assert!(target.exists());
    }
    #[test]
    fn filenames_use_js_lexicographic_order() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["2.png", "001.png", "10.png", "3.PNG", "a.png", ".png"] {
            fs::write(dir.path().join(f), b"").unwrap();
        }
        assert_eq!(
            frame_names(dir.path()).unwrap(),
            ["001.png", "10.png", "2.png"]
        );
    }
    #[test]
    fn entries_keep_catalog_then_skin_override_order() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = dir.path().join("plugin");
        let cache = dir.path().join("cache");
        let skin = dir.path().join("packs/skins");
        mkdir(&plugin.join("sidecars/gemini_chan")).unwrap();
        fs::write(
            plugin.join("sidecars/gemini_chan/actions.json"),
            r#"[{"id":"second"},{"id":"first"}]"#,
        )
        .unwrap();
        let pack = plugin.join("assets/skins/pack");
        mkdir(&pack).unwrap();
        fs::write(pack.join("one.webm"), b"video").unwrap();
        fs::write(pack.join("two.webm"), b"video").unwrap();
        fs::write(pack.join("pack.json"), r#"{"name":"Pack","actions":{"second":{"video":"two.webm"},"first":{"video":"one.webm"}}}"#).unwrap();
        let o = ExtractOptions {
            plugin_dir: &plugin,
            cache_dir: &cache,
            skin_packs_dir: &skin,
            fps: 24,
            width: 392,
            height: None,
            force: false,
        };
        let list = entries(&o).unwrap();
        assert_eq!(
            list.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["second", "first", "pack/second", "pack/first"]
        );
        assert_eq!(list[2].cache, cache.join("_skins/pack/second"));
    }
    #[test]
    fn cached_and_missing_do_not_run_ffmpeg() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = dir.path().join("plugin");
        let cache = dir.path().join("cache");
        mkdir(&plugin.join("sidecars/gemini_chan")).unwrap();
        mkdir(&plugin.join("assets/videos")).unwrap();
        fs::write(
            plugin.join("sidecars/gemini_chan/actions.json"),
            r#"[{"id":"a"},{"id":"missing"}]"#,
        )
        .unwrap();
        fs::write(plugin.join("assets/videos/a.webm"), b"not a valid webm").unwrap();
        mkdir(&cache.join("a")).unwrap();
        fs::write(cache.join("a/001.png"), b"frame").unwrap();
        fs::write(
            cache.join("a/.manifest.json"),
            r#"{"version":2,"fps":24,"width":392,"height":252,"frames":["001.png"]}"#,
        )
        .unwrap();
        let skin = dir.path().join("packs/skins");
        let o = ExtractOptions {
            plugin_dir: &plugin,
            cache_dir: &cache,
            skin_packs_dir: &skin,
            fps: 24,
            width: 392,
            height: None,
            force: false,
        };
        let result = extract_webm_frames(&o, |_, _, _, _| {
            panic!("cached items do not report progress")
        })
        .unwrap();
        assert_eq!(
            result.iter().map(|r| r.status).collect::<Vec<_>>(),
            [ExtractStatus::Cached, ExtractStatus::MissingWebm]
        );
    }
}

//! Sequential `WebM` frame extraction compatible with `extractWebmFrames`.
use std::error::Error;
use std::ffi::OsStr;
use std::fs::{self, DirBuilder};
use std::io::{self, Read};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use crate::{
    actions::{GEMINI_WORK_VARIANTS, load_actions, variant_action},
    characters::{
        CLAUDE_CORE_ACTIONS, CLAUDE_WORK_VARIANTS, CharacterId, DUET_SCENES, duet_cache_dir,
        duet_video,
    },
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
/// High-quality output width: the unscaled width of the standard crop.
pub const HQ_WIDTH: u32 = 560;
/// High-quality output height: the unscaled height of the standard crop.
pub const HQ_HEIGHT: u32 = 360;
/// How often a running `ffmpeg` is checked for exit or cancellation.
const CANCEL_POLL: Duration = Duration::from_millis(50);
/// The production encoder command.
const FFMPEG: &[&str] = &["ffmpeg"];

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
    /// Which clips to extract.
    pub scope: ExtractScope,
}
/// The `--character` filter of an extraction run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExtractScope {
    /// Both characters and the duets.
    #[default]
    All,
    /// Gemini-chan's actions, variations and skins.
    Gemini,
    /// Claude-chan's clips and skins.
    Claude,
    /// The duet clips only.
    Duets,
}
impl ExtractScope {
    /// Parses a command-line value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "all" => Some(Self::All),
            "gemini" => Some(Self::Gemini),
            "claude" => Some(Self::Claude),
            "duets" => Some(Self::Duets),
            _ => None,
        }
    }
    fn includes(self, part: Self) -> bool {
        self == Self::All || self == part
    }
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
    /// Whether to probe and preserve a nonstandard aspect ratio (skins and duets).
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
/// Lists Gemini-chan's actions, Claude-chan's clips, the duets, then valid video overrides
/// in discovered pack order, limited to `options.scope`. Claude-chan clips and duets are
/// listed only when the plugin ships their video.
///
/// # Errors
/// Returns an error when the catalog is missing, invalid, or not an array.
pub fn entries(
    options: &ExtractOptions<'_>,
) -> Result<Vec<ExtractEntry>, Box<dyn std::error::Error>> {
    let scope = options.scope;
    let mut result = Vec::new();
    if scope.includes(ExtractScope::Gemini) {
        let actions = load_actions(options.plugin_dir)?;
        let video_dir = options.plugin_dir.join("assets/videos");
        let variants: Vec<_> = GEMINI_WORK_VARIANTS
            .iter()
            .filter_map(|(id, _)| variant_action(&actions, id))
            .filter(|action| video_dir.join(format!("{}.webm", action.id)).exists())
            .collect();
        result.extend(
            actions
                .into_iter()
                .chain(variants)
                .map(|action| ExtractEntry {
                    webm_path: crate::js_join(&video_dir, &format!("{}.webm", action.id)),
                    cache: crate::js_join(options.cache_dir, &action.id),
                    id: action.id,
                    skin: false,
                }),
        );
    }
    if scope.includes(ExtractScope::Claude) {
        let claude = CharacterId::Claude;
        let video_dir = claude.asset_dir(options.plugin_dir).join("videos");
        let cache = claude.cache_dir(options.cache_dir);
        let clips = CLAUDE_CORE_ACTIONS
            .into_iter()
            .chain(CLAUDE_WORK_VARIANTS.into_iter().map(|(id, _)| id));
        result.extend(clips.filter_map(|id| {
            let webm_path = video_dir.join(format!("{id}.webm"));
            webm_path.exists().then(|| ExtractEntry {
                id: format!("claude/{id}"),
                webm_path,
                cache: cache.join(id),
                skin: false,
            })
        }));
    }
    if scope.includes(ExtractScope::Duets) {
        result.extend(DUET_SCENES.into_iter().filter_map(|scene| {
            Some(ExtractEntry {
                id: format!("duets/{scene}"),
                webm_path: duet_video(options.plugin_dir, scene)?,
                cache: duet_cache_dir(options.cache_dir, scene),
                skin: true,
            })
        }));
    }
    let bundled = options.plugin_dir.join("assets/skins");
    for pack in discover_skin_packs(&[&bundled, options.skin_packs_dir]) {
        let part = match pack.character {
            CharacterId::Gemini => ExtractScope::Gemini,
            CharacterId::Claude => ExtractScope::Claude,
        };
        if !scope.includes(part) {
            continue;
        }
        for (id, override_) in &pack.actions {
            if let Some(file) = override_
                .video
                .as_ref()
                .and_then(|name| pack.files.get(name))
            {
                let root = pack.character.cache_dir(options.cache_dir);
                let base = crate::js_join(&root.join("_skins"), &pack.id);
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
/// The geometry part of the `ffmpeg` filter chain.
///
/// A standard `640x360` video extracted at `HQ_WIDTH`x`HQ_HEIGHT` is only cropped, so its
/// pixels are copied without resampling.
fn frame_transform(standard: bool, width: u32, height: u32) -> String {
    let crop = "crop=560:360:40:0";
    if !standard {
        format!(
            "scale={width}:{height}:force_original_aspect_ratio=decrease,format=rgba,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color=0x00000000"
        )
    } else if width == HQ_WIDTH && height == HQ_HEIGHT {
        crop.to_owned()
    } else {
        format!("{crop},scale={width}:{height}:flags=lanczos")
    }
}
fn predates_source(cache: &Path, source: &Path) -> bool {
    let modified = |path: &Path| fs::metadata(path).and_then(|meta| meta.modified()).ok();
    modified(&cache.join(".manifest.json"))
        .zip(modified(source))
        .is_some_and(|(manifest, video)| manifest < video)
}
/// The frame count of a reusable cache for `entry`, without running `ffmpeg`.
fn reusable_frames(
    entry: &ExtractEntry,
    opts: &ExtractOptions<'_>,
    height: u32,
    stat: &SourceStat,
) -> Option<usize> {
    read_manifest(&entry.cache)
        // Older manifests do not record their source, so only their age can reveal that the
        // video was replaced since.
        .filter(|m| {
            (m.source_mtime_ms.is_some() && m.source_size.is_some())
                || !predates_source(&entry.cache, &entry.webm_path)
        })
        .filter(|m| {
            m.is_reusable(
                f64::from(opts.fps),
                f64::from(opts.width),
                f64::from(height),
                stat,
                &entry.cache,
            )
        })
        .map(|m| m.frames.len())
}
/// Collects a pipe on its own thread so a chatty child can never block on a full pipe.
fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> Option<thread::JoinHandle<Vec<u8>>> {
    pipe.map(|mut pipe| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            // A read error only shortens the diagnostic message.
            let _ = pipe.read_to_end(&mut bytes);
            bytes
        })
    })
}
/// Waits for `child`, killing and reaping it as soon as `cancel` is set.
///
/// Returns `None` when cancelled, otherwise the exit status and captured stderr.
fn wait_cancellable(
    mut child: Child,
    cancel: &AtomicBool,
) -> io::Result<Option<(ExitStatus, Vec<u8>)>> {
    let stderr = drain(child.stderr.take());
    let collect = |handle: Option<thread::JoinHandle<Vec<u8>>>| {
        handle.and_then(|h| h.join().ok()).unwrap_or_default()
    };
    loop {
        if cancel.load(Ordering::Relaxed) {
            // Killing a child that already exited fails harmlessly; wait() reaps it either way.
            let _ = child.kill();
            child.wait()?;
            collect(stderr);
            return Ok(None);
        }
        match child.try_wait() {
            Ok(Some(status)) => return Ok(Some((status, collect(stderr)))),
            Ok(None) => thread::sleep(CANCEL_POLL),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
    }
}
/// Runs `ffmpeg` into the fresh `entry.cache` and writes its manifest.
///
/// Returns `None` when cancelled. The caller removes the directory unless this succeeds.
fn fill_cache(
    entry: &ExtractEntry,
    opts: &ExtractOptions<'_>,
    height: u32,
    stat: &SourceStat,
    ffmpeg: &[&OsStr],
    cancel: &AtomicBool,
) -> Result<Option<usize>, Box<dyn Error>> {
    let standard = if entry.skin {
        standard_video(&entry.webm_path)?
    } else {
        true
    };
    let w = opts.width;
    let vf = format!("fps={},{}", opts.fps, frame_transform(standard, w, height));
    let out = entry.cache.join("%03d.png");
    let Some((program, prefix)) = ffmpeg.split_first() else {
        return Err(io::Error::other("no ffmpeg command").into());
    };
    let child = Command::new(program)
        .args(prefix)
        .args(["-v", "error", "-y", "-c:v", "libvpx-vp9", "-i"])
        .arg(&entry.webm_path)
        .arg("-vf")
        .arg(vf)
        .args(["-pix_fmt", "rgba"])
        .arg(out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let Some((status, stderr)) = wait_cancellable(child, cancel)? else {
        return Ok(None);
    };
    if !status.success() {
        return Err(io::Error::other(format!("ffmpeg failed: {}", stderr_line(&stderr))).into());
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
    Ok(Some(count))
}
/// Reuses or extracts one entry; `None` means `cancel` stopped it.
fn extract_one(
    entry: &ExtractEntry,
    opts: &ExtractOptions<'_>,
    height: u32,
    ffmpeg: &[&OsStr],
    cancel: &AtomicBool,
) -> Result<Option<ExtractResult>, Box<dyn Error>> {
    let result = |status, frames| ExtractResult {
        id: entry.id.clone(),
        status,
        frames,
    };
    if !entry.webm_path.exists() {
        return Ok(Some(result(ExtractStatus::MissingWebm, 0)));
    }
    let stat = SourceStat::from_metadata(&fs::metadata(&entry.webm_path)?);
    if !opts.force
        && let Some(count) = reusable_frames(entry, opts, height, &stat)
    {
        return Ok(Some(result(ExtractStatus::Cached, count)));
    }
    remove_existing(&entry.cache)?;
    mkdir(&entry.cache)?;
    let filled = fill_cache(entry, opts, height, &stat, ffmpeg, cancel);
    if !matches!(filled, Ok(Some(_))) {
        // A cancelled or failed run never leaves a partial directory behind; the original
        // error matters more than a failed cleanup.
        let _ = remove_existing(&entry.cache);
    }
    Ok(filled?.map(|count| result(ExtractStatus::Extracted, count)))
}
fn resolved_height(options: &ExtractOptions<'_>) -> u32 {
    options
        .height
        .unwrap_or_else(|| height_for_width(options.width))
}
/// Whether every entry with an existing `WebM` already has a reusable cache.
///
/// Returns `false` when no `WebM` exists at all. Never runs `ffmpeg`.
///
/// # Errors
/// Returns an error when the catalog is missing or invalid, or a `WebM` cannot be inspected.
pub fn is_cache_ready(options: &ExtractOptions<'_>) -> Result<bool, Box<dyn Error>> {
    let height = resolved_height(options);
    let mut any = false;
    for entry in entries(options)? {
        if !entry.webm_path.exists() {
            continue;
        }
        any = true;
        let stat = SourceStat::from_metadata(&fs::metadata(&entry.webm_path)?);
        if reusable_frames(&entry, options, height, &stat).is_none() {
            return Ok(false);
        }
    }
    Ok(any)
}
/// Extracts all entries sequentially; progress is called only for newly extracted entries.
///
/// # Errors
/// Stops at the first catalog, I/O, probing, encoding, or manifest-write error.
pub fn extract_webm_frames(
    options: &ExtractOptions<'_>,
    mut progress: impl FnMut(usize, usize, &str, usize),
) -> Result<Vec<ExtractResult>, Box<dyn Error>> {
    let results = extract_webm_frames_with_cancel(
        options,
        &AtomicBool::new(false),
        |done, total, id, status, frames| {
            if status == ExtractStatus::Extracted {
                progress(done, total, id, frames);
            }
        },
    )?;
    // Without a cancel request the run always finishes.
    Ok(results.unwrap_or_default())
}
/// Extracts all entries sequentially until `cancel` is set.
///
/// `progress(done, total, id, status, frames)` runs after every entry, cached and missing ones
/// included, so `done / total` stays accurate for resumed runs. `cancel` is checked before each
/// entry and every 50 ms while `ffmpeg` runs; a running `ffmpeg` is then killed and reaped.
///
/// Returns `None` when cancelled. A cancelled or failed entry leaves no cache directory.
///
/// # Errors
/// Stops at the first catalog, I/O, probing, encoding, or manifest-write error.
pub fn extract_webm_frames_with_cancel(
    options: &ExtractOptions<'_>,
    cancel: &AtomicBool,
    progress: impl FnMut(usize, usize, &str, ExtractStatus, usize),
) -> Result<Option<Vec<ExtractResult>>, Box<dyn Error>> {
    let ffmpeg: Vec<&OsStr> = FFMPEG.iter().map(OsStr::new).collect();
    extract_all(options, &ffmpeg, cancel, progress)
}
fn extract_all(
    options: &ExtractOptions<'_>,
    ffmpeg: &[&OsStr],
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize, usize, &str, ExtractStatus, usize),
) -> Result<Option<Vec<ExtractResult>>, Box<dyn Error>> {
    let list = entries(options)?;
    mkdir(options.cache_dir)?;
    let height = resolved_height(options);
    let mut results = Vec::with_capacity(list.len());
    for (i, entry) in list.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let Some(result) = extract_one(entry, options, height, ffmpeg, cancel)? else {
            return Ok(None);
        };
        progress(i + 1, list.len(), &result.id, result.status, result.frames);
        results.push(result);
    }
    Ok(Some(results))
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
            scope: ExtractScope::All,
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
            scope: ExtractScope::All,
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

    #[test]
    fn work_variations_are_extracted_only_when_their_video_ships() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = dir.path().join("plugin");
        mkdir(&plugin.join("sidecars/gemini_chan")).unwrap();
        mkdir(&plugin.join("assets/videos")).unwrap();
        fs::write(
            plugin.join("sidecars/gemini_chan/actions.json"),
            r#"[{"id":"coding"},{"id":"reading"}]"#,
        )
        .unwrap();
        for id in ["coding", "coding_laptop", "running_console"] {
            fs::write(plugin.join(format!("assets/videos/{id}.webm")), b"v").unwrap();
        }
        let cache = dir.path().join("cache");
        let skins = dir.path().join("skins");
        let options = ExtractOptions {
            plugin_dir: &plugin,
            cache_dir: &cache,
            skin_packs_dir: &skins,
            fps: 24,
            width: 392,
            height: None,
            force: false,
            scope: ExtractScope::All,
        };
        let ids: Vec<_> = entries(&options)
            .unwrap()
            .into_iter()
            .map(|entry| entry.id)
            .collect();
        // `running_console` has a video but no parent action; `reading_scroll` has no video.
        assert_eq!(ids, ["coding", "reading", "coding_laptop"]);
    }

    #[test]
    fn a_manifest_without_source_details_is_stale_once_the_video_is_newer() {
        let fixture = Fixture::new();
        let options = fixture.options(DEFAULT_WIDTH);
        let dir = fixture.cache.join("a");
        mkdir(&dir).unwrap();
        fs::write(dir.join("001.png"), b"frame").unwrap();
        fs::write(
            dir.join(".manifest.json"),
            r#"{"version":2,"fps":24,"width":392,"height":252,"frames":["001.png"]}"#,
        )
        .unwrap();
        let video = fixture.plugin.join("assets/videos/a.webm");
        let stamp = |offset: i64| {
            let manifest = fs::metadata(dir.join(".manifest.json")).unwrap();
            let base = manifest.modified().unwrap();
            let step = Duration::from_secs(offset.unsigned_abs());
            let time = if offset < 0 { base - step } else { base + step };
            fs::File::options()
                .write(true)
                .open(&video)
                .unwrap()
                .set_modified(time)
                .unwrap();
        };
        let entry = &entries(&options).unwrap()[0];
        let reusable = || {
            let stat = SourceStat::from_metadata(&fs::metadata(&video).unwrap());
            reusable_frames(entry, &options, DEFAULT_HEIGHT, &stat)
        };
        stamp(-60);
        assert_eq!(reusable(), Some(1));
        stamp(60);
        assert_eq!(reusable(), None);
    }

    /// Writes one frame next to the output pattern (the last argument), then runs `tail`.
    fn fake_ffmpeg(tail: &str) -> Vec<String> {
        let script = format!("for last; do :; done; : > \"$(dirname \"$last\")/001.png\"; {tail}");
        vec!["sh".into(), "-c".into(), script, "ffmpeg".into()]
    }
    fn run_with(
        o: &ExtractOptions<'_>,
        command: &[String],
        cancel: &AtomicBool,
    ) -> Result<Option<Vec<ExtractResult>>, Box<dyn Error>> {
        let command: Vec<&OsStr> = command.iter().map(OsStr::new).collect();
        extract_all(o, &command, cancel, |_, _, _, _, _| {})
    }
    struct Fixture {
        dir: tempfile::TempDir,
        plugin: PathBuf,
        cache: PathBuf,
        skins: PathBuf,
    }
    impl Fixture {
        /// A plugin with actions `a` and `b` that both have a `WebM`, and `missing` without one.
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let plugin = dir.path().join("plugin");
            mkdir(&plugin.join("sidecars/gemini_chan")).unwrap();
            mkdir(&plugin.join("assets/videos")).unwrap();
            fs::write(
                plugin.join("sidecars/gemini_chan/actions.json"),
                r#"[{"id":"a"},{"id":"b"},{"id":"missing"}]"#,
            )
            .unwrap();
            for id in ["a", "b"] {
                fs::write(plugin.join(format!("assets/videos/{id}.webm")), b"webm").unwrap();
            }
            Self {
                cache: dir.path().join("frames-hq"),
                skins: dir.path().join("packs/skins"),
                plugin,
                dir,
            }
        }
        fn options(&self, width: u32) -> ExtractOptions<'_> {
            ExtractOptions {
                plugin_dir: &self.plugin,
                cache_dir: &self.cache,
                skin_packs_dir: &self.skins,
                fps: DEFAULT_FPS,
                width,
                height: None,
                force: false,
                scope: ExtractScope::All,
            }
        }
    }

    #[test]
    fn hq_preset_crops_the_standard_video_without_scaling() {
        assert_eq!((HQ_WIDTH, HQ_HEIGHT), (560, 360));
        assert_eq!(height_for_width(HQ_WIDTH), HQ_HEIGHT);
        assert_eq!(
            frame_transform(true, HQ_WIDTH, HQ_HEIGHT),
            "crop=560:360:40:0"
        );
        assert_eq!(
            frame_transform(true, DEFAULT_WIDTH, DEFAULT_HEIGHT),
            "crop=560:360:40:0,scale=392:252:flags=lanczos"
        );
        assert!(frame_transform(false, HQ_WIDTH, HQ_HEIGHT).starts_with("scale=560:360:"));
    }

    #[test]
    fn cache_ready_requires_every_existing_webm_to_be_reusable() {
        let f = Fixture::new();
        let hq = f.options(HQ_WIDTH);
        assert!(!is_cache_ready(&hq).unwrap(), "empty cache");
        let done = run_with(&hq, &fake_ffmpeg("exit 0"), &AtomicBool::new(false))
            .unwrap()
            .unwrap();
        assert_eq!(
            done.iter().map(|r| r.status).collect::<Vec<_>>(),
            [
                ExtractStatus::Extracted,
                ExtractStatus::Extracted,
                ExtractStatus::MissingWebm
            ]
        );
        assert!(
            is_cache_ready(&hq).unwrap(),
            "all existing entries extracted"
        );
        assert!(
            !is_cache_ready(&f.options(DEFAULT_WIDTH)).unwrap(),
            "mismatched dimensions"
        );

        fs::remove_dir_all(f.cache.join("b")).unwrap();
        assert!(!is_cache_ready(&hq).unwrap(), "missing action cache");
        run_with(&hq, &fake_ffmpeg("exit 0"), &AtomicBool::new(false)).unwrap();
        assert!(is_cache_ready(&hq).unwrap());

        let webm = f.plugin.join("assets/videos/a.webm");
        let later = fs::metadata(&webm).unwrap().modified().unwrap() + Duration::from_secs(5);
        fs::File::options()
            .write(true)
            .open(&webm)
            .unwrap()
            .set_modified(later)
            .unwrap();
        assert!(!is_cache_ready(&hq).unwrap(), "changed source mtime");
    }

    #[test]
    fn cache_ready_is_false_without_any_webm() {
        let f = Fixture::new();
        fs::remove_dir_all(f.plugin.join("assets/videos")).unwrap();
        assert!(!is_cache_ready(&f.options(HQ_WIDTH)).unwrap());
    }

    #[test]
    fn progress_reports_cached_and_missing_entries_too() {
        let f = Fixture::new();
        let hq = f.options(HQ_WIDTH);
        let command = fake_ffmpeg("exit 0");
        let command: Vec<&OsStr> = command.iter().map(OsStr::new).collect();
        extract_all(&hq, &command, &AtomicBool::new(false), |_, _, _, _, _| {}).unwrap();
        let mut seen = Vec::new();
        extract_all(
            &hq,
            &command,
            &AtomicBool::new(false),
            |done, total, id, status, _| {
                seen.push((done, total, id.to_owned(), status));
            },
        )
        .unwrap();
        assert_eq!(
            seen,
            [
                (1, 3, "a".to_owned(), ExtractStatus::Cached),
                (2, 3, "b".to_owned(), ExtractStatus::Cached),
                (3, 3, "missing".to_owned(), ExtractStatus::MissingWebm),
            ]
        );
    }

    #[test]
    fn preset_cancel_stops_before_the_first_entry() {
        let f = Fixture::new();
        let result = extract_webm_frames_with_cancel(
            &f.options(HQ_WIDTH),
            &AtomicBool::new(true),
            |_, _, _, _, _| panic!("no entry may start"),
        )
        .unwrap();
        assert!(result.is_none());
        assert!(!f.cache.join("a").exists());
    }

    #[test]
    fn cancel_while_ffmpeg_runs_kills_it_and_removes_the_partial_cache() {
        let f = Fixture::new();
        let cancel = AtomicBool::new(false);
        let pid_file = f.dir.path().join("pid");
        let command = fake_ffmpeg(&format!(
            "echo $$ > '{}'; exec sleep 30",
            pid_file.display()
        ));
        let started = std::time::Instant::now();
        let result = thread::scope(|scope| {
            scope.spawn(|| {
                while !pid_file.exists() {
                    thread::sleep(Duration::from_millis(10));
                }
                cancel.store(true, Ordering::Relaxed);
            });
            run_with(&f.options(HQ_WIDTH), &command, &cancel)
        })
        .unwrap();
        assert!(result.is_none());
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "child was not killed"
        );
        assert!(!f.cache.join("a").exists(), "partial cache left behind");
        let pid = fs::read_to_string(&pid_file).unwrap();
        assert!(
            !Path::new(&format!("/proc/{}", pid.trim())).exists(),
            "ffmpeg still running"
        );
        assert!(!is_cache_ready(&f.options(HQ_WIDTH)).unwrap());
    }

    #[test]
    fn failed_or_empty_ffmpeg_runs_leave_no_partial_cache() {
        let f = Fixture::new();
        let hq = f.options(HQ_WIDTH);
        let failed = run_with(
            &hq,
            &fake_ffmpeg("echo boom >&2; exit 1"),
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert_eq!(failed.to_string(), "ffmpeg failed: boom");
        assert!(!f.cache.join("a").exists());
        let empty = vec!["sh".into(), "-c".into(), "exit 0".into(), "ffmpeg".into()];
        let error = run_with(&hq, &empty, &AtomicBool::new(false)).unwrap_err();
        assert_eq!(error.to_string(), "ffmpeg produced 0 frames for a");
        assert!(!f.cache.join("a").exists());
    }

    #[test]
    fn wrapper_reports_only_extracted_entries() {
        let f = Fixture::new();
        let hq = f.options(HQ_WIDTH);
        run_with(&hq, &fake_ffmpeg("exit 0"), &AtomicBool::new(false)).unwrap();
        let results = extract_webm_frames(&hq, |_, _, _, _| panic!("nothing new")).unwrap();
        assert_eq!(results.len(), 3);
    }

    #[test]
    fn claude_and_duet_entries_use_their_own_cache_namespaces() {
        let f = Fixture::new();
        let claude = f.plugin.join("assets/characters/claude/videos");
        mkdir(&claude).unwrap();
        fs::write(claude.join("idle.webm"), b"v").unwrap();
        fs::write(claude.join("thinking_pace.webm"), b"v").unwrap();
        mkdir(&f.plugin.join("assets/duets")).unwrap();
        for name in ["highfive", "relief_claude", "unrelated"] {
            fs::write(f.plugin.join(format!("assets/duets/{name}.webm")), b"v").unwrap();
        }
        let pack = f.skins.join("ribbon");
        mkdir(&pack).unwrap();
        fs::write(pack.join("one.webm"), b"v").unwrap();
        fs::write(
            pack.join("pack.json"),
            r#"{"characterId":"claude","actions":{"idle":{"video":"one.webm"},"music":{"video":"one.webm"}}}"#,
        )
        .unwrap();
        let listed = |scope| {
            let options = ExtractOptions {
                scope,
                ..f.options(HQ_WIDTH)
            };
            entries(&options)
                .unwrap()
                .into_iter()
                .map(|entry| {
                    let cache = entry.cache.strip_prefix(&f.cache).unwrap();
                    (entry.id, cache.to_string_lossy().into_owned())
                })
                .collect::<Vec<_>>()
        };
        let row = |id: &str, cache: &str| (id.to_owned(), cache.to_owned());
        let claude = [
            row("claude/idle", "_characters/claude/idle"),
            row("claude/thinking_pace", "_characters/claude/thinking_pace"),
        ];
        let duets = [
            row("duets/highfive", "_duets/highfive"),
            row("duets/relief_claude", "_duets/relief_claude"),
        ];
        let skin = row("ribbon/idle", "_characters/claude/_skins/ribbon/idle");
        assert_eq!(
            listed(ExtractScope::Claude),
            [claude.to_vec(), vec![skin]].concat()
        );
        assert_eq!(listed(ExtractScope::Duets), duets);
        assert_eq!(
            listed(ExtractScope::Gemini),
            [row("a", "a"), row("b", "b"), row("missing", "missing")]
        );
        assert_eq!(listed(ExtractScope::All).len(), 3 + 2 + 2 + 1);
    }
}

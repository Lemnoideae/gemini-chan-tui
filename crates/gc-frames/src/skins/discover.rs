//! Skin pack discovery: `discoverSkinPacks` / `scanSkinPackDirectory` of the upstream
//! `scripts/asset-resolver.mjs` (plugin v1.2.0).
//!
//! A pack is ignored as a whole when any check fails. The upstream logger is not ported because
//! the TUI passes a no-op logger.

use std::collections::BTreeMap;
use std::fs::{self, FileType, Metadata, OpenOptions};
use std::io::Read as _;
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

use gc_core::json::{js_entries, parse_js_json};
use serde_json::{Map, Value};

use super::{SkinFile, SkinOverride, SkinPack};
use crate::characters::CharacterId;

const MANIFEST_LIMIT: u64 = 64 * 1024;
const MEDIA_LIMIT: u64 = 32 * 1024 * 1024;
const PERIODS: [&str; 4] = ["morning", "daytime", "evening", "late_night"];
/// Keys of `languages` in the upstream `sidecars/gemini_chan/i18n.mjs`.
const LANGUAGES: [&str; 4] = ["en", "zh", "zh-TW", "ja"];
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// Discovers the valid skin packs in `directories`, scanned in order.
///
/// A pack id found again in a later directory replaces the earlier pack but keeps its position,
/// as `Map.prototype.set` does. Within a directory, packs are ordered as
/// `localeCompare(name, 'en')` orders their ids. Missing or unreadable directories add nothing.
#[must_use]
pub fn discover_skin_packs(directories: &[&Path]) -> Vec<SkinPack> {
    let mut packs: Vec<SkinPack> = Vec::new();
    for directory in directories.iter().filter(|dir| !dir.as_os_str().is_empty()) {
        for pack in scan_directory(directory) {
            match packs.iter_mut().find(|known| known.id == pack.id) {
                Some(known) => *known = pack,
                None => packs.push(pack),
            }
        }
    }
    packs
}

fn scan_directory(directory: &Path) -> Vec<SkinPack> {
    let Some(root) = checked_root(directory) else {
        return Vec::new();
    };
    let Ok(listing) = list_directory(&root) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = listing
        .into_iter()
        .filter(|(id, kind)| {
            (kind.is_dir() || kind.is_symlink())
                && is_skin_selection(id)
                && id != "auto"
                && id != "default"
        })
        .map(|(id, _)| id)
        .collect();
    ids.sort_by_cached_key(|id| collation_key(id));
    ids.iter()
        .filter_map(|id| scan_pack(&root.join(id), id))
        .collect()
}

/// Resolves `directory` and rejects it when it or its parent is a symbolic link, or when it
/// resolves anywhere but below the resolved grandparent.
fn checked_root(directory: &Path) -> Option<PathBuf> {
    let root = fs::canonicalize(directory).ok()?;
    let parent = js_dirname(directory);
    let expected = fs::canonicalize(js_dirname(parent))
        .ok()?
        .join(js_basename(parent))
        .join(js_basename(directory));
    let is_link =
        |path: &Path| fs::symlink_metadata(path).map(|meta| meta.file_type().is_symlink());
    (root == expected && !is_link(parent).ok()? && !is_link(directory).ok()?).then_some(root)
}

/// `path.dirname`: `/` for the root and `.` for a bare name.
fn js_dirname(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if parent.as_os_str().is_empty() => Path::new("."),
        Some(parent) => parent,
        None => path,
    }
}

fn js_basename(path: &Path) -> &Path {
    path.file_name().map_or_else(|| Path::new(""), Path::new)
}

/// Lists a directory like `readdirSync(path, { withFileTypes: true })`, decoding names lossily.
fn list_directory(path: &Path) -> std::io::Result<Vec<(String, FileType)>> {
    fs::read_dir(path)?
        .map(|entry| {
            let entry = entry?;
            Ok((
                entry.file_name().to_string_lossy().into_owned(),
                entry.file_type()?,
            ))
        })
        .collect()
}

fn scan_pack(directory: &Path, id: &str) -> Option<SkinPack> {
    if fs::symlink_metadata(directory)
        .ok()?
        .file_type()
        .is_symlink()
        || fs::canonicalize(directory).ok()? != directory
    {
        return None;
    }
    let listing = list_directory(directory).ok()?;
    if !listing.iter().any(|(name, _)| name == "pack.json") {
        return None;
    }
    let mut files = BTreeMap::new();
    for (name, kind) in listing {
        if name == "__MACOSX" {
            continue;
        }
        if kind.is_dir() || kind.is_symlink() {
            return None;
        }
        if !is_skin_file_name(&name) {
            continue;
        }
        let path = directory.join(&name);
        let meta = skin_file(&path, MEDIA_LIMIT)?;
        files.insert(
            name,
            SkinFile {
                path,
                dev: meta.dev(),
                ino: meta.ino(),
            },
        );
    }
    let manifest = read_skin_file(&directory.join("pack.json"), MANIFEST_LIMIT)?;
    let manifest = parse_js_json(&String::from_utf8_lossy(&manifest))?;
    validate_pack(id, &manifest, files)
}

/// `skinFile`: a regular file with one link, within `limit`, whose path is already canonical.
fn skin_file(path: &Path, limit: u64) -> Option<Metadata> {
    let meta = fs::symlink_metadata(path).ok()?;
    (meta.is_file()
        && meta.nlink() == 1
        && meta.len() <= limit
        && fs::canonicalize(path).ok()? == path)
        .then_some(meta)
}

fn same_file(left: &Metadata, right: &Metadata) -> bool {
    left.dev() == right.dev() && left.ino() == right.ino()
}

/// `readSkinFile` without an expected identity: opens without following links or blocking on a
/// FIFO and rejects a file that changes between the checks and the read.
fn read_skin_file(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let checked = skin_file(path, limit)?;
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let opened = file.metadata().ok()?;
    let again = skin_file(path, limit)?;
    if !opened.is_file()
        || opened.nlink() != 1
        || opened.len() > limit
        || !same_file(&opened, &checked)
        || !same_file(&opened, &again)
    {
        return None;
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(opened.len())
        .read_to_end(&mut bytes)
        .ok()?;
    let after = file.metadata().ok()?;
    let complete = u64::try_from(bytes.len()).ok() == Some(opened.len());
    (complete && after.len() == opened.len() && after.nlink() == 1).then_some(bytes)
}

fn validate_pack(
    id: &str,
    manifest: &Value,
    files: BTreeMap<String, SkinFile>,
) -> Option<SkinPack> {
    // Destructuring `null` throws and any other non-object leaves `actions` undefined.
    let Value::Object(manifest) = manifest else {
        return None;
    };
    let id_value = Value::from(id);
    let name = manifest.get("name").unwrap_or(&id_value);
    let names_by_language = name.as_object();
    let fallback_name = match names_by_language {
        Some(names) => names
            .get("en")
            .filter(|en| !en.is_null())
            .unwrap_or(&id_value),
        None => name,
    };
    let name = valid_name(fallback_name)?;
    let names = match names_by_language {
        Some(names) => Some(validate_names(names)?),
        None => None,
    };
    let priority = match manifest.get("priority") {
        None => 0,
        Some(value) => safe_integer(value)?,
    };
    let period = match manifest.get("period") {
        None => None,
        Some(value) => Some(
            value
                .as_str()
                .filter(|period| PERIODS.contains(period))?
                .to_owned(),
        ),
    };
    let calendar = manifest.get("calendar");
    if let Some(calendar) = calendar {
        date_key(calendar.get("start"))?;
        date_key(calendar.get("end"))?;
    }
    let character = match manifest.get("characterId") {
        None => CharacterId::Gemini,
        Some(value) => CharacterId::parse(value.as_str()?)?,
    };
    let actions = manifest.get("actions")?.as_object()?;
    let auto_trigger = manifest.get("autoTrigger");
    if let Some(trigger) = auto_trigger {
        validate_auto_trigger(trigger)?;
    }
    let actions = js_entries(actions)
        .into_iter()
        // Upstream ignores overrides of actions the character has no art for.
        .filter(|(action, _)| character.lists_action(action))
        .map(|(action, value)| Some((action.clone(), validate_override(action, value, &files)?)))
        .collect::<Option<Vec<_>>>()?;
    Some(SkinPack {
        id: id.to_owned(),
        character,
        name: name.to_owned(),
        names,
        actions,
        auto_trigger: auto_trigger.cloned(),
        calendar: calendar.cloned(),
        period,
        priority,
        files,
    })
}

fn validate_names(names: &Map<String, Value>) -> Option<Vec<(String, String)>> {
    if names.is_empty() {
        return None;
    }
    js_entries(names)
        .into_iter()
        .map(|(language, label)| {
            LANGUAGES
                .contains(&language.as_str())
                .then_some(())
                .and_then(|()| Some((language.clone(), valid_name(label)?.to_owned())))
        })
        .collect()
}

fn validate_auto_trigger(trigger: &Value) -> Option<()> {
    let trigger = trigger.as_object()?;
    if let Some(slots) = trigger.get("routineSlots") {
        let all_periods = slots
            .as_array()?
            .iter()
            .all(|slot| slot.as_str().is_some_and(|slot| PERIODS.contains(&slot)));
        all_periods.then_some(())?;
    }
    if let Some(festivals) = trigger.get("festivals") {
        let all_ids = festivals
            .as_array()?
            .iter()
            .all(|festival| festival.as_str().is_some_and(is_override_key));
        all_ids.then_some(())?;
    }
    Some(())
}

fn validate_override(
    action: &str,
    value: &Value,
    files: &BTreeMap<String, SkinFile>,
) -> Option<SkinOverride> {
    // `override ?? {}` destructures `video` and `frames`; only an object can provide them.
    let fields = value.as_object();
    let video = fields.and_then(|fields| fields.get("video"));
    let frames = fields.and_then(|fields| fields.get("frames"));
    if !is_override_key(action) || (video.is_none() && frames.is_none()) {
        return None;
    }
    let media = |name: &Value, extension: &str| {
        name.as_str()
            .filter(|name| {
                is_skin_file_name(name) && name.ends_with(extension) && files.contains_key(*name)
            })
            .map(str::to_owned)
    };
    let video = match video {
        None => None,
        Some(video) => Some(media(video, ".webm")?),
    };
    let frames = match frames {
        None => None,
        Some(frames) => {
            let frames = frames.as_array().filter(|frames| !frames.is_empty())?;
            Some(
                frames
                    .iter()
                    .map(|frame| media(frame, ".png"))
                    .collect::<Option<Vec<_>>>()?,
            )
        }
    };
    Some(SkinOverride { video, frames })
}

/// `validName`: a string that is not blank after `String.prototype.trim` and has at most 100
/// UTF-16 code units.
fn valid_name(value: &Value) -> Option<&str> {
    value.as_str().filter(|name| {
        name.chars().any(|c| !is_js_whitespace(c)) && name.encode_utf16().count() <= 100
    })
}

/// JavaScript `WhiteSpace` and `LineTerminator` (what `trim` removes). Unlike
/// `char::is_whitespace`, it includes U+FEFF and excludes U+0085.
fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{B}' | '\u{C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `Number.isSafeInteger`.
fn safe_integer(value: &Value) -> Option<i64> {
    let x = value.as_f64()?;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "x is an integer within ±(2^53 - 1)"
    )]
    (x.is_finite() && x.fract() == 0.0 && x.abs() <= MAX_SAFE_INTEGER).then_some(x as i64)
}

/// `dateKey`: `MM-DD` naming a real day of the leap year 2000.
fn date_key(value: Option<&Value>) -> Option<()> {
    let text = value?.as_str()?;
    let bytes = text.as_bytes();
    if bytes.len() != 5 || bytes[2] != b'-' {
        return None;
    }
    let two_digits = |range: std::ops::Range<usize>| -> Option<u8> {
        let part = text.get(range)?;
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let (month, day) = (two_digits(0..2)?, two_digits(3..5)?);
    let days_in_month: u8 = match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (1..=days_in_month).contains(&day).then_some(())
}

/// `isSkinSelection` for pack ids: `[a-z0-9][a-z0-9_-]{0,39}`.
fn is_skin_selection(id: &str) -> bool {
    let bytes = id.as_bytes();
    (1..=40).contains(&bytes.len())
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes.iter().all(|&b| is_id_byte(b))
}

/// `^[a-z0-9_-]+$`, used for action ids and festival names.
fn is_override_key(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(is_id_byte)
}

/// `skinFilePattern`: `^[a-z0-9_-]+\.(?:webm|png)$`.
fn is_skin_file_name(name: &str) -> bool {
    name.split_once('.').is_some_and(|(stem, extension)| {
        is_override_key(stem) && matches!(extension, "webm" | "png")
    })
}

fn is_id_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
}

/// Sort key reproducing `localeCompare(…, 'en')` (ICU root collation) for pack ids: `_` before
/// `-`, then digits, then letters, compared character by character with prefixes first.
fn collation_key(id: &str) -> Vec<u8> {
    id.bytes()
        .map(|byte| match byte {
            b'_' => 0,
            b'-' => 1,
            b'0'..=b'9' => 2 + (byte - b'0'),
            _ => 12 + byte.saturating_sub(b'a'),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn collation_key_should_order_ids_like_locale_compare_en() {
        // Expected order produced by Node 26 `localeCompare(b, 'en')`.
        let mut ids = [
            "a-b", "a_b", "a0", "ab", "a", "a-", "a_", "a--", "a-0", "z9", "0a", "9", "10", "1-",
            "1_", "a9z", "aa",
        ];
        ids.sort_by_key(|id| collation_key(id));
        assert_eq!(
            ids,
            [
                "0a", "1_", "1-", "10", "9", "a", "a_", "a_b", "a-", "a--", "a-0", "a-b", "a0",
                "a9z", "aa", "ab", "z9"
            ]
        );
    }

    #[test]
    fn js_dirname_should_follow_node_path_dirname() {
        let cases =
            ["/a/b", "/a", "/", "a", "a/b", "/a/b/"].map(|path| js_dirname(Path::new(path)));
        assert_eq!(
            cases.map(Path::new),
            ["/a", "/", "/", ".", "a", "/a"].map(Path::new)
        );
    }

    #[test]
    fn date_key_should_accept_exactly_the_days_of_a_leap_year() {
        let accepted = (0..100)
            .flat_map(|month| (0..100).map(move |day| format!("{month:02}-{day:02}")))
            .filter(|key| date_key(Some(&Value::from(key.as_str()))).is_some())
            .count();
        assert_eq!(accepted, 366);
    }

    #[test]
    fn js_whitespace_should_match_string_trim() {
        // The 25 BMP code points Node 26 `trim` removes.
        let expected: Vec<u32> = vec![
            0x9, 0xA, 0xB, 0xC, 0xD, 0x20, 0xA0, 0x1680, 0x2000, 0x2001, 0x2002, 0x2003, 0x2004,
            0x2005, 0x2006, 0x2007, 0x2008, 0x2009, 0x200A, 0x2028, 0x2029, 0x202F, 0x205F, 0x3000,
            0xFEFF,
        ];
        let actual: Vec<u32> = (0..=0xFFFF_u32)
            .filter(|&code| char::from_u32(code).is_some_and(is_js_whitespace))
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn safe_integer_should_follow_number_is_safe_integer() {
        let values = [
            json!(1.0),
            json!(-3),
            json!(1.5),
            json!("1"),
            json!(9_007_199_254_740_992_u64),
            json!(1e3),
        ];
        assert_eq!(
            values.map(|v| safe_integer(&v)),
            [Some(1), Some(-3), None, None, None, Some(1000)]
        );
    }
}

//! `path.posix` functions, ported from Node v26 `lib/path.js` (`normalize`, `normalizeString`,
//! `basename` without a suffix, `extname`).
//!
//! Only `/` and `.` are significant and both are ASCII, so byte indices stand in for UTF-16
//! indices: every cut falls next to one of them. `normalizeString` compares segment lengths only
//! with 2 together with a check that the segment ends in `..`, which byte and UTF-16 lengths agree
//! on.

/// `path.posix.normalize`.
#[must_use]
pub fn posix_normalize(path: &str) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    let is_absolute = path.starts_with('/');
    let trailing_separator = path.ends_with('/');
    let mut out = normalize_string(path, !is_absolute);
    if out.is_empty() {
        return if is_absolute {
            "/"
        } else if trailing_separator {
            "./"
        } else {
            "."
        }
        .to_owned();
    }
    if trailing_separator {
        out.push('/');
    }
    if is_absolute {
        out.insert(0, '/');
    }
    out
}

/// `normalizeString(path, allowAboveRoot, '/', isPosixPathSeparator)`: resolves `.` and `..`
/// segments and collapses repeated separators.
fn normalize_string(path: &str, allow_above_root: bool) -> String {
    let bytes = path.as_bytes();
    let mut res = String::new();
    let mut last_segment_length = 0usize;
    // `lastSlash` starts at -1; stored plus one so it stays unsigned.
    let mut last_slash_plus_one = 0usize;
    let mut dots: i32 = 0;
    for i in 0..=bytes.len() {
        let is_separator = match bytes.get(i) {
            Some(&byte) => byte == b'/',
            // Past the end: stop if the last byte was a separator, else act as if one followed.
            None if bytes.last() == Some(&b'/') => break,
            None => true,
        };
        if is_separator {
            if last_slash_plus_one == i || dots == 1 {
                // Empty or `.` segment.
            } else if dots == 2 {
                if res.len() < 2 || last_segment_length != 2 || !res.ends_with("..") {
                    if res.len() > 2 {
                        match res.rfind('/') {
                            None => {
                                res.clear();
                                last_segment_length = 0;
                            }
                            Some(at) => {
                                res.truncate(at);
                                last_segment_length =
                                    res.rfind('/').map_or(res.len(), |p| res.len() - 1 - p);
                            }
                        }
                        last_slash_plus_one = i + 1;
                        dots = 0;
                        continue;
                    } else if !res.is_empty() {
                        res.clear();
                        last_segment_length = 0;
                        last_slash_plus_one = i + 1;
                        dots = 0;
                        continue;
                    }
                }
                if allow_above_root {
                    res.push_str(if res.is_empty() { ".." } else { "/.." });
                    last_segment_length = 2;
                }
            } else {
                let segment = &path[last_slash_plus_one..i];
                if !res.is_empty() {
                    res.push('/');
                }
                res.push_str(segment);
                last_segment_length = i - last_slash_plus_one;
            }
            last_slash_plus_one = i + 1;
            dots = 0;
        } else if bytes[i] == b'.' && dots != -1 {
            dots += 1;
        } else {
            dots = -1;
        }
    }
    res
}

/// `path.posix.basename(path)`: the last segment, ignoring trailing separators.
#[must_use]
pub fn posix_basename(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(at) => &trimmed[at + 1..],
        None => trimmed,
    }
}

/// `path.posix.extname(path)`: from the last `.` of the last segment, or empty when that segment
/// has no dot, starts with its only dot, or is `..`.
#[must_use]
pub fn posix_extname(path: &str) -> &str {
    let bytes = path.as_bytes();
    let mut start_dot: Option<usize> = None;
    let mut start_part = 0usize;
    let mut end: Option<usize> = None;
    let mut matched_slash = true;
    let mut pre_dot_state = 0i8;
    for i in (0..bytes.len()).rev() {
        let byte = bytes[i];
        if byte == b'/' {
            if !matched_slash {
                start_part = i + 1;
                break;
            }
            continue;
        }
        if end.is_none() {
            matched_slash = false;
            end = Some(i + 1);
        }
        if byte == b'.' {
            if start_dot.is_none() {
                start_dot = Some(i);
            } else if pre_dot_state != 1 {
                pre_dot_state = 1;
            }
        } else if start_dot.is_some() {
            pre_dot_state = -1;
        }
    }
    match (start_dot, end) {
        (Some(dot), Some(end))
            if pre_dot_state != 0
                && !(pre_dot_state == 1 && dot + 1 == end && dot == start_part + 1) =>
        {
            &path[dot..end]
        }
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_should_resolve_dot_segments() {
        assert_eq!(posix_normalize("/a/./b/../c//d/"), "/a/c/d/");
        assert_eq!(posix_normalize("../a/.."), "..");
        assert_eq!(posix_normalize("/.."), "/");
        assert_eq!(posix_normalize("a/"), "a/");
        assert_eq!(posix_normalize("./"), "./");
    }

    #[test]
    fn extname_and_basename_should_match_node() {
        assert_eq!(posix_extname(".env"), "");
        assert_eq!(posix_extname("a."), ".");
        assert_eq!(posix_extname("a.b.c"), ".c");
        assert_eq!(posix_extname(".."), "");
        assert_eq!(posix_basename("/a/b//"), "b");
        assert_eq!(posix_basename("/"), "");
    }
}

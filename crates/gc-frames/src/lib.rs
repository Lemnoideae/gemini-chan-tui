//! Frames for the companion: the action catalog ([`actions`]), skin packs ([`skins`]), frame cache
//! manifests ([`manifest`]), frame resolution ([`resolve`]), PNG decoding ([`decode`]), the
//! byte-bounded cache ([`cache`]), companion characters ([`characters`]) and the prefetch window ([`prefetch`]).

pub mod actions;
pub mod cache;
pub mod characters;
pub mod decode;
pub mod extract;
pub mod manifest;
pub mod prefetch;
pub mod resolve;
pub mod skins;

// Node path.join appends absolute-looking later segments and normalizes dot components.
fn js_join(base: &std::path::Path, segment: &str) -> std::path::PathBuf {
    normalize(&base.join(segment.trim_start_matches('/')))
}

fn normalize(joined: &std::path::Path) -> std::path::PathBuf {
    use std::path::{Component, PathBuf};
    let mut result = PathBuf::new();
    for part in joined.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if result.components().next_back() == Some(Component::ParentDir)
                    || (!result.pop() && !joined.is_absolute())
                {
                    result.push("..");
                }
            }
            _ => result.push(part.as_os_str()),
        }
    }
    if result.as_os_str().is_empty() {
        result.push(".");
    }
    result
}

#[cfg(test)]
mod path_tests {
    use super::*;
    #[test]
    fn js_join_appends_and_normalizes_later_paths() {
        assert_eq!(
            js_join(std::path::Path::new("/tmp/base"), "/other/../file"),
            std::path::PathBuf::from("/tmp/base/file")
        );
        assert_eq!(
            js_join(std::path::Path::new("../base"), "../../file"),
            std::path::PathBuf::from("../../file")
        );
    }
}

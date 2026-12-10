//! Frames for the companion: skin packs ([`skins`]), PNG decoding ([`decode`]), the byte-bounded
//! cache ([`cache`]) and the prefetch window ([`prefetch`]); later the frame cache manifests and
//! frame resolution.

pub mod cache;
pub mod decode;
pub mod prefetch;
pub mod skins;

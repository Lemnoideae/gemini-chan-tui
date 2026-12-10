//! Shared foundation of the Rust companion: where files live ([`paths`]) and how the runtime JSON
//! files are read and written so that the JavaScript implementation can keep sharing them
//! ([`json`]).

pub mod json;
pub mod paths;
pub mod runtime;

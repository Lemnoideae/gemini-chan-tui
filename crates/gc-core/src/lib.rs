//! Shared foundation of the Rust companion: where files live ([`paths`]), how the runtime JSON
//! files are read and written so that the JavaScript implementation can keep sharing them
//! ([`json`], [`runtime`]), how changes to them are noticed ([`watch`]), and the JavaScript semantics the
//! ported scripts depend on ([`js`]).

pub mod classify;
pub mod hook;
pub mod installer;
pub mod js;
pub mod json;
pub mod paths;
pub mod runtime;
pub mod statusline;
pub mod watch;

//! Engine-side configuration, source arbitration, parsers and standalone scheduling helpers.
//!
//! These pieces do not yet implement the companion engine's tick, controls or lifecycle.
pub mod config;
pub mod context;
pub mod controls;
pub mod docked_idle;
pub mod fast_scheduler;
pub mod files;
pub mod persist;
pub mod pure;
pub mod quota;
pub mod selection;
pub mod telemetry;

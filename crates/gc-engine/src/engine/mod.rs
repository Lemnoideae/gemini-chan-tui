//! Engine-side configuration, source arbitration, parsers and standalone scheduling helpers.
//!
//! The provisional companion module covers only part of the lifecycle.
pub mod companion;
pub mod config;
pub mod context;
pub mod controls;
pub mod docked_idle;
pub mod fast_scheduler;
pub mod files;
pub mod live_sources;
pub mod paths;
pub mod persist;
pub mod pure;
pub mod quota;
pub mod selection;
pub mod telemetry;
pub mod work_pipeline;

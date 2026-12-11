//! Deterministic engine interfaces for the P3 companion port.
//!
//! The engine owns one random source; controllers must borrow it rather than seed independent
//! generators. External observations are interfaces so trace fixtures need no host data.

pub mod clock;
pub mod engine;
pub mod l10n;
pub mod random;
pub mod snapshot;
pub mod sources;
pub mod upstream;

/// Shared frame types used by engine consumers.
pub use gc_frames as frames;

/// Engine-owned random stream. Each call corresponds to one JavaScript `Math.random()` call.
pub trait Rng {
    /// Returns the next random value in the half-open interval `[0, 1)`.
    fn next_f64(&mut self) -> f64;
}

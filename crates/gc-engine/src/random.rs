//! JavaScript-compatible Mulberry32 random stream.

use crate::Rng;

/// Deterministic 32-bit Mulberry generator. All arithmetic is wrapping.
#[derive(Clone, Debug)]
pub struct Mulberry32 {
    state: u32,
    calls: u64,
}
impl Mulberry32 {
    /// Starts the stream at `seed`.
    #[must_use]
    pub const fn new(seed: u32) -> Self {
        Self {
            state: seed,
            calls: 0,
        }
    }
    /// Counts consumed random values.
    #[must_use]
    pub const fn calls(&self) -> u64 {
        self.calls
    }
    /// Computes one unsigned word, identical to `tests/oracle/prng.mjs`.
    pub fn next_u32(&mut self) -> u32 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        self.calls = self.calls.saturating_add(1);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 0x3d));
        t ^ (t >> 14)
    }
}
impl Rng for Mulberry32 {
    fn next_f64(&mut self) -> f64 {
        f64::from(self.next_u32()) / 4_294_967_296.0
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mulberry_should_match_javascript_words_for_fixed_seeds() {
        for (seed, expected) in [
            (0, [1_144_304_738, 1_416_247, 958_946_056, 627_933_444]),
            (1, [2_693_262_067, 11_749_833, 2_265_367_787, 4_213_581_821]),
            (
                0xdead_beef,
                [4_043_151_706, 1_147_597_007, 3_315_858_022, 1_538_288_752],
            ),
        ] {
            let mut rng = Mulberry32::new(seed);
            for n in expected {
                assert_eq!(rng.next_u32(), n);
            }
            assert_eq!(rng.calls(), 4);
        }
    }
}

//! Frame renderers, the terminal cell buffer and the surrounding chrome.

pub mod cell_diff;
pub mod chrome;
pub mod halfblock;
pub mod kitty;

/// `Math.round`: halves go toward positive infinity.
fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

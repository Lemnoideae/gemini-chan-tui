//! Decoded frames limited to a prefetch window (master roadmap invariant M2).
//!
//! The window is the next `size` distinct frames from the current position of the playing clip,
//! continued with the head of the clip queued next. Frames outside the window are dropped when the
//! position moves, so the number of resident frames never exceeds `size`, and the byte budget of
//! the underlying [`ByteLru`] (M1) still applies.

use std::path::{Path, PathBuf};

use crate::cache::{ByteLru, Weighed};

/// Frames of the playing and the queued clip, decoded on demand within a window and a byte budget.
#[derive(Debug)]
pub struct FrameStore<V> {
    cache: ByteLru<PathBuf, V>,
    size: usize,
    window: Vec<PathBuf>,
    /// Heaviest frame loaded so far; prefetching stops when another one would not fit.
    largest: usize,
}

impl<V: Weighed> FrameStore<V> {
    /// Creates a store keeping at most `size` frames and `budget` bytes.
    #[must_use]
    pub fn new(budget: usize, size: usize) -> Self {
        Self {
            cache: ByteLru::new(budget),
            size,
            window: Vec::new(),
            largest: 0,
        }
    }

    /// Number of decoded frames held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.cache.len()
    }

    /// Whether no decoded frame is held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cache.is_empty()
    }

    /// Bytes held by decoded frames.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.cache.bytes()
    }

    /// The frames that may stay resident, current frame first.
    #[must_use]
    pub fn window(&self) -> &[PathBuf] {
        &self.window
    }

    /// Moves to `position` of `current` (wrapping) with `next` queued, and drops every frame
    /// outside the new window.
    pub fn advance(&mut self, current: &[PathBuf], position: usize, next: Option<&[PathBuf]>) {
        self.window = window(current, position, next, self.size);
        let window = &self.window;
        self.cache.retain(|path| window.contains(path));
    }

    /// Returns the current frame, decoding it with `load` when it is not resident. `None` when
    /// there is no current frame, `load` fails, or the frame is heavier than the whole budget.
    pub fn current(&mut self, load: impl FnOnce(&Path) -> Option<V>) -> Option<&V> {
        let path = self.window.first()?.clone();
        if !self.cache.contains(&path) {
            self.store(path.clone(), load(&path)?);
        }
        self.cache.get(&path)
    }

    /// Decodes the first frame of the window that is not resident. Returns `false` when every
    /// frame is resident, another frame would not fit the budget, or `load` fails.
    pub fn prefetch_one(&mut self, load: impl FnOnce(&Path) -> Option<V>) -> bool {
        if self.cache.bytes() + self.largest > self.cache.budget() {
            return false;
        }
        let Some(path) = self
            .window
            .iter()
            .find(|path| !self.cache.contains(path))
            .cloned()
        else {
            return false;
        };
        match load(&path) {
            Some(value) => self.store(path, value),
            None => false,
        }
    }

    fn store(&mut self, path: PathBuf, value: V) -> bool {
        self.largest = self.largest.max(value.weight());
        self.cache.insert(path, value)
    }
}

/// The next `size` distinct frames: `current` from `position` around to just before it, then
/// `next` from its start.
fn window(
    current: &[PathBuf],
    position: usize,
    next: Option<&[PathBuf]>,
    size: usize,
) -> Vec<PathBuf> {
    let start = if current.is_empty() {
        0
    } else {
        position % current.len()
    };
    let ahead = current[start..].iter().chain(&current[..start]);
    let mut window: Vec<PathBuf> = Vec::with_capacity(size);
    for path in ahead.chain(next.unwrap_or_default()) {
        if window.len() == size {
            break;
        }
        if !window.contains(path) {
            window.push(path.clone());
        }
    }
    window
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Blob(usize);

    impl Weighed for Blob {
        fn weight(&self) -> usize {
            self.0
        }
    }

    fn clip(action: &str, frames: usize) -> Vec<PathBuf> {
        (1..=frames)
            .map(|frame| PathBuf::from(format!("{action}/{frame:03}.png")))
            .collect()
    }

    #[test]
    fn window_should_wrap_then_continue_with_the_next_clip() {
        let current = clip("a", 4);
        let next = clip("b", 3);
        let names: Vec<_> = window(&current, 6, Some(&next), 6)
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                "a/003.png",
                "a/004.png",
                "a/001.png",
                "a/002.png",
                "b/001.png",
                "b/002.png"
            ]
        );
    }

    #[test]
    fn window_should_skip_repeated_frames() {
        let current = ["x.png", "y.png", "x.png"].map(PathBuf::from);
        assert_eq!(
            window(&current, 0, None, 8),
            ["x.png", "y.png"].map(PathBuf::from)
        );
    }

    #[test]
    fn store_should_keep_at_most_n_frames_while_cycling_37_actions() {
        // M2: play every frame of 37 actions, each queued as `next` before it plays, prefetching
        // the whole window at every step.
        const N: usize = 8;
        let actions: Vec<_> = (0..37)
            .map(|action| clip(&format!("action{action}"), 10 + action % 50))
            .collect();
        let mut store = FrameStore::new(16 * 1024 * 1024, N);
        let mut most = 0;
        let mut loads = 0;
        for (index, current) in actions.iter().enumerate() {
            let next = actions.get(index + 1).map(Vec::as_slice);
            for position in 0..current.len() {
                store.advance(current, position, next);
                assert!(store.current(|_| Some(Blob(395_136))).is_some());
                while store.prefetch_one(|_| {
                    loads += 1;
                    Some(Blob(395_136))
                }) {}
                most = most.max(store.len());
            }
        }
        assert!(
            most <= N && most > 1,
            "resident frames peaked at {most} (N = {N}), {loads} prefetches"
        );
    }

    #[test]
    fn prefetch_should_stop_when_the_budget_is_full() {
        let mut store = FrameStore::new(25, 8);
        store.advance(&clip("a", 8), 0, None);
        store.current(|_| Some(Blob(10)));
        let mut loads = 0;
        while store.prefetch_one(|_| {
            loads += 1;
            Some(Blob(10))
        }) {}
        assert_eq!((loads, store.len()), (1, 2));
    }

    #[test]
    fn current_should_not_reload_a_resident_frame() {
        let mut store = FrameStore::new(100, 4);
        store.advance(&clip("a", 2), 0, None);
        store.current(|_| Some(Blob(10)));
        assert!(
            store
                .current(|_| -> Option<Blob> { unreachable!("frame is resident") })
                .is_some()
        );
    }
}

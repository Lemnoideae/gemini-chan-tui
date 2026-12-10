//! A least-recently-used cache bounded by bytes (master roadmap invariant M1).
//!
//! The JavaScript renderers bound their caches by entry count, so memory grows with frame size.
//! Here every value reports its heap size and the cache evicts by total weight.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;

/// A value that knows how many bytes it keeps alive.
pub trait Weighed {
    /// Bytes held by the value, counted against the cache budget.
    fn weight(&self) -> usize;
}

/// A least-recently-used map whose values never weigh more than `budget` bytes in total.
#[derive(Debug)]
pub struct ByteLru<K, V> {
    budget: usize,
    bytes: usize,
    tick: u64,
    entries: HashMap<K, Entry<V>>,
    /// Keys by last use, oldest first.
    order: BTreeMap<u64, K>,
}

#[derive(Debug)]
struct Entry<V> {
    value: V,
    weight: usize,
    used: u64,
}

impl<K: Clone + Eq + Hash, V: Weighed> ByteLru<K, V> {
    /// Creates an empty cache that holds at most `budget` bytes.
    #[must_use]
    pub fn new(budget: usize) -> Self {
        Self {
            budget,
            bytes: 0,
            tick: 0,
            entries: HashMap::new(),
            order: BTreeMap::new(),
        }
    }

    /// The byte budget.
    #[must_use]
    pub fn budget(&self) -> usize {
        self.budget
    }

    /// Total weight of the cached values; never more than [`Self::budget`].
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Number of cached values.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the cache is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether `key` is cached, without marking it used.
    #[must_use]
    pub fn contains(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    /// Returns the value for `key` and marks it most recently used.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        let tick = self.next_tick();
        let entry = self.entries.get_mut(key)?;
        self.order.remove(&entry.used);
        self.order.insert(tick, key.clone());
        entry.used = tick;
        Some(&entry.value)
    }

    /// Inserts `value` as the most recently used entry, evicting the least recently used entries
    /// until it fits. A value heavier than the whole budget is not stored; returns whether the
    /// value was stored.
    pub fn insert(&mut self, key: K, value: V) -> bool {
        self.remove(&key);
        let weight = value.weight();
        if weight > self.budget {
            return false;
        }
        while self.bytes + weight > self.budget {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            if let Some(entry) = self.entries.remove(&oldest) {
                self.bytes -= entry.weight;
            }
        }
        let used = self.next_tick();
        self.order.insert(used, key.clone());
        self.entries.insert(
            key,
            Entry {
                value,
                weight,
                used,
            },
        );
        self.bytes += weight;
        true
    }

    /// Removes `key` and returns its value.
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let entry = self.entries.remove(key)?;
        self.order.remove(&entry.used);
        self.bytes -= entry.weight;
        Some(entry.value)
    }

    /// Keeps only the entries whose key satisfies `keep`.
    pub fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        let dropped: Vec<K> = self
            .entries
            .keys()
            .filter(|key| !keep(key))
            .cloned()
            .collect();
        for key in &dropped {
            self.remove(key);
        }
    }

    fn next_tick(&mut self) -> u64 {
        self.tick += 1;
        self.tick
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Blob(usize);

    impl Weighed for Blob {
        fn weight(&self) -> usize {
            self.0
        }
    }

    #[test]
    fn insert_should_keep_bytes_within_budget_for_1000_distinct_frames() {
        // M1: 1,000 distinct 392x252 RGBA frames against the TUI budget of 8 MiB.
        let mut cache = ByteLru::new(8 * 1024 * 1024);
        let mut worst = 0;
        for frame in 0..1000 {
            cache.insert(frame, Blob(392 * 252 * 4 + frame % 7));
            worst = worst.max(cache.bytes());
        }
        assert!(worst <= cache.budget(), "{worst} > {}", cache.budget());
    }

    #[test]
    fn insert_should_evict_the_least_recently_used_entry() {
        let mut cache = ByteLru::new(30);
        cache.insert("a", Blob(10));
        cache.insert("b", Blob(10));
        cache.insert("c", Blob(10));
        cache.get(&"a");
        cache.insert("d", Blob(10));
        assert_eq!(
            ["a", "b", "c", "d"].map(|key| cache.contains(&key)),
            [true, false, true, true]
        );
    }

    #[test]
    fn insert_should_reject_a_value_heavier_than_the_budget() {
        let mut cache = ByteLru::new(30);
        cache.insert("a", Blob(10));
        assert_eq!(
            (cache.insert("big", Blob(31)), cache.len(), cache.bytes()),
            (false, 1, 10)
        );
    }

    #[test]
    fn insert_should_replace_an_existing_key() {
        let mut cache = ByteLru::new(30);
        cache.insert("a", Blob(10));
        cache.insert("a", Blob(20));
        assert_eq!(
            (cache.len(), cache.bytes(), cache.get(&"a")),
            (1, 20, Some(&Blob(20)))
        );
    }

    #[test]
    fn retain_should_drop_keys_and_their_bytes() {
        let mut cache = ByteLru::new(100);
        for key in 0..10 {
            cache.insert(key, Blob(10));
        }
        cache.retain(|key| key % 2 == 0);
        assert_eq!(
            (cache.len(), cache.bytes(), cache.contains(&3)),
            (5, 50, false)
        );
    }
}

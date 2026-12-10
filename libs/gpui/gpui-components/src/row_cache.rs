//! row_cache: a per-row cache for long lists and logs, so a repaint rebuilds only the rows whose input changed.
//!
//! A host keys each row (an event id, a path, an agent's name) and hands its input (whatever the row is made from: a
//! record, a tuple of the fields it shows). [`RowCache::row`] returns what the row was built into last time when the
//! input is equal, and builds it again (the host's closure) only when the input is new or changed. A pass
//! ([`RowCache::begin`] .. [`RowCache::end`]) drops the rows the host no longer asked for, so the cache holds what is
//! listed and nothing else. [`Stats`] says what each pass built, reused and dropped: a gate asserts that an unchanged
//! repaint builds nothing and a one-row change builds one.
//!
//! Generic over the key, the input and the built row; no GPUI type, so a model layer (a view-model's rows, a table's
//! cells as `SharedString`s) and a view layer use it alike. The pattern is rmux's `row_cache.rs` (a cache keyed per
//! row, generic over the row type, rebuilt on a changed row), re-derived here; no code of it is in this file.

use std::collections::HashMap;
use std::hash::Hash;

/// What the cache did since the last [`RowCache::take_stats`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Rows built (new, or their input changed).
    pub built: u64,
    /// Rows handed back as they were.
    pub reused: u64,
    /// Rows dropped at a pass's end (not asked for in it).
    pub dropped: u64,
}

struct Slot<R, O> {
    input: R,
    out: O,
    pass: u64,
}

/// Rows keyed by `K`, each built from an input `R` into an `O`, rebuilt only when its input changes.
pub struct RowCache<K, R, O> {
    rows: HashMap<K, Slot<R, O>>,
    pass: u64,
    stats: Stats,
}

impl<K, R, O> Default for RowCache<K, R, O> {
    fn default() -> Self {
        RowCache {
            rows: HashMap::new(),
            pass: 0,
            stats: Stats::default(),
        }
    }
}

impl<K: Eq + Hash + Clone, R: PartialEq + Clone, O> RowCache<K, R, O> {
    /// An empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a pass: the rows asked for until [`RowCache::end`] are kept, the others dropped there.
    pub fn begin(&mut self) {
        self.pass += 1;
    }

    /// The row `key` built from `input`: the one built last time when `input` equals its input then, else built now
    /// by `build` (and kept).
    pub fn row(&mut self, key: &K, input: &R, build: impl FnOnce(&R) -> O) -> &O {
        let pass = self.pass;
        if let Some(slot) = self.rows.get_mut(key) {
            slot.pass = pass;
            if slot.input == *input {
                self.stats.reused += 1;
            } else {
                slot.out = build(input);
                slot.input = input.clone();
                self.stats.built += 1;
            }
            return &self.rows[key].out;
        }
        self.stats.built += 1;
        let out = build(input);
        self.rows.insert(
            key.clone(),
            Slot {
                input: input.clone(),
                out,
                pass,
            },
        );
        &self.rows[key].out
    }

    /// Ends a pass: drops every row not asked for since [`RowCache::begin`]; returns how many.
    pub fn end(&mut self) -> usize {
        let pass = self.pass;
        let before = self.rows.len();
        self.rows.retain(|_, slot| slot.pass == pass);
        let dropped = before - self.rows.len();
        self.stats.dropped += dropped as u64;
        dropped
    }

    /// The rows held.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether no row is held.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The counts since the last call, and a fresh start.
    pub fn take_stats(&mut self) -> Stats {
        std::mem::take(&mut self.stats)
    }

    /// The counts so far.
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Forgets every row (a host whose rows' meaning changed: another table, another time base).
    pub fn clear(&mut self) {
        self.rows.clear();
    }
}

#[cfg(test)]
#[path = "row_cache_tests.rs"]
mod tests;

//! Which of a grid's cells changed since the last upload, in chunks of [`CHUNK`] cells: a frame uploads only the chunks
//! that hold a changed cell, neighbouring chunks merged into one write, and nothing at all when no cell changed. After
//! beamterm's `dirty_regions.rs` (MIT, Copyright (c) 2025 Adrian Papari): a bit a chunk and a drain into contiguous
//! runs. Re-derived with a bit for every chunk (beamterm folds chunk 64 onto chunk 0, so a large grid uploads more than
//! it must) and a smaller chunk, so an 80 x 24 grid has eight to choose from.

use std::ops::Range;

/// Cells a chunk holds: 256 cells, 2 KiB of instances.
pub const CHUNK: usize = 256;

/// The changed chunks of a grid of `cells` cells.
#[derive(Clone, Debug)]
pub struct DirtyChunks {
    bits: Vec<u64>,
    cells: usize,
}

impl DirtyChunks {
    pub fn new(cells: usize) -> DirtyChunks {
        DirtyChunks {
            bits: vec![0; cells.div_ceil(CHUNK).div_ceil(64)],
            cells,
        }
    }

    /// The grid's cells.
    pub fn cells(&self) -> usize {
        self.cells
    }

    /// No chunk changed.
    pub fn is_clean(&self) -> bool {
        self.bits.iter().all(|w| *w == 0)
    }

    /// Cell `i` changed (a cell past the grid is ignored).
    pub fn mark(&mut self, i: usize) {
        if i < self.cells {
            let chunk = i / CHUNK;
            self.bits[chunk / 64] |= 1 << (chunk % 64);
        }
    }

    /// Every cell changed (a new grid, a new atlas).
    pub fn mark_all(&mut self) {
        let chunks = self.cells.div_ceil(CHUNK);
        for (k, w) in self.bits.iter_mut().enumerate() {
            let left = chunks - k * 64;
            *w = if left >= 64 {
                u64::MAX
            } else {
                (1 << left) - 1
            };
        }
    }

    /// The changed cells as the fewest contiguous runs of whole chunks (the last ends at the last cell), ascending;
    /// clears every mark.
    pub fn drain(&mut self) -> Vec<Range<usize>> {
        let mut runs: Vec<Range<usize>> = Vec::new();
        for (k, w) in self.bits.iter_mut().enumerate() {
            let mut bits = std::mem::take(w);
            while bits != 0 {
                let chunk = k * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                let (start, end) = (chunk * CHUNK, ((chunk + 1) * CHUNK).min(self.cells));
                match runs.last_mut() {
                    Some(run) if run.end == start => run.end = end,
                    _ => runs.push(start..end),
                }
            }
        }
        runs
    }
}

#[cfg(test)]
#[path = "dirty_tests.rs"]
mod tests;

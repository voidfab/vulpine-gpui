//! The dirty chunks drain into the fewest uploads that cover every changed cell, and nothing once drained.

use super::*;

fn drained(d: &mut DirtyChunks) -> Vec<(usize, usize)> {
    d.drain().into_iter().map(|r| (r.start, r.end)).collect()
}

#[test]
fn a_new_grid_is_clean_and_drains_nothing() {
    let mut d = DirtyChunks::new(80 * 24);
    assert!(d.is_clean());
    assert!(drained(&mut d).is_empty());
}

#[test]
fn one_cell_uploads_its_chunk_only() {
    let mut d = DirtyChunks::new(80 * 24);
    d.mark(42);
    assert!(!d.is_clean());
    assert_eq!(drained(&mut d), vec![(0, CHUNK)]);
    d.mark(CHUNK * 3 + 7);
    assert_eq!(drained(&mut d), vec![(CHUNK * 3, CHUNK * 4)]);
}

#[test]
fn neighbouring_chunks_merge_into_one_upload() {
    let mut d = DirtyChunks::new(10_000);
    d.mark(10);
    d.mark(CHUNK + 10);
    d.mark(2 * CHUNK + 10);
    assert_eq!(drained(&mut d), vec![(0, 3 * CHUNK)]);
}

#[test]
fn separated_chunks_are_separate_uploads() {
    let mut d = DirtyChunks::new(10_000);
    d.mark(0);
    d.mark(5 * CHUNK);
    assert_eq!(drained(&mut d), vec![(0, CHUNK), (5 * CHUNK, 6 * CHUNK)]);
}

#[test]
fn the_last_chunk_ends_at_the_last_cell() {
    let cells = 80 * 24;
    let mut d = DirtyChunks::new(cells);
    d.mark(cells - 1);
    let last = (cells - 1) / CHUNK * CHUNK;
    assert_eq!(drained(&mut d), vec![(last, cells)]);
}

#[test]
fn every_chunk_marked_is_one_upload_of_the_whole_grid() {
    let mut d = DirtyChunks::new(80 * 24);
    d.mark_all();
    assert_eq!(drained(&mut d), vec![(0, 80 * 24)]);
    assert!(d.is_clean(), "the drain clears");
    assert!(drained(&mut d).is_empty());
}

#[test]
fn a_grid_past_sixty_four_chunks_never_aliases() {
    // beamterm's mask is one u64 and aliases chunk 64 onto chunk 0; this one keeps a bit for every chunk.
    let cells = 100 * CHUNK + 5;
    let mut d = DirtyChunks::new(cells);
    d.mark(70 * CHUNK + 1);
    assert_eq!(drained(&mut d), vec![(70 * CHUNK, 71 * CHUNK)]);
    d.mark(cells - 1);
    assert_eq!(drained(&mut d), vec![(100 * CHUNK, cells)]);
}

#[test]
fn a_cell_past_the_grid_is_ignored() {
    let mut d = DirtyChunks::new(100);
    d.mark(100);
    d.mark(usize::MAX);
    assert!(d.is_clean());
}

#[test]
fn every_marked_cell_is_covered_and_no_upload_is_clean_property() {
    // Any set of cells: every one lies in a drained range, ranges are disjoint and ascending, and each range is
    // whole chunks of which every one held a marked cell.
    let cells = 80 * 24;
    let mut state = 0x2545_f491u32;
    for _ in 0..200 {
        let mut d = DirtyChunks::new(cells);
        let mut marked = Vec::new();
        for _ in 0..(state % 9) {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let i = state as usize % cells;
            d.mark(i);
            marked.push(i);
        }
        let ranges = drained(&mut d);
        for i in &marked {
            assert!(
                ranges.iter().any(|(a, b)| a <= i && i < b),
                "{i} in {ranges:?}"
            );
        }
        for w in ranges.windows(2) {
            assert!(
                w[0].1 < w[1].0,
                "disjoint, ascending and not touching: {ranges:?}"
            );
        }
        for (a, b) in &ranges {
            for chunk in (*a..*b).step_by(CHUNK) {
                assert!(
                    marked.iter().any(|i| i / CHUNK == chunk / CHUNK),
                    "chunk {chunk} uploaded with nothing in it"
                );
            }
        }
        state = state.wrapping_add(0x9e37_79b9);
    }
}

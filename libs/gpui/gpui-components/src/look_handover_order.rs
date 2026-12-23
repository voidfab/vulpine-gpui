//! Cell ordering and pixel steps for a hand-over.

use super::{cellfx, feistel, Pass, Spread, PIXELIZE_STEPS, SEED};

/// Each of `n` cells' rank in `order` over a `cols` x `rows` grid of square cells: the Feistel permutation for the
/// shuffle (any size), cellfx's ranks for a shape (a grid past u16 cells a side falls back to the Feistel order).
pub(super) fn order_ranks(order: &Spread, n: u32, cols: u32, rows: u32) -> Vec<u32> {
    let seed = match *order {
        Spread::Shuffle { seed, .. } => seed,
        _ => match (u16::try_from(cols), u16::try_from(rows)) {
            (Ok(c), Ok(r)) => return cellfx::ranks(order, cellfx::Grid::square(c, r)),
            _ => SEED,
        },
    };
    (0..n).map(|i| feistel(i, n, seed)).collect()
}

/// The dissolve's ranks for a directed pass over `n` cells in `cols` columns: each cell keyed by its distance from the
/// left edge in columns (0.6) and its place in the order (0.4; the Feistel place unless a shape was picked), ranked;
/// reversed going back (it leaned from the trailing, right edge forward).
pub(super) fn leaning(n: u32, cols: u32, pass: Pass, placed: &[u32]) -> Vec<u32> {
    let span = cols.saturating_sub(1).max(1) as f32;
    let key = |i: u32| {
        let from_left = (i % cols) as f32 / span;
        0.6 * from_left + 0.4 * placed[i as usize] as f32 / n as f32
    };
    let mut order: Vec<u32> = (0..n).collect();
    order.sort_by(|a, b| key(*a).total_cmp(&key(*b)).then(a.cmp(b)));
    let mut ranks = vec![0; n as usize];
    for (rank, cell) in order.into_iter().enumerate() {
        ranks[cell as usize] = match pass {
            Pass::Backward => n - 1 - rank as u32,
            _ => rank as u32,
        };
    }
    ranks
}

/// The pixelize at `progress`: the block's size as a power of two of the cell (0 to 3) and the veil's strength
/// (1/6 to 1), both stepped [`PIXELIZE_STEPS`] times over the hand-over and the same going out as coming in.
pub fn pixelize_step(progress: f32) -> (u32, f32) {
    let steps = PIXELIZE_STEPS;
    let step = ((progress.clamp(0.0, 1.0) * steps as f32) as u32).min(steps - 1);
    let half = steps / 2;
    let tri = if step < half { step } else { steps - 1 - step };
    ((tri * 4 / half).min(3), (tri + 1) as f32 / half as f32)
}

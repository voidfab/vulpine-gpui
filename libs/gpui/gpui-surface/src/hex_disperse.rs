//! Non-uniform dispersion orders for honeycomb transitions.
//!
//! Each [`Algorithm`] turns a set of cells into one delay per cell in `0..=1` (0 moves first, 1 last), the same
//! contract as [`crate::hex::reveal`], so any of them drives any staggered move. They are pure and seeded: the same
//! cells, layout and [`Params`] give the same delays on every run and target, and a different seed gives a different
//! but equally shaped field. No renderer and no GPUI type: a painter asks for the delays once per transition and
//! spreads them over its own clock.
//!
//! What makes them read as non-uniform, by algorithm:
//!
//! - [`Algorithm::Ripple`] is the baseline: hex distance from the ignition, a perfect expanding hexagon.
//! - [`Algorithm::Eikonal`] is a wavefront over a noise cost field: Dijkstra's shortest arrival time on the hex graph,
//!   where crossing a cell costs what a fractal noise says. The front races down the cheap valleys and stalls on the
//!   ridges, so its outline is organic and its speed changes as it goes. (Technique reference: the eikonal equation
//!   solved on a graph, as in fast-marching and Dijkstra distance fields; the code is written here.)
//! - [`Algorithm::Flow`] is a sweep through a domain-warped plane: each cell's position is pushed by two fractal noise
//!   fields before it is projected on the sweep direction, so the straight front bends into tongues and eddies.
//!   (Technique reference: Inigo Quilez's "domain warping" article, <https://iquilezles.org/articles/warp/>.)
//! - [`Algorithm::Infection`] is first-passage percolation from several ignition points: Dijkstra again, but every
//!   edge's crossing time is an independent heavy-tailed random draw, so each colony grows a ragged rim, colonies
//!   merge where they meet, and a few cells are left as stragglers that fill in last (an Eden-growth / infection look).
//! - [`Algorithm::Shatter`] is a Voronoi partition into shards: every shard moves almost as one piece, the shards in
//!   order of their seed's distance from the ignition with a jitter, so the pane breaks rather than flows.
//! - [`Algorithm::Percolation`] is invasion percolation: from the ignition, the open cluster always takes the
//!   boundary cell with the lowest random threshold, so it advances in fingers and leaves pockets that fill late.
//! - [`Algorithm::Scan`] is a scanning sweep with per-cell jitter, rows that lag like a dropped scanline, and dropout
//!   cells that miss the pass and land at the end.
//! - [`Algorithm::Swarm`] is a nanoswarm assembly: a loose center-out order mixed with hashed noise; its painter
//!   flickers each cell through the states before it locks ([`Algorithm::flickers`]).

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use crate::hex::{reveal, Hex, Layout};

/// A dispersion order, one per row of the picker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Algorithm {
    /// The uniform ripple: hex distance from the ignition (the baseline every other one is judged against).
    Ripple,
    /// A wavefront over a noise cost field (Dijkstra arrival time): races down channels, stalls on ridges.
    #[default]
    Eikonal,
    /// A sweep through a domain-warped plane: tongues and eddies.
    Flow,
    /// Several ignition points spreading with random crossing times, merging, with stragglers.
    Infection,
    /// Voronoi shards that move as pieces.
    Shatter,
    /// Invasion percolation: fingers and late pockets.
    Percolation,
    /// A scanning sweep with per-cell jitter, lagging rows and dropouts.
    Scan,
    /// A nanoswarm assembly: loose order, cells flicker before they lock.
    Swarm,
}

impl Algorithm {
    /// Every algorithm, in the order a picker shows them (the baseline first).
    pub const ALL: [Algorithm; 8] = [
        Algorithm::Ripple,
        Algorithm::Eikonal,
        Algorithm::Flow,
        Algorithm::Infection,
        Algorithm::Shatter,
        Algorithm::Percolation,
        Algorithm::Scan,
        Algorithm::Swarm,
    ];

    /// The algorithm's key (a control word, a capture's name).
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Algorithm::Ripple => "ripple",
            Algorithm::Eikonal => "eikonal",
            Algorithm::Flow => "flow",
            Algorithm::Infection => "infection",
            Algorithm::Shatter => "shatter",
            Algorithm::Percolation => "percolation",
            Algorithm::Scan => "scan",
            Algorithm::Swarm => "swarm",
        }
    }

    /// The algorithm's name in words.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Algorithm::Ripple => "Ripple",
            Algorithm::Eikonal => "Wavefront",
            Algorithm::Flow => "Flow",
            Algorithm::Infection => "Infection",
            Algorithm::Shatter => "Shatter",
            Algorithm::Percolation => "Percolation",
            Algorithm::Scan => "Scan",
            Algorithm::Swarm => "Nanoswarm",
        }
    }

    /// The algorithm a key names.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Algorithm> {
        Algorithm::ALL.into_iter().find(|a| a.key() == key)
    }

    /// Whether a painter should flicker this order's cells through their states before they lock.
    #[must_use]
    pub fn flickers(self) -> bool {
        self == Algorithm::Swarm
    }
}

/// What every algorithm may read: a seed and where it starts. Algorithms that need no ignition ignore it; those that
/// need one and get none start at the cells' middle (Infection seeds three of its own).
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub seed: u32,
    /// Where the move starts (a click, a control): cells, in the caller's grid.
    pub ignitions: Vec<Hex>,
    /// The sweep direction of Flow and Scan, radians (0 sweeps left to right).
    pub angle: f32,
}

impl Default for Params {
    fn default() -> Params {
        Params {
            seed: 7,
            ignitions: Vec::new(),
            angle: 0.35,
        }
    }
}

/// One delay per cell of `cells` (0 first, 1 last) for `algorithm`.
#[must_use]
pub fn order(algorithm: Algorithm, cells: &[Hex], layout: &Layout, params: &Params) -> Vec<f32> {
    if cells.is_empty() {
        return Vec::new();
    }
    let starts = || {
        if params.ignitions.is_empty() {
            vec![middle(cells)]
        } else {
            params.ignitions.clone()
        }
    };
    match algorithm {
        Algorithm::Ripple => ripple(cells, &starts()),
        Algorithm::Eikonal => {
            let cost = cost_field(cells, layout, params.seed);
            eikonal(cells, &starts(), &cost)
        }
        Algorithm::Flow => flow(cells, layout, params.angle, params.seed),
        Algorithm::Infection => {
            let seeds = if params.ignitions.is_empty() {
                scattered(cells, 3, params.seed)
            } else {
                params.ignitions.clone()
            };
            infection(cells, &seeds, params.seed)
        }
        Algorithm::Shatter => shatter(cells, layout, starts()[0], params.seed),
        Algorithm::Percolation => percolation(cells, &starts(), params.seed),
        Algorithm::Scan => scan(cells, layout, params.angle, params.seed),
        Algorithm::Swarm => swarm(cells, &starts(), params.seed),
    }
}

// ------------------------------------------------------------------------------------------------ the algorithms

/// Hex distance from the nearest ignition, scaled to `0..=1`.
#[must_use]
pub fn ripple(cells: &[Hex], ignitions: &[Hex]) -> Vec<f32> {
    let d: Vec<f32> = cells
        .iter()
        .map(|c| ignitions.iter().map(|i| c.distance(*i)).min().unwrap_or(0) as f32)
        .collect();
    normalize(&d)
}

/// The cost of crossing each cell: a two-octave fractal noise over the cells' centers (in cells, so the field has the
/// same shape at any cell size), stretched to the cells' own range and curved so the cheap valleys cost a sixteenth of
/// the ridges.
#[must_use]
pub fn cost_field(cells: &[Hex], layout: &Layout, seed: u32) -> Vec<f32> {
    let pitch = layout.pitch().0.max(f32::EPSILON);
    let raw: Vec<f32> = cells
        .iter()
        .map(|&c| {
            let (x, y) = layout.center(c);
            fbm(x / pitch / 7.0, y / pitch / 7.0, seed, 3)
        })
        .collect();
    normalize(&raw)
        .into_iter()
        .map(|n| 0.25 + 3.75 * n.powf(2.2))
        .collect()
}

/// Shortest arrival time from `ignitions` over the hex graph, crossing an edge at the mean of its two cells' `cost`
/// (Dijkstra; an eikonal front on the graph), scaled to `0..=1`. Cells no path reaches move last; a cell with no
/// `cost` entry costs 1.
#[must_use]
pub fn eikonal(cells: &[Hex], ignitions: &[Hex], cost: &[f32]) -> Vec<f32> {
    let at = |i: usize| cost.get(i).copied().unwrap_or(1.0);
    let arrival = dijkstra(cells, ignitions, |a, b| 0.5 * (at(a) + at(b)));
    normalize(&arrival)
}

/// A sweep at `angle` through a plane pushed about by two fractal noise fields (domain warping), scaled to `0..=1`.
#[must_use]
pub fn flow(cells: &[Hex], layout: &Layout, angle: f32, seed: u32) -> Vec<f32> {
    let pitch = layout.pitch().0.max(f32::EPSILON);
    let (dx, dy) = (angle.cos(), angle.sin());
    let along: Vec<f32> = cells
        .iter()
        .map(|&c| {
            let (x, y) = layout.center(c);
            let (px, py) = (x / pitch, y / pitch);
            // Two warps (q, then r through q), each up to ±7 cells: enough to fold a straight front into tongues.
            let s = 1.0 / 9.0;
            let qx = fbm(px * s + 1.7, py * s + 9.2, seed, 3) - 0.5;
            let qy = fbm(px * s + 8.3, py * s + 2.8, seed ^ 0x51, 3) - 0.5;
            let rx = fbm(
                (px + 8.0 * qx) * s + 5.2,
                (py + 8.0 * qy) * s + 1.3,
                seed ^ 0xa3,
                3,
            ) - 0.5;
            let ry = fbm(
                (px + 8.0 * qx) * s + 3.1,
                (py + 8.0 * qy) * s + 7.7,
                seed ^ 0xc7,
                3,
            ) - 0.5;
            let (wx, wy) = (px + 14.0 * rx, py + 14.0 * ry);
            wx * dx + wy * dy
        })
        .collect();
    normalize(&along)
}

/// The share of cells that miss their colony's pass and fill in at the end.
pub const STRAGGLERS: f32 = 0.03;

/// First-passage percolation from `ignitions`: each edge's crossing time is a heavy-tailed random draw (the square of an
/// exponential), so colonies grow ragged rims and merge where they meet; a few cells straggle and land in the last
/// quarter. Scaled to `0..=1`.
#[must_use]
pub fn infection(cells: &[Hex], ignitions: &[Hex], seed: u32) -> Vec<f32> {
    let arrival = dijkstra(cells, ignitions, |a, b| {
        let (lo, hi) = if cells[a] <= cells[b] {
            (cells[a], cells[b])
        } else {
            (cells[b], cells[a])
        };
        let u = unit(reveal::hash(lo, seed ^ reveal::hash(hi, 0x1f)));
        let e = -(u.max(1e-6)).ln();
        e * e
    });
    let mut d = normalize(&arrival);
    for (c, v) in cells.iter().zip(d.iter_mut()) {
        let h = unit(reveal::hash(*c, seed ^ 0x5717));
        if h < STRAGGLERS && *v > 0.0 {
            // A straggler lands between three quarters and the end, whatever its colony did.
            *v = v.max(0.75 + 0.25 * unit(reveal::hash(*c, seed ^ 0x5718)));
        }
    }
    d
}

/// Voronoi shards: about one seed per forty cells (8 to 40), every cell in its nearest seed's shard. A shard's delay is
/// its seed's distance from `focus` with a jitter; inside a shard the cells spread over a tenth of the move, nearest the
/// seed first, so each shard moves as a piece. Scaled to `0..=1`.
#[must_use]
pub fn shatter(cells: &[Hex], layout: &Layout, focus: Hex, seed: u32) -> Vec<f32> {
    let count = (cells.len() / 40).clamp(8, 40).min(cells.len());
    let sites = scattered(cells, count, seed ^ 0x5a);
    let points: Vec<(f32, f32)> = sites.iter().map(|&s| layout.center(s)).collect();
    let (fx, fy) = layout.center(focus);
    let reach = points
        .iter()
        .map(|&(x, y)| (x - fx).hypot(y - fy))
        .fold(f32::EPSILON, f32::max);
    let site_delay: Vec<f32> = points
        .iter()
        .zip(&sites)
        .map(|(&(x, y), &s)| {
            0.82 * (x - fx).hypot(y - fy) / reach + 0.08 * unit(reveal::hash(s, seed ^ 0x77))
        })
        .collect();
    let mut shard_radius = vec![f32::EPSILON; sites.len()];
    let owner: Vec<(usize, f32)> = cells
        .iter()
        .map(|&c| {
            let (x, y) = layout.center(c);
            let (i, d) = points
                .iter()
                .enumerate()
                .map(|(i, &(sx, sy))| (i, (x - sx).hypot(y - sy)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((0, 0.0));
            shard_radius[i] = shard_radius[i].max(d);
            (i, d)
        })
        .collect();
    let raw: Vec<f32> = owner
        .iter()
        .map(|&(i, d)| site_delay[i] + 0.1 * d / shard_radius[i])
        .collect();
    normalize(&raw)
}

/// Invasion percolation from `ignitions`: every cell draws a random threshold, and the open cluster always takes the
/// boundary cell with the lowest one next. A cell's delay is when it was taken, as a share of all cells (so the pace is
/// even and the shape is all fingers and pockets).
#[must_use]
pub fn percolation(cells: &[Hex], ignitions: &[Hex], seed: u32) -> Vec<f32> {
    let index = index_of(cells);
    let n = cells.len();
    let threshold = |i: usize| unit(reveal::hash(cells[i], seed ^ 0x9e3));
    let mut taken = vec![false; n];
    let mut queued = vec![false; n];
    let mut heap = BinaryHeap::new();
    for i in ignitions.iter().filter_map(|h| index.get(h)) {
        if !queued[*i] {
            queued[*i] = true;
            heap.push(Next(0.0, *i));
        }
    }
    if heap.is_empty() {
        heap.push(Next(0.0, 0));
        queued[0] = true;
    }
    let mut order = vec![1.0; n];
    let mut rank = 0usize;
    let last = (n.max(2) - 1) as f32;
    while rank < n {
        let Some(Next(_, i)) = heap.pop() else {
            // A part no cluster reaches (cells not joined to the rest) starts from its own first cell.
            let Some(next) = (0..n).find(|i| !taken[*i] && !queued[*i]) else {
                break;
            };
            queued[next] = true;
            heap.push(Next(0.0, next));
            continue;
        };
        if taken[i] {
            continue;
        }
        taken[i] = true;
        order[i] = rank as f32 / last;
        rank += 1;
        for nb in cells[i].neighbors() {
            if let Some(&j) = index.get(&nb)
                && !queued[j]
            {
                queued[j] = true;
                heap.push(Next(threshold(j), j));
            }
        }
    }
    order
}

/// The share of rows that lag the sweep, and how far (a share of the move).
pub const SCAN_LAG_ROWS: f32 = 0.18;
pub const SCAN_LAG: f32 = 0.07;
/// The share of cells that drop out of the pass and land at the end.
pub const SCAN_DROPOUTS: f32 = 0.04;

/// A straight sweep at `angle` with a jitter of ±2.5 % per cell, a share of rows lagging like a dropped scanline, and
/// dropout cells that miss the pass and land in the last tenth. Scaled to `0..=1`.
#[must_use]
pub fn scan(cells: &[Hex], layout: &Layout, angle: f32, seed: u32) -> Vec<f32> {
    let base = reveal::sweep(cells, layout, angle);
    let raw: Vec<f32> = cells
        .iter()
        .zip(base)
        .map(|(&c, b)| {
            let jitter = (unit(reveal::hash(c, seed ^ 0x31)) - 0.5) * 0.05;
            let row = Hex::new(0, c.r);
            let lag = if unit(reveal::hash(row, seed ^ 0x32)) < SCAN_LAG_ROWS {
                SCAN_LAG
            } else {
                0.0
            };
            let v = 0.86 * b + jitter + lag;
            if unit(reveal::hash(c, seed ^ 0x33)) < SCAN_DROPOUTS {
                0.9 + 0.1 * unit(reveal::hash(c, seed ^ 0x34))
            } else {
                v
            }
        })
        .collect();
    normalize(&raw)
}

/// A nanoswarm's assembly order: 55 % distance from the ignition, 45 % hashed noise, as ranks (an even pace).
#[must_use]
pub fn swarm(cells: &[Hex], ignitions: &[Hex], seed: u32) -> Vec<f32> {
    let near = ripple(cells, ignitions);
    let mixed: Vec<f32> = cells
        .iter()
        .zip(near)
        .map(|(&c, d)| 0.55 * d + 0.45 * unit(reveal::hash(c, seed ^ 0x0a)))
        .collect();
    rank(&mixed)
}

// ------------------------------------------------------------------------------------------------ measures

/// How non-uniform an order is around `center`: the mean, over the rings of cells at each hex distance from it, of the
/// spread (standard deviation) of the delays in that ring. A ripple from `center` reads 0; an organic front reads
/// well above it. Rings of fewer than three cells are left out.
#[must_use]
pub fn ring_spread(cells: &[Hex], delays: &[f32], center: Hex) -> f32 {
    let mut rings: HashMap<i32, Vec<f32>> = HashMap::new();
    for (c, d) in cells.iter().zip(delays) {
        rings.entry(c.distance(center)).or_default().push(*d);
    }
    let spreads: Vec<f32> = rings
        .values()
        .filter(|v| v.len() >= 3)
        .map(|v| {
            let mean = v.iter().sum::<f32>() / v.len() as f32;
            (v.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
        })
        .collect();
    if spreads.is_empty() {
        0.0
    } else {
        spreads.iter().sum::<f32>() / spreads.len() as f32
    }
}

// ------------------------------------------------------------------------------------------------ noise and helpers

/// Value noise at `(x, y)`: a hashed value at every integer lattice point, blended with a smoothstep. `0..1`.
#[must_use]
pub fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let (xf, yf) = (x.floor(), y.floor());
    let (xi, yi) = (xf as i32, yf as i32);
    let (tx, ty) = (x - xf, y - yf);
    let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
    let at = |i: i32, j: i32| unit(reveal::hash(Hex::new(i, j), seed));
    let top = at(xi, yi) + (at(xi + 1, yi) - at(xi, yi)) * sx;
    let bottom = at(xi, yi + 1) + (at(xi + 1, yi + 1) - at(xi, yi + 1)) * sx;
    top + (bottom - top) * sy
}

/// Fractal value noise: `octaves` layers, each twice the frequency and half the weight of the last. `0..1`.
#[must_use]
pub fn fbm(x: f32, y: f32, seed: u32, octaves: u32) -> f32 {
    let (mut sum, mut weight, mut total, mut f) = (0.0, 1.0, 0.0, 1.0);
    for o in 0..octaves.max(1) {
        sum += weight * value_noise(x * f, y * f, seed.wrapping_add(o.wrapping_mul(0x9e37)));
        total += weight;
        weight *= 0.5;
        f *= 2.0;
    }
    sum / total
}

/// Values stretched to `0..=1` (all equal: all 0).
#[must_use]
pub fn normalize(values: &[f32]) -> Vec<f32> {
    let finite = values.iter().copied().filter(|v| v.is_finite());
    let lo = finite.clone().fold(f32::INFINITY, f32::min);
    let hi = finite.fold(f32::NEG_INFINITY, f32::max);
    if !lo.is_finite() {
        return vec![1.0; values.len()];
    }
    let span = (hi - lo).max(f32::EPSILON);
    values
        .iter()
        .map(|v| if v.is_finite() { (v - lo) / span } else { 1.0 })
        .collect()
}

/// Each value's rank as a share of the rest (`0..=1`; ties keep their order), so the delays are evenly spread.
#[must_use]
pub fn rank(values: &[f32]) -> Vec<f32> {
    let mut idx: Vec<usize> = (0..values.len()).collect();
    idx.sort_by(|a, b| values[*a].total_cmp(&values[*b]));
    let last = (values.len().max(2) - 1) as f32;
    let mut out = vec![0.0; values.len()];
    for (r, i) in idx.into_iter().enumerate() {
        out[i] = r as f32 / last;
    }
    out
}

/// A hash as a share of `0..1`.
fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// The cell nearest the cells' mean position.
fn middle(cells: &[Hex]) -> Hex {
    let n = cells.len().max(1) as f32;
    let (q, r) = cells.iter().fold((0.0, 0.0), |(q, r), c| {
        (q + c.q as f32 / n, r + c.r as f32 / n)
    });
    let target = crate::hex::FracHex::new(f64::from(q), f64::from(r)).round();
    cells
        .iter()
        .copied()
        .min_by_key(|c| c.distance(target))
        .unwrap_or(target)
}

/// `count` distinct cells picked by a seeded hash (the same cells for the same seed).
fn scattered(cells: &[Hex], count: usize, seed: u32) -> Vec<Hex> {
    let mut keyed: Vec<(u32, Hex)> = cells.iter().map(|&c| (reveal::hash(c, seed), c)).collect();
    keyed.sort_unstable();
    keyed.into_iter().take(count).map(|(_, c)| c).collect()
}

fn index_of(cells: &[Hex]) -> HashMap<Hex, usize> {
    cells.iter().enumerate().map(|(i, c)| (*c, i)).collect()
}

/// A heap entry, smallest first. Equality follows the ordering (`total_cmp`), so the two never disagree on a NaN.
#[derive(Clone, Copy, Debug)]
struct Next(f32, usize);

impl PartialEq for Next {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Next {}

impl Ord for Next {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .0
            .total_cmp(&self.0)
            .then_with(|| other.1.cmp(&self.1))
    }
}

impl PartialOrd for Next {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Multi-source Dijkstra over the cells' neighbor graph; `weight(a, b)` is the crossing time between two cells by
/// index. Unreached cells read infinity.
fn dijkstra(
    cells: &[Hex],
    sources: &[Hex],
    mut weight: impl FnMut(usize, usize) -> f32,
) -> Vec<f32> {
    let index = index_of(cells);
    let mut best = vec![f32::INFINITY; cells.len()];
    let mut heap = BinaryHeap::new();
    for i in sources.iter().filter_map(|h| index.get(h)) {
        best[*i] = 0.0;
        heap.push(Next(0.0, *i));
    }
    while let Some(Next(t, i)) = heap.pop() {
        if t > best[i] {
            continue;
        }
        for nb in cells[i].neighbors() {
            if let Some(&j) = index.get(&nb) {
                let next = t + weight(i, j).max(0.0);
                if next < best[j] {
                    best[j] = next;
                    heap.push(Next(next, j));
                }
            }
        }
    }
    best
}

#[cfg(test)]
#[path = "hex_disperse_tests.rs"]
mod tests;

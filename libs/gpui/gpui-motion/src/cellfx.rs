//! cellfx: a transition grammar for any grid of cells (a dot-matrix board, a terminal's glyph cells, a hand-over's
//! cover). Three parts, each plain data:
//!
//! - **Where a transition goes first** ([`Spread`]): the cells' order, one place in 0..1 per cell ([`place`]), and a
//!   transition band, so one global progress `t` lights each cell by its own alpha ([`cell_alpha`]): every cell is
//!   off at `t = 0`, on at `t = 1`, and never dims while `t` rises. Radial, spiral, diamond, diagonal, checker, wave
//!   and sweep orders, and the Feistel shuffle the look hand-over's dissolve covers its cells in ([`feistel`]: random
//!   to the eye, every cell exactly once). A [`Grid`] carries the cells' aspect as a row weight: 2 for a terminal's
//!   tall cells, 1 for a dot matrix's square ones, so a circle reads round on either.
//! - **What it does to a cell** ([`Op`]): reveal, hide, or reveal behind a lit front.
//! - **When** ([`Fx`]): a timed transition on vulpine-gpui-motion's easing, and the combinators that compose them (in
//!   sequence, in parallel, there and back, after a delay). [`Fx::settles_at`] is a closed form, so a host asks for no
//!   frame after it: a settled effect costs 0 frames ([`Fx::wake`]).
//!
//! And the evolve symbol ramps ([`Ramp`]) a glyph look can pick a cell's character from by its alpha.
//!
//! An [`Order`] is a shape's places worked out once, or an order no shape draws: [`Order::lead`] lights a lead mask
//! first (an ASCII face's eyes), whole, before any other cell begins, then the rest in rings out from the lead's
//! centroid; [`Fx::ordered`] times one like a shape, with the same closed-form settle. The eyes-first idea is arakun's
//! (AGPL-3.0): the technique only, re-derived here from its description; none of its code, tables or numbers.
//!
//! The technique is tachyonfx's (0.25.2, MIT, Copyright (c) Adrian Papari and The Ratatui Developers): the spatial
//! order kept apart from the effect, a pattern mapping one progress to a per-cell alpha with a transition band, the
//! spiral's diamond pseudo-angle, the effect combinators and the evolve ramps. Re-derived over plain numbers: no
//! ratatui buffer, colour or style, and no DSL. The places are normalised (a band is a share of the order, not a
//! count of cells), which is what lets every shape prove its ends. lowbias32 (Chris Wellons) is public domain.

use std::sync::Arc;

use crate::{Easing, Wake};

/// A grid of cells, row 0 at the top, and how tall a cell is against its width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub cols: u16,
    pub rows: u16,
    /// A row's height in columns: 2 for a terminal's cells (twice as tall as wide), 1 for square cells.
    pub row_weight: f32,
}

impl Grid {
    /// The row weight of a terminal's cells.
    pub const TERMINAL: f32 = 2.0;
    /// The row weight of square cells (a dot matrix, a hand-over's cover).
    pub const SQUARE: f32 = 1.0;

    /// A grid of square cells.
    pub fn square(cols: u16, rows: u16) -> Grid {
        Grid {
            cols,
            rows,
            row_weight: Grid::SQUARE,
        }
    }

    /// A grid of a terminal's cells.
    pub fn terminal(cols: u16, rows: u16) -> Grid {
        Grid {
            cols,
            rows,
            row_weight: Grid::TERMINAL,
        }
    }

    /// How many cells it holds.
    pub fn cells(&self) -> usize {
        usize::from(self.cols) * usize::from(self.rows)
    }

    fn weight(&self) -> f32 {
        if self.row_weight.is_finite() && self.row_weight > 0.0 {
            self.row_weight
        } else {
            1.0
        }
    }
}

/// A corner a diagonal starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// An edge a sweep starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

/// The band a shape's constructors give: the transition spans this share of the order.
pub const BAND: f32 = 0.18;

/// The order a transition reaches the cells in. Each has a band (the share of the order a cell takes to go from
/// off to on: small is a hard edge, large a soft one); a center is a share of the grid's width and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spread {
    /// Out from a point in rings (round on the grid's own aspect).
    Radial { center: (f32, f32), band: f32 },
    /// Arms wound around a point: the diamond pseudo-angle times the arms plus the distance, wrapped.
    Spiral {
        center: (f32, f32),
        arms: u8,
        band: f32,
    },
    /// Out from a point in diamonds (the taxicab distance).
    Diamond { center: (f32, f32), band: f32 },
    /// From a corner to the opposite one.
    Diagonal { from: Corner, band: f32 },
    /// One colour of a checkerboard of `size` cell squares first, then the other, each from the top-left.
    Checker { size: u16, band: f32 },
    /// From the left edge, its front a sine of `freq` periods down the grid, `amp` of the width deep.
    Wave { freq: f32, amp: f32, band: f32 },
    /// From an edge to the opposite one.
    Sweep { from: Edge, band: f32 },
    /// Random to the eye and complete: a cell's place is its rank in a Feistel permutation of the cells
    /// ([`feistel`]), so with a small band every cell turns exactly once, and no two at the same moment.
    Shuffle { seed: u32, band: f32 },
}

impl Spread {
    /// Out from the middle.
    pub fn radial() -> Spread {
        Spread::Radial {
            center: (0.5, 0.5),
            band: BAND,
        }
    }

    /// Two arms around the middle.
    pub fn spiral() -> Spread {
        Spread::Spiral {
            center: (0.5, 0.5),
            arms: 2,
            band: BAND,
        }
    }

    /// Diamonds out from the middle.
    pub fn diamond() -> Spread {
        Spread::Diamond {
            center: (0.5, 0.5),
            band: BAND,
        }
    }

    pub fn diagonal(from: Corner) -> Spread {
        Spread::Diagonal { from, band: BAND }
    }

    pub fn checker(size: u16) -> Spread {
        Spread::Checker { size, band: BAND }
    }

    /// One and a half periods down the grid, a quarter of the width deep.
    pub fn wave() -> Spread {
        Spread::Wave {
            freq: 1.5,
            amp: 0.25,
            band: BAND,
        }
    }

    pub fn sweep(from: Edge) -> Spread {
        Spread::Sweep { from, band: BAND }
    }

    /// The hand-over dissolve's order: a hard edge, so each cell turns on its own.
    pub fn shuffle(seed: u32) -> Spread {
        Spread::Shuffle { seed, band: 0.0 }
    }

    /// The same order with another band (clamped into 0.001..=1 when used).
    pub fn with_band(self, band: f32) -> Spread {
        match self {
            Spread::Radial { center, .. } => Spread::Radial { center, band },
            Spread::Spiral { center, arms, .. } => Spread::Spiral { center, arms, band },
            Spread::Diamond { center, .. } => Spread::Diamond { center, band },
            Spread::Diagonal { from, .. } => Spread::Diagonal { from, band },
            Spread::Checker { size, .. } => Spread::Checker { size, band },
            Spread::Wave { freq, amp, .. } => Spread::Wave { freq, amp, band },
            Spread::Sweep { from, .. } => Spread::Sweep { from, band },
            Spread::Shuffle { seed, .. } => Spread::Shuffle { seed, band },
        }
    }

    pub fn band(&self) -> f32 {
        match *self {
            Spread::Radial { band, .. }
            | Spread::Spiral { band, .. }
            | Spread::Diamond { band, .. }
            | Spread::Diagonal { band, .. }
            | Spread::Checker { band, .. }
            | Spread::Wave { band, .. }
            | Spread::Sweep { band, .. }
            | Spread::Shuffle { band, .. } => band,
        }
    }

    /// The shape's word, for a label, a trace or a capture's name.
    pub fn word(&self) -> &'static str {
        match self {
            Spread::Radial { .. } => "radial",
            Spread::Spiral { .. } => "spiral",
            Spread::Diamond { .. } => "diamond",
            Spread::Diagonal { .. } => "diagonal",
            Spread::Checker { .. } => "checker",
            Spread::Wave { .. } => "wave",
            Spread::Sweep { .. } => "sweep",
            Spread::Shuffle { .. } => "shuffle",
        }
    }
}

/// A cell's center in weighted units (columns across, rows times the weight down).
fn center_of(grid: Grid, x: u16, y: u16) -> (f32, f32) {
    (f32::from(x) + 0.5, (f32::from(y) + 0.5) * grid.weight())
}

/// The farthest corner cell's center from `c` by `metric`, at least a hair (a one-cell grid has no extent).
fn reach(grid: Grid, c: (f32, f32), metric: fn(f32, f32) -> f32) -> f32 {
    let (cols, rows) = (grid.cols.max(1) - 1, grid.rows.max(1) - 1);
    [(0, 0), (cols, 0), (0, rows), (cols, rows)]
        .into_iter()
        .map(|(x, y)| {
            let p = center_of(grid, x, y);
            metric(p.0 - c.0, p.1 - c.1)
        })
        .fold(1e-6, f32::max)
}

fn euclid(dx: f32, dy: f32) -> f32 {
    (dx * dx + dy * dy).sqrt()
}

fn taxicab(dx: f32, dy: f32) -> f32 {
    dx.abs() + dy.abs()
}

/// The point at `center` (shares of the grid) in weighted units.
fn point(grid: Grid, center: (f32, f32)) -> (f32, f32) {
    (
        center.0 * f32::from(grid.cols),
        center.1 * f32::from(grid.rows) * grid.weight(),
    )
}

/// A pseudo-angle in 0..4 that rises with the true angle, from comparisons and one division (no trig).
fn diamond_angle(dx: f32, dy: f32) -> f32 {
    let sum = dx.abs() + dy.abs();
    if sum < 1e-10 {
        return 0.0;
    }
    let p = dx / sum;
    if dy >= 0.0 {
        1.0 - p
    } else {
        3.0 + p
    }
}

/// `v` over `span` (0 when there is no span), in 0..=1.
fn share(v: f32, span: f32) -> f32 {
    if span <= 0.0 {
        0.0
    } else {
        (v / span).clamp(0.0, 1.0)
    }
}

/// Where cell (`x`, `y`) of `grid` comes in `shape`'s order: 0 first, 1 last. A cell outside the grid is last.
pub fn place(shape: &Spread, grid: Grid, x: u16, y: u16) -> f32 {
    if x >= grid.cols || y >= grid.rows {
        return 1.0;
    }
    let w = grid.weight();
    let (last_x, last_y) = (f32::from(grid.cols - 1), f32::from(grid.rows - 1));
    let (fx, fy) = (f32::from(x), f32::from(y));
    let place = match *shape {
        Spread::Radial { center, .. } => {
            let c = point(grid, center);
            let p = center_of(grid, x, y);
            share(euclid(p.0 - c.0, p.1 - c.1), reach(grid, c, euclid))
        }
        Spread::Diamond { center, .. } => {
            let c = point(grid, center);
            let p = center_of(grid, x, y);
            share(taxicab(p.0 - c.0, p.1 - c.1), reach(grid, c, taxicab))
        }
        Spread::Spiral { center, arms, .. } => {
            let c = point(grid, center);
            let p = center_of(grid, x, y);
            let (dx, dy) = (p.0 - c.0, p.1 - c.1);
            let dist = share(taxicab(dx, dy), reach(grid, c, taxicab));
            let turned = diamond_angle(dx, dy) / 4.0 * f32::from(arms.max(1)) + dist;
            turned - turned.floor()
        }
        Spread::Diagonal { from, .. } => {
            let (dx, dy) = match from {
                Corner::TopLeft => (fx, fy),
                Corner::TopRight => (last_x - fx, fy),
                Corner::BottomLeft => (fx, last_y - fy),
                Corner::BottomRight => (last_x - fx, last_y - fy),
            };
            share(dx + dy * w, last_x + last_y * w)
        }
        Spread::Checker { size, .. } => {
            let size = size.max(1);
            let parity = (x / size + y / size) % 2;
            0.5 * f32::from(parity) + 0.5 * share(fx + fy * w, last_x + last_y * w)
        }
        Spread::Wave { freq, amp, .. } => {
            let amp = if amp.is_finite() {
                amp.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let down = (fy + 0.5) / f32::from(grid.rows);
            let front = 0.5 + 0.5 * (std::f32::consts::TAU * freq * down).sin();
            (1.0 - amp) * share(fx, last_x) + amp * front
        }
        Spread::Sweep { from, .. } => match from {
            Edge::Left => share(fx, last_x),
            Edge::Right => share(last_x - fx, last_x),
            Edge::Top => share(fy, last_y),
            Edge::Bottom => share(last_y - fy, last_y),
        },
        Spread::Shuffle { seed, .. } => {
            let n = grid.cells() as u32;
            let index = u32::from(y) * u32::from(grid.cols) + u32::from(x);
            share(feistel(index, n, seed) as f32, n.saturating_sub(1) as f32)
        }
    };
    if place.is_finite() {
        place.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// A cell at `place` in an order with `band` at global progress `t`: off until the front reaches it, a smooth step
/// through the band, on after. 0 at `t <= 0`, 1 at `t >= 1`, and never lower for a higher `t`.
pub fn alpha(place: f32, t: f32, band: f32) -> f32 {
    if t.is_nan() || t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    // A band under a thousandth is a hard edge; the shift keeps the last cell's turn inside 0..1.
    let band = if band.is_finite() {
        band.clamp(1e-3, 1.0)
    } else {
        BAND
    };
    let v = ((t * (1.0 + band) - place) / band).clamp(0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}

/// Cell (`x`, `y`)'s alpha in `shape` at global progress `t` (see [`alpha`]).
pub fn cell_alpha(shape: &Spread, t: f32, grid: Grid, x: u16, y: u16) -> f32 {
    alpha(place(shape, grid, x, y), t, shape.band())
}

/// Every cell's rank in `shape`'s order (row after row): a permutation of `0..cells`, ties broken by the index.
/// For [`Spread::Shuffle`] it is the Feistel permutation itself, `feistel(index, n, seed)`.
pub fn ranks(shape: &Spread, grid: Grid) -> Vec<u32> {
    let n = grid.cells() as u32;
    if let Spread::Shuffle { seed, .. } = *shape {
        return (0..n).map(|i| feistel(i, n, seed)).collect();
    }
    let cols = u32::from(grid.cols.max(1));
    let places: Vec<f32> = (0..n)
        .map(|i| place(shape, grid, (i % cols) as u16, (i / cols) as u16))
        .collect();
    let mut order: Vec<u32> = (0..n).collect();
    order.sort_by(|a, b| {
        places[*a as usize]
            .total_cmp(&places[*b as usize])
            .then(a.cmp(b))
    });
    let mut ranks = vec![0; n as usize];
    for (rank, cell) in order.into_iter().enumerate() {
        ranks[cell as usize] = rank as u32;
    }
    ranks
}

/// A gap between the lead's last place and the rest's first, past the band: float error never lets a cell outside the
/// lead begin while a lead cell is short of 1.
const LEAD_GAP: f32 = 1e-4;

/// The widest band an eyes-first order takes: with the lead held to half of what is left, the rest's rings span at
/// least a quarter of the order.
pub const LEAD_BAND_MAX: f32 = 0.5;

/// Every cell's place in an order, worked out once (row after row, `grid.cols` a row), and the band a cell takes to
/// turn: a [`Spread`]'s order ([`Order::of`]) or one no shape draws, the eyes-first reveal ([`Order::lead`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    grid: Grid,
    places: Vec<f32>,
    band: f32,
    /// The progress by which every lead cell is lit and no other has begun (0 with no lead).
    lead_lit: f32,
}

impl Order {
    /// `shape`'s order over `grid`: [`place`] for each cell, its band [`Spread::band`].
    pub fn of(shape: &Spread, grid: Grid) -> Order {
        let cols = usize::from(grid.cols.max(1));
        Order {
            grid,
            places: (0..grid.cells())
                .map(|i| place(shape, grid, (i % cols) as u16, (i / cols) as u16))
                .collect(),
            band: shape.band(),
            lead_lit: 0.0,
        }
    }

    /// The eyes-first order: the cells `mask` marks (row after row; a missing entry is unmarked, one past the grid is
    /// ignored) take the first `share` of the order, out from their own centroid, and are all lit before any other cell
    /// begins; the rest follow in rings out from the same centroid, the nearest first. `band` is the transition's band,
    /// clamped into 0.001..=[`LEAD_BAND_MAX`] here, and `share` into at most half of what the band leaves, so the rings
    /// always keep a quarter of the order or more and never collapse into one instant. An empty mask is the plain
    /// radial order from the middle.
    pub fn lead(mask: &[bool], grid: Grid, share: f32, band: f32) -> Order {
        let band = if band.is_finite() {
            band.clamp(1e-3, LEAD_BAND_MAX)
        } else {
            BAND
        };
        let n = grid.cells();
        let cols = usize::from(grid.cols.max(1));
        let marked = |i: usize| mask.get(i).copied().unwrap_or(false);
        let lead: Vec<usize> = (0..n).filter(|i| marked(*i)).collect();
        if lead.is_empty() {
            return Order::of(
                &Spread::Radial {
                    center: (0.5, 0.5),
                    band,
                },
                grid,
            );
        }
        let at = |i: usize| center_of(grid, (i % cols) as u16, (i / cols) as u16);
        let count = lead.len() as f32;
        let c = lead.iter().fold((0.0, 0.0), |(sx, sy), i| {
            let p = at(*i);
            (sx + p.0 / count, sy + p.1 / count)
        });
        let dist: Vec<f32> = (0..n)
            .map(|i| {
                let p = at(i);
                euclid(p.0 - c.0, p.1 - c.1)
            })
            .collect();
        let share = if share.is_finite() {
            share.clamp(0.0, 0.5 * (1.0 - band - LEAD_GAP))
        } else {
            0.0
        };
        let start = (share + band + LEAD_GAP).min(1.0);
        let lead_reach = lead.iter().map(|i| dist[*i]).fold(1e-6, f32::max);
        let (near, far) = (0..n)
            .filter(|i| !marked(*i))
            .fold((f32::INFINITY, 0.0_f32), |(lo, hi), i| {
                (lo.min(dist[i]), hi.max(dist[i]))
            });
        let places = (0..n)
            .map(|i| {
                if marked(i) {
                    share * (dist[i] / lead_reach).clamp(0.0, 1.0)
                } else {
                    start + (1.0 - start) * self::share(dist[i] - near, far - near)
                }
            })
            .collect();
        Order {
            grid,
            places,
            band,
            // Midway between the lead's last cell lit and the rest's first begun.
            lead_lit: (share + band + start) / 2.0 / (1.0 + band),
        }
    }

    pub fn grid(&self) -> Grid {
        self.grid
    }

    /// Each cell's place, row after row.
    pub fn places(&self) -> &[f32] {
        &self.places
    }

    pub fn band(&self) -> f32 {
        self.band
    }

    /// Cell `index`'s alpha at progress `t` ([`alpha`]); a cell past the grid is last.
    pub fn alpha(&self, index: usize, t: f32) -> f32 {
        alpha(self.places.get(index).copied().unwrap_or(1.0), t, self.band)
    }

    /// The progress at which every lead cell is lit and no other cell has begun, in closed form (0 with no lead): the
    /// moment the eyes are open alone.
    pub fn lead_lit(&self) -> f32 {
        self.lead_lit
    }
}

/// lowbias32 (Chris Wellons, public domain): a 32-bit mixer.
pub fn mix(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

/// Where `index` goes in a permutation of `0..n` picked by `seed`: a four-round balanced Feistel network over the next
/// even bit width, walked until it lands back inside `0..n`. Every index goes to a different place, so an order that
/// reveals ranks in turn reaches every cell exactly once and never the same one twice. (The look hand-over's dissolve
/// order; moved here unchanged so one implementation serves both.)
pub fn feistel(index: u32, n: u32, seed: u32) -> u32 {
    if n <= 1 {
        return 0;
    }
    let bits = 32 - (n - 1).leading_zeros();
    let half = bits.div_ceil(2).max(1);
    let mask = (1u32 << half) - 1;
    let mut v = index % n;
    loop {
        let (mut left, mut right) = (v >> half, v & mask);
        for round in 0..4u32 {
            let f = mix(right ^ seed.wrapping_add(round.wrapping_mul(0x9e37_79b9))) & mask;
            (left, right) = (right, left ^ f);
        }
        v = (left << half) | right;
        if v < n {
            return v;
        }
    }
}

/// What a timed transition does to a cell's level, by the cell's alpha `a`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    /// The level times `a`: dark to the level.
    Reveal,
    /// The level times `1 - a`: the level to dark.
    Hide,
    /// A reveal whose front burns: a cell inside the band is lit up to `peak` (a dark cell too), then settles on
    /// its level, so the transition reads as a wave of light crossing the board.
    Glint { peak: f32 },
}

impl Op {
    /// `level` at alpha `a`.
    pub fn level(&self, level: f32, a: f32) -> f32 {
        match *self {
            Op::Reveal => level * a,
            Op::Hide => level * (1.0 - a),
            Op::Glint { peak } => {
                let front = 4.0 * a * (1.0 - a) * peak;
                (level * a).max(front)
            }
        }
    }
}

/// A transition in time: one timed shape, or a composition of them. Times are seconds from the effect's start;
/// before it an effect is at its start, after it at its end.
#[derive(Clone, Debug, PartialEq)]
pub enum Fx {
    /// `shape`'s order over `secs`, its progress eased by `easing` (clamped into 0..=1), doing `op`.
    Timed {
        secs: f64,
        easing: Easing,
        shape: Spread,
        op: Op,
    },
    /// An [`Order`] (the eyes-first reveal, or a shape worked out once) over `secs`, its progress eased by `easing`,
    /// doing `op`. Its cells are the order's own, row after row.
    Ordered {
        secs: f64,
        easing: Easing,
        order: Arc<Order>,
        op: Op,
    },
    /// One after another; only the one running is applied (one that has finished is at its end, which for a
    /// reveal is the board as it is); after the last, the last at its end.
    Seq(Vec<Fx>),
    /// All at once from the same start, applied in order over the same cells.
    Par(Vec<Fx>),
    /// The effect, then the same effect backwards: it ends where it started.
    PingPong(Box<Fx>),
    /// The effect `secs` later, held at its start until then.
    Delay(f64, Box<Fx>),
}

impl Fx {
    /// `shape` doing `op` over `secs`, eased in and out.
    pub fn timed(secs: f64, shape: Spread, op: Op) -> Fx {
        Fx::Timed {
            secs,
            easing: Easing::EaseInOut,
            shape,
            op,
        }
    }

    /// A reveal in `shape` over `secs`, eased in and out.
    pub fn reveal(secs: f64, shape: Spread) -> Fx {
        Fx::timed(secs, shape, Op::Reveal)
    }

    /// `order` doing `op` over `secs`, eased in and out: with [`Order::lead`] and [`Op::Reveal`], the eyes-first reveal.
    pub fn ordered(secs: f64, order: Order, op: Op) -> Fx {
        Fx::Ordered {
            secs,
            easing: Easing::EaseInOut,
            order: Arc::new(order),
            op,
        }
    }

    /// A hide in `shape` over `secs`, eased in and out.
    pub fn hide(secs: f64, shape: Spread) -> Fx {
        Fx::timed(secs, shape, Op::Hide)
    }

    /// The same timed effect on another curve (a composition is returned unchanged).
    pub fn eased(self, easing: Easing) -> Fx {
        match self {
            Fx::Timed {
                secs, shape, op, ..
            } => Fx::Timed {
                secs,
                easing,
                shape,
                op,
            },
            Fx::Ordered {
                secs, order, op, ..
            } => Fx::Ordered {
                secs,
                easing,
                order,
                op,
            },
            other => other,
        }
    }

    /// There and back.
    pub fn ping_pong(self) -> Fx {
        Fx::PingPong(Box::new(self))
    }

    /// `secs` later.
    pub fn delayed(self, secs: f64) -> Fx {
        Fx::Delay(secs, Box::new(self))
    }

    /// When it has settled, seconds from its start, as a closed form: a timed effect's length, a sequence's sum, a
    /// parallel set's longest, a ping-pong twice its effect, a delay its wait plus its effect. A host asks for no
    /// frame from then on.
    pub fn settles_at(&self) -> f64 {
        let secs = |s: f64| if s.is_finite() { s.max(0.0) } else { 0.0 };
        match self {
            Fx::Timed { secs: s, .. } | Fx::Ordered { secs: s, .. } => secs(*s),
            Fx::Seq(fx) => fx.iter().map(Fx::settles_at).sum(),
            Fx::Par(fx) => fx.iter().map(Fx::settles_at).fold(0.0, f64::max),
            Fx::PingPong(fx) => 2.0 * fx.settles_at(),
            Fx::Delay(s, fx) => secs(*s) + fx.settles_at(),
        }
    }

    /// What the host does next at `now` (seconds from the start): a frame while it runs, nothing once it settled.
    pub fn wake(&self, now: f64) -> Wake {
        if now < self.settles_at() {
            Wake::Frame
        } else {
            Wake::Idle
        }
    }

    /// The effect at `now` seconds from its start over `levels` (row after row, `grid.cols` a row), in place: each
    /// cell's level becomes what the effect makes of it. Cells past the grid (or past `levels`) are left alone.
    pub fn apply(&self, now: f64, levels: &mut [f32], grid: Grid) {
        let now = if now.is_nan() { 0.0 } else { now.max(0.0) };
        match self {
            Fx::Timed {
                secs,
                easing,
                shape,
                op,
            } => {
                let p = if *secs > 0.0 && secs.is_finite() {
                    now / secs
                } else {
                    1.0
                };
                let t = easing.apply(p).clamp(0.0, 1.0) as f32;
                timed(shape, *op, t, levels, grid);
            }
            Fx::Ordered {
                secs,
                easing,
                order,
                op,
            } => {
                let p = if *secs > 0.0 && secs.is_finite() {
                    now / secs
                } else {
                    1.0
                };
                let t = easing.apply(p).clamp(0.0, 1.0) as f32;
                for (i, level) in levels.iter_mut().take(order.places.len()).enumerate() {
                    *level = op.level(*level, order.alpha(i, t));
                }
            }
            Fx::Seq(fx) => {
                let mut start = 0.0;
                for (i, child) in fx.iter().enumerate() {
                    let end = start + child.settles_at();
                    if now < end || i + 1 == fx.len() {
                        child.apply(now - start, levels, grid);
                        return;
                    }
                    start = end;
                }
            }
            Fx::Par(fx) => {
                for child in fx {
                    child.apply(now, levels, grid);
                }
            }
            Fx::PingPong(fx) => {
                let d = fx.settles_at();
                let at = if now < d {
                    now
                } else {
                    (2.0 * d - now).max(0.0)
                };
                fx.apply(at, levels, grid);
            }
            Fx::Delay(s, fx) => fx.apply(now - s.max(0.0), levels, grid),
        }
    }
}

/// One timed shape at eased progress `t` over `levels`.
fn timed(shape: &Spread, op: Op, t: f32, levels: &mut [f32], grid: Grid) {
    let cols = usize::from(grid.cols);
    if cols == 0 {
        return;
    }
    let band = shape.band();
    for (i, level) in levels.iter_mut().take(grid.cells()).enumerate() {
        let (x, y) = ((i % cols) as u16, (i / cols) as u16);
        let a = alpha(place(shape, grid, x, y), t, band);
        *level = op.level(*level, a);
    }
}

/// A run of characters a glyph look can draw a cell in by its alpha, blank to full (tachyonfx's evolve sets).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ramp {
    /// ` ░▒▓█`
    Shaded,
    /// ` ▏▎▍▌▋▊▉█`
    BlocksHorizontal,
    /// ` ·•◉●`
    Circles,
    /// ` ·▫▪◼█`
    Squares,
}

impl Ramp {
    pub const ALL: [Ramp; 4] = [
        Ramp::Shaded,
        Ramp::BlocksHorizontal,
        Ramp::Circles,
        Ramp::Squares,
    ];

    /// The characters, blank first, full last.
    pub fn symbols(self) -> &'static [char] {
        match self {
            Ramp::Shaded => &[' ', '░', '▒', '▓', '█'],
            Ramp::BlocksHorizontal => &[' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'],
            Ramp::Circles => &[' ', '·', '•', '◉', '●'],
            Ramp::Squares => &[' ', '·', '▫', '▪', '◼', '█'],
        }
    }

    /// The character for alpha `a` (rounded to the nearest step; blank at 0, full at 1).
    pub fn at(self, a: f32) -> char {
        let symbols = self.symbols();
        let last = symbols.len() - 1;
        let a = if a.is_nan() { 0.0 } else { a.clamp(0.0, 1.0) };
        symbols[((a * last as f32).round() as usize).min(last)]
    }
}

#[cfg(test)]
#[path = "cellfx_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "cellfx_lead_tests.rs"]
mod lead_tests;

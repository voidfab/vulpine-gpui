//! Hexagon grids: axial and cube coordinates, layouts to and from pixels, shapes, lines, hexbins and reveal orders.
//!
//! Pure math on every target: no renderer, no GPUI type, no allocation beyond the returned lists. A component that
//! draws a honeycomb (a transition, a heatmap, a meter) asks this module where every cell is and in which order it
//! should move, then paints the cells itself.
//!
//! The model follows Red Blob Games' hexagon guide (Amit Patel,
//! <https://www.redblobgames.com/grids/hexagons/> and its implementation notes,
//! <https://www.redblobgames.com/grids/hexagons/implementation.html>), used here as a technique reference; the code is
//! written in this crate. Coordinates are axial (`q`, `r`); the third cube coordinate `s` is `-q - r`, derived, never
//! stored, so a [`Hex`] cannot break the cube constraint.

use std::collections::BTreeMap;

/// One hexagon cell in axial coordinates (`q` columns, `r` rows); `s = -q - r` is the cube's third axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Hex {
    pub q: i32,
    pub r: i32,
}

/// The six neighbor steps, counterclockwise from the +q (east, for pointy tops) side.
pub const DIRECTIONS: [Hex; 6] = [
    Hex { q: 1, r: 0 },
    Hex { q: 1, r: -1 },
    Hex { q: 0, r: -1 },
    Hex { q: -1, r: 0 },
    Hex { q: -1, r: 1 },
    Hex { q: 0, r: 1 },
];

impl Hex {
    /// The origin cell.
    pub const ORIGIN: Hex = Hex { q: 0, r: 0 };

    /// The cell at axial `q`, `r`.
    #[must_use]
    pub const fn new(q: i32, r: i32) -> Hex {
        Hex { q, r }
    }

    /// The cube's third coordinate, `-q - r`.
    #[must_use]
    pub const fn s(self) -> i32 {
        -self.q - self.r
    }

    #[must_use]
    pub const fn add(self, other: Hex) -> Hex {
        Hex::new(self.q + other.q, self.r + other.r)
    }

    #[must_use]
    pub const fn sub(self, other: Hex) -> Hex {
        Hex::new(self.q - other.q, self.r - other.r)
    }

    #[must_use]
    pub const fn scale(self, k: i32) -> Hex {
        Hex::new(self.q * k, self.r * k)
    }

    /// Steps from the origin: half the cube coordinates' absolute sum.
    #[must_use]
    pub const fn length(self) -> i32 {
        (self.q.abs() + self.r.abs() + self.s().abs()) / 2
    }

    /// Steps between two cells.
    #[must_use]
    pub const fn distance(self, other: Hex) -> i32 {
        self.sub(other).length()
    }

    /// The neighbor in direction `dir` (taken modulo 6).
    #[must_use]
    pub fn neighbor(self, dir: usize) -> Hex {
        self.add(DIRECTIONS[dir % 6])
    }

    /// The six neighbors, in [`DIRECTIONS`] order.
    #[must_use]
    pub fn neighbors(self) -> [Hex; 6] {
        DIRECTIONS.map(|d| self.add(d))
    }

    /// This cell turned 60 degrees counterclockwise about the origin.
    #[must_use]
    pub const fn rotate_left(self) -> Hex {
        Hex::new(-self.s(), -self.q)
    }

    /// This cell turned 60 degrees clockwise about the origin.
    #[must_use]
    pub const fn rotate_right(self) -> Hex {
        Hex::new(-self.r, -self.s())
    }

    /// The cells on a straight line from `self` to `other`, both ends included (`distance + 1` cells). The ends
    /// are nudged by a hair so a line along an edge picks the same side every time.
    #[must_use]
    pub fn line_to(self, other: Hex) -> Vec<Hex> {
        let n = self.distance(other);
        if n == 0 {
            return vec![self];
        }
        let (aq, ar) = (f64::from(self.q) + 1e-6, f64::from(self.r) + 1e-6);
        let (bq, br) = (f64::from(other.q) + 1e-6, f64::from(other.r) + 1e-6);
        (0..=n)
            .map(|i| {
                let t = f64::from(i) / f64::from(n);
                FracHex::new(aq + (bq - aq) * t, ar + (br - ar) * t).round()
            })
            .collect()
    }

    /// The ring of cells exactly `radius` steps from `self`, starting at the [`DIRECTIONS`]`[4]` corner and walking
    /// counterclockwise; radius 0 is the cell itself.
    #[must_use]
    pub fn ring(self, radius: u32) -> Vec<Hex> {
        if radius == 0 {
            return vec![self];
        }
        let k = i32::try_from(radius).unwrap_or(i32::MAX);
        let mut cell = self.add(DIRECTIONS[4].scale(k));
        let mut out = Vec::with_capacity(6 * radius as usize);
        for dir in 0..6 {
            for _ in 0..radius {
                out.push(cell);
                cell = cell.neighbor(dir);
            }
        }
        out
    }

    /// Every cell within `radius` steps, ring by ring from the center out (a spiral): `1 + 3 r (r + 1)` cells.
    #[must_use]
    pub fn spiral(self, radius: u32) -> Vec<Hex> {
        (0..=radius).flat_map(|k| self.ring(k)).collect()
    }
}

/// A point in hex space between cells (a pixel turned back into hex coordinates, a lerp).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FracHex {
    pub q: f64,
    pub r: f64,
}

impl FracHex {
    #[must_use]
    pub const fn new(q: f64, r: f64) -> FracHex {
        FracHex { q, r }
    }

    /// The cube's third coordinate.
    #[must_use]
    pub fn s(self) -> f64 {
        -self.q - self.r
    }

    /// The cell this point falls in: each cube coordinate rounded, then the one that moved most is rebuilt from the
    /// other two so `q + r + s` stays 0.
    #[must_use]
    pub fn round(self) -> Hex {
        let (q, r, s) = (self.q.round(), self.r.round(), self.s().round());
        let (dq, dr, ds) = ((q - self.q).abs(), (r - self.r).abs(), (s - self.s()).abs());
        let (q, r) = if dq > dr && dq > ds {
            (-r - s, r)
        } else if dr > ds {
            (q, -q - s)
        } else {
            (q, r)
        };
        // The rounded values are whole numbers well inside i32 for any on-screen grid.
        Hex::new(q as i32, r as i32)
    }
}

/// Which way the hexagons point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Orientation {
    /// A corner at the top: rows are straight, columns zigzag.
    #[default]
    Pointy,
    /// A flat edge at the top: columns are straight, rows zigzag.
    Flat,
}

const SQRT3: f32 = 1.732_050_8;

impl Orientation {
    /// The forward matrix (axial to pixel, in units of size): `[f0, f1, f2, f3]`.
    fn forward(self) -> [f32; 4] {
        match self {
            Orientation::Pointy => [SQRT3, SQRT3 / 2.0, 0.0, 1.5],
            Orientation::Flat => [1.5, 0.0, SQRT3 / 2.0, SQRT3],
        }
    }

    /// The inverse matrix (pixel to axial).
    fn inverse(self) -> [f32; 4] {
        match self {
            Orientation::Pointy => [SQRT3 / 3.0, -1.0 / 3.0, 0.0, 2.0 / 3.0],
            Orientation::Flat => [2.0 / 3.0, 0.0, -1.0 / 3.0, SQRT3 / 3.0],
        }
    }

    /// The first corner's angle, in turns of 60 degrees (0.5 for pointy tops).
    fn start_angle(self) -> f32 {
        match self {
            Orientation::Pointy => 0.5,
            Orientation::Flat => 0.0,
        }
    }
}

/// Where a grid sits on screen: its orientation, a cell's size (center to corner, in points; x and y apart so a grid
/// can be squashed) and the pixel the origin cell's center lands on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub orientation: Orientation,
    pub size: (f32, f32),
    pub origin: (f32, f32),
}

impl Layout {
    /// A grid of regular hexagons of `size` points (center to corner) with the origin cell at `origin`.
    #[must_use]
    pub const fn new(orientation: Orientation, size: f32, origin: (f32, f32)) -> Layout {
        Layout {
            orientation,
            size: (size, size),
            origin,
        }
    }

    /// The center of `hex`, in points.
    #[must_use]
    pub fn center(&self, hex: Hex) -> (f32, f32) {
        let [f0, f1, f2, f3] = self.orientation.forward();
        let (q, r) = (hex.q as f32, hex.r as f32);
        (
            (f0 * q + f1 * r) * self.size.0 + self.origin.0,
            (f2 * q + f3 * r) * self.size.1 + self.origin.1,
        )
    }

    /// The point `(x, y)` in hex coordinates; [`FracHex::round`] gives the cell under it.
    #[must_use]
    pub fn locate(&self, x: f32, y: f32) -> FracHex {
        let [b0, b1, b2, b3] = self.orientation.inverse();
        let px = (x - self.origin.0) / self.size.0;
        let py = (y - self.origin.1) / self.size.1;
        FracHex::new(f64::from(b0 * px + b1 * py), f64::from(b2 * px + b3 * py))
    }

    /// The cell under the point `(x, y)`.
    #[must_use]
    pub fn cell_at(&self, x: f32, y: f32) -> Hex {
        self.locate(x, y).round()
    }

    /// The offset of corner `i` (0..6) from a center, scaled by `scale` (1 is the cell's full size; a gap between
    /// cells is a scale below 1).
    #[must_use]
    pub fn corner_offset(&self, i: usize, scale: f32) -> (f32, f32) {
        let angle = std::f32::consts::TAU * (self.orientation.start_angle() + i as f32) / 6.0;
        (
            self.size.0 * scale * angle.cos(),
            self.size.1 * scale * angle.sin(),
        )
    }

    /// The six corners of `hex` at `scale` of its size, in points, in order around the cell.
    #[must_use]
    pub fn corners(&self, hex: Hex, scale: f32) -> [(f32, f32); 6] {
        let (cx, cy) = self.center(hex);
        std::array::from_fn(|i| {
            let (dx, dy) = self.corner_offset(i, scale);
            (cx + dx, cy + dy)
        })
    }

    /// Center to center along a row (pointy) or a column (flat), and between rows or columns: the grid's pitch.
    #[must_use]
    pub fn pitch(&self) -> (f32, f32) {
        match self.orientation {
            Orientation::Pointy => (SQRT3 * self.size.0, 1.5 * self.size.1),
            Orientation::Flat => (1.5 * self.size.0, SQRT3 * self.size.1),
        }
    }

    /// Every cell whose hexagon touches the rectangle `(x, y, w, h)`, row by row: enough to tile a pane edge to edge.
    #[must_use]
    pub fn covering(&self, rect: (f32, f32, f32, f32)) -> Vec<Hex> {
        let (x, y, w, h) = rect;
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        let (rx, ry) = (self.size.0, self.size.1);
        let corners = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)];
        let fr: Vec<FracHex> = corners
            .iter()
            .map(|&(px, py)| self.locate(px, py))
            .collect();
        let lo_q = fr.iter().map(|f| f.q).fold(f64::INFINITY, f64::min).floor() as i32 - 2;
        let hi_q = fr
            .iter()
            .map(|f| f.q)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil() as i32
            + 2;
        let lo_r = fr.iter().map(|f| f.r).fold(f64::INFINITY, f64::min).floor() as i32 - 2;
        let hi_r = fr
            .iter()
            .map(|f| f.r)
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil() as i32
            + 2;
        let mut out = Vec::new();
        for r in lo_r..=hi_r {
            for q in lo_q..=hi_q {
                let hex = Hex::new(q, r);
                let (cx, cy) = self.center(hex);
                if cx + rx >= x && cx - rx <= x + w && cy + ry >= y && cy - ry <= y + h {
                    out.push(hex);
                }
            }
        }
        out
    }
}

/// Points binned into cells: each point lands in the cell under it, and a cell's count is how many landed there.
/// Ordered by cell, so the same points always give the same list.
#[must_use]
pub fn bin(layout: &Layout, points: impl IntoIterator<Item = (f32, f32)>) -> BTreeMap<Hex, u32> {
    let mut counts = BTreeMap::new();
    for (x, y) in points {
        if !(x.is_finite() && y.is_finite()) {
            continue;
        }
        *counts.entry(layout.cell_at(x, y)).or_insert(0) += 1;
    }
    counts
}

/// The order a set of cells moves in (a transition, a shutter, a ripple): one delay per cell in `0..=1`, where 0 moves
/// first and 1 last. A caller spreads the delays over its own duration.
pub mod reveal {
    use super::{Hex, Layout};

    /// Nearest first, from `center` outward (a ripple, a reveal from a click).
    #[must_use]
    pub fn by_distance(cells: &[Hex], center: Hex) -> Vec<f32> {
        let far = cells
            .iter()
            .map(|c| c.distance(center))
            .max()
            .unwrap_or(0)
            .max(1);
        cells
            .iter()
            .map(|c| c.distance(center) as f32 / far as f32)
            .collect()
    }

    /// A straight sweep across the grid at `angle` radians (0 sweeps left to right, a quarter turn top to bottom).
    #[must_use]
    pub fn sweep(cells: &[Hex], layout: &Layout, angle: f32) -> Vec<f32> {
        let (dx, dy) = (angle.cos(), angle.sin());
        let along: Vec<f32> = cells
            .iter()
            .map(|&c| {
                let (x, y) = layout.center(c);
                x * dx + y * dy
            })
            .collect();
        normalize(&along)
    }

    /// Scattered: each cell's delay is a hash of its coordinates and `seed`, so the order is the same every run.
    #[must_use]
    pub fn noise(cells: &[Hex], seed: u32) -> Vec<f32> {
        cells
            .iter()
            .map(|c| (hash(*c, seed) >> 8) as f32 / (1u32 << 24) as f32)
            .collect()
    }

    /// Around `center` like a clock hand from twelve o'clock, clockwise (an iris, a radial meter).
    #[must_use]
    pub fn clockwise(cells: &[Hex], layout: &Layout, center: Hex) -> Vec<f32> {
        let (cx, cy) = layout.center(center);
        cells
            .iter()
            .map(|&c| {
                let (x, y) = layout.center(c);
                let a = (x - cx).atan2(-(y - cy));
                (a / std::f32::consts::TAU).rem_euclid(1.0)
            })
            .collect()
    }

    /// A cell's 32-bit hash with `seed` (a small integer mix, stable across runs and targets).
    #[must_use]
    pub fn hash(hex: Hex, seed: u32) -> u32 {
        let mut h = seed ^ 0x9e37_79b9;
        for v in [hex.q, hex.r] {
            h ^= v as u32;
            h = h.wrapping_mul(0x85eb_ca6b);
            h ^= h >> 13;
            h = h.wrapping_mul(0xc2b2_ae35);
            h ^= h >> 16;
        }
        h
    }

    fn normalize(values: &[f32]) -> Vec<f32> {
        let lo = values.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let span = (hi - lo).max(f32::EPSILON);
        values.iter().map(|v| (v - lo) / span).collect()
    }
}

#[cfg(test)]
#[path = "hex_tests.rs"]
mod tests;

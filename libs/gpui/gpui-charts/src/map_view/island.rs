//! An invented island grown from a seed: a height field from seeded value noise under an oval falloff, the coast its
//! zero line (marching squares, then a little seeded detail), rivers that run downhill to the sea, roads between
//! towns, contour lines at a few heights, and invented names. Never a real place: the land and every name come from
//! the seed alone. The height field is kept so a relief (a terrain in 3D) can be raised from the same land.

use super::{Feature, Place, WorldBox, P2};
use crate::isolines::{trace, HeightGrid};

/// The world the island lies in, units (x right, y down).
pub const WIDTH: f64 = 1600.0;
pub const HEIGHT: f64 = 640.0;
/// The height field's grid step, world units.
pub const CELL: f64 = 4.0;

/// The kinds of feature, in their order under the cap.
pub mod class {
    pub const COAST: u8 = 0;
    pub const RIVER: u8 = 1;
    pub const ROAD: u8 = 2;
    pub const CONTOUR: u8 = 3;
}

/// A name's text size by rank, px (island, town, peak and valley, hamlet).
pub const LABEL_EM: [f32; 4] = [15.0, 11.0, 10.0, 9.0];
/// A monospace glyph's advance, em; and the px round a name's text.
pub const ADVANCE: f32 = 0.62;
pub const LABEL_PAD: [f32; 2] = [6.0, 4.0];

/// The box a name of `rank` takes, px, for a monospace face.
pub fn label_size(name: &str, rank: u8) -> [f32; 2] {
    let em = LABEL_EM[usize::from(rank.min(3))];
    [
        name.chars().count() as f32 * em * ADVANCE + 2.0 * LABEL_PAD[0],
        em + 2.0 * LABEL_PAD[1],
    ]
}

/// SplitMix64: small, seeded, the same on every machine.
#[derive(Clone, Debug)]
pub struct SplitMix(u64);

impl SplitMix {
    pub fn new(seed: u64) -> SplitMix {
        SplitMix(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        mix(self.0)
    }

    /// In 0..1.
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n.max(1) as u64) as usize
    }
}

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

fn lattice(seed: u64, ix: i64, iy: i64, octave: u64) -> f64 {
    let h = mix(seed
        ^ (ix as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (iy as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
        ^ octave.wrapping_mul(0x1656_67b1_9e37_79f9));
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Value noise in 0..1, five octaves from a 360-unit wave down.
fn fbm(seed: u64, x: f64, y: f64) -> f64 {
    let (mut sum, mut amp, mut norm, mut f) = (0.0, 1.0, 0.0, 1.0 / 360.0);
    for o in 0..5u64 {
        let (fx, fy) = (x * f, y * f);
        let (ix, iy) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - ix, fy - iy);
        let s = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let (sx, sy) = (s(tx), s(ty));
        let (ix, iy) = (ix as i64, iy as i64);
        let a = lattice(seed, ix, iy, o);
        let b = lattice(seed, ix + 1, iy, o);
        let c = lattice(seed, ix, iy + 1, o);
        let d = lattice(seed, ix + 1, iy + 1, o);
        sum += amp * (a + (b - a) * sx + (c - a) * sy + (a - b - c + d) * sx * sy);
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    sum / norm
}

/// Heights on a grid: above zero is land, the coast is the zero line.
#[derive(Clone, Debug, PartialEq)]
pub struct Terrain {
    pub nx: usize,
    pub ny: usize,
    /// World units between samples.
    pub cell: f64,
    pub h: Vec<f32>,
}

impl Terrain {
    pub fn at(&self, i: usize, j: usize) -> f32 {
        self.h[j * self.nx + i]
    }

    /// The height at a world point (bilinear; outside the grid is deep sea).
    pub fn sample(&self, p: P2) -> f32 {
        let (fx, fy) = (p[0] / self.cell, p[1] / self.cell);
        if !(fx >= 0.0 && fy >= 0.0 && fx <= (self.nx - 1) as f64 && fy <= (self.ny - 1) as f64) {
            return -1.0;
        }
        let (i, j) = (
            (fx.floor() as usize).min(self.nx - 2),
            (fy.floor() as usize).min(self.ny - 2),
        );
        let (tx, ty) = ((fx - i as f64) as f32, (fy - j as f64) as f32);
        let (a, b, c, d) = (
            self.at(i, j),
            self.at(i + 1, j),
            self.at(i, j + 1),
            self.at(i + 1, j + 1),
        );
        a + (b - a) * tx + (c - a) * ty + (a - b - c + d) * tx * ty
    }

    /// Where each cell drains: the neighbor a drop of rain runs to, over filled pits (a priority flood from the sea and
    /// the grid's edge), so following it from any land cell reaches the sea; `None` for the sea and the edge.
    pub fn drainage(&self) -> Vec<Option<usize>> {
        use std::cmp::Reverse;
        let (nx, ny) = (self.nx, self.ny);
        let key = |z: f32| Reverse((f64::from(z) * 1e7) as i64);
        let mut down = vec![None; nx * ny];
        let mut done = vec![false; nx * ny];
        let mut fill = self.h.clone();
        let mut heap = std::collections::BinaryHeap::new();
        for j in 0..ny {
            for i in 0..nx {
                let c = j * nx + i;
                if self.h[c] < 0.0 || i == 0 || j == 0 || i == nx - 1 || j == ny - 1 {
                    done[c] = true;
                    heap.push((key(fill[c]), Reverse(c)));
                }
            }
        }
        while let Some((_, Reverse(c))) = heap.pop() {
            let (i, j) = ((c % nx) as i64, (c / nx) as i64);
            for (di, dj) in [
                (-1, 0),
                (1, 0),
                (0, -1),
                (0, 1),
                (-1, -1),
                (1, 1),
                (-1, 1),
                (1, -1),
            ] {
                let (a, b) = (i + di, j + dj);
                if a < 0 || b < 0 || a >= nx as i64 || b >= ny as i64 {
                    continue;
                }
                let n = b as usize * nx + a as usize;
                if done[n] {
                    continue;
                }
                done[n] = true;
                down[n] = Some(c);
                fill[n] = fill[n].max(fill[c] + 1e-5);
                heap.push((key(fill[n]), Reverse(n)));
            }
        }
        down
    }

    /// The grid as the library's height lines read it.
    pub fn grid(&self) -> Option<HeightGrid<'_>> {
        HeightGrid::new(self.nx, self.ny, &self.h, self.cell)
    }

    /// The lines where the height crosses `level` ([`crate::isolines::trace`]), each a polyline in world units; a
    /// closed one ends where it began.
    pub fn contours(&self, level: f32) -> Vec<Vec<P2>> {
        self.grid().map_or_else(Vec::new, |g| {
            trace(&g, level).into_iter().map(|l| l.points).collect()
        })
    }
}

/// The ridge's spine: its y at `x`, world units.
fn ridge_y(x: f64) -> f64 {
    300.0 - 46.0 * ((x - 800.0) / 330.0).sin()
}

/// The two valleys, each from a col on the ridge (at its x) down to the sea: (col x, mouth), world units.
const VALLEYS: [(f64, P2); 2] = [(560.0, [455.0, 660.0]), (1100.0, [1235.0, -20.0])];

/// The distance from `p` to the segment a-b and how far along it the nearest point lies (0..1).
fn to_segment(p: P2, a: P2, b: P2) -> (f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let t =
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
    (dist(p, [a[0] + dx * t, a[1] + dy * t]), t)
}

/// The land's height at (x, y), from `d` (the oval distance from the middle, 1 on the oval) and `n` (noise, 0..1): a
/// gentle dome with a little noise, one ridge along the long axis with its summit east of the middle, two valleys cut
/// from cols on the ridge down to the sea (a soft minimum with a cone along each, so their lines point uphill), and a
/// steep shore past the oval. Shaped so the map reads as land, not porridge.
fn shaped(x: f64, y: f64, d: f64, n: f64) -> f64 {
    let mut z = 0.30 - 0.45 * d * d + (n - 0.5) * 0.8;
    let along = (-((x - 820.0) / 470.0).powi(4)).exp();
    let dy = y - ridge_y(x);
    z += 0.70 * (-(dy / 95.0).powi(2)).exp() * along;
    z += 0.22 * (-((x - 990.0).powi(2) + dy * dy) / (120.0 * 120.0)).exp();
    for (col, mouth) in VALLEYS {
        let (off, t) = to_segment([x, y], [col, ridge_y(col)], mouth);
        let cut = 0.5 * (1.0 - t).powf(1.3) - 0.06 + 0.0045 * off;
        let k = 0.08;
        let h = (0.5 + 0.5 * (cut - z) / k).clamp(0.0, 1.0);
        z = z * h + cut * (1.0 - h) - k * h * (1.0 - h);
    }
    z - (d - 0.8).max(0.0).powf(1.5) * 4.0
}

fn length(pts: &[P2]) -> f64 {
    pts.windows(2)
        .map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt())
        .sum()
}

fn dist(a: P2, b: P2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Seeded detail on a line: each round puts a point between every two, pushed off the line by up to `rough` of the
/// gap (a closed line stays closed).
fn roughen(pts: &[P2], rounds: u32, rough: f64, rng: &mut SplitMix) -> Vec<P2> {
    let mut cur = pts.to_vec();
    for _ in 0..rounds {
        let mut next = Vec::with_capacity(cur.len() * 2);
        for w in cur.windows(2) {
            let (a, b) = (w[0], w[1]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let k = (rng.unit() - 0.5) * rough;
            next.push(a);
            next.push([(a[0] + b[0]) * 0.5 - dy * k, (a[1] + b[1]) * 0.5 + dx * k]);
        }
        if let Some(last) = cur.last() {
            next.push(*last);
        }
        cur = next;
    }
    cur
}

/// Chaikin's corner cutting, the ends kept.
fn smooth(pts: &[P2], rounds: u32) -> Vec<P2> {
    let mut cur = pts.to_vec();
    for _ in 0..rounds {
        if cur.len() < 3 {
            return cur;
        }
        let mut next = vec![cur[0]];
        for w in cur.windows(2) {
            let (a, b) = (w[0], w[1]);
            next.push([a[0] * 0.75 + b[0] * 0.25, a[1] * 0.75 + b[1] * 0.25]);
            next.push([a[0] * 0.25 + b[0] * 0.75, a[1] * 0.25 + b[1] * 0.75]);
        }
        next.push(cur[cur.len() - 1]);
        cur = next;
    }
    cur
}

const ONSETS: [&str; 16] = [
    "k", "v", "th", "s", "m", "r", "dr", "sk", "gl", "br", "t", "n", "w", "z", "h", "qu",
];
const VOWELS: [&str; 9] = ["a", "e", "i", "o", "u", "ae", "ei", "ou", "y"];
const CODAS: [&str; 10] = ["", "n", "r", "l", "s", "th", "sk", "rn", "ld", "x"];

/// An invented word of two or three syllables, capitalized.
pub fn invent_name(rng: &mut SplitMix) -> String {
    let syllables = 2 + rng.below(2);
    let mut s = String::new();
    for k in 0..syllables {
        s.push_str(ONSETS[rng.below(ONSETS.len())]);
        s.push_str(VOWELS[rng.below(VOWELS.len())]);
        if k + 1 == syllables || rng.unit() < 0.3 {
            s.push_str(CODAS[rng.below(CODAS.len())]);
        }
    }
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// The island: its height field, its features (coasts, rivers, roads, contours, in that order) and its names.
#[derive(Clone, Debug)]
pub struct Island {
    pub seed: u64,
    pub name: String,
    pub height: Terrain,
    pub features: Vec<Feature>,
    pub places: Vec<Place>,
}

impl Island {
    /// The whole world the island lies in.
    pub fn world() -> WorldBox {
        WorldBox::new([0.0, 0.0], [WIDTH, HEIGHT])
    }

    /// Grows the island of `seed`.
    pub fn generate(seed: u64) -> Island {
        let mut rng = SplitMix::new(seed ^ 0x6d61_705f_7669_6577);
        let noise = rng.next_u64();
        let (nx, ny) = ((WIDTH / CELL) as usize + 1, (HEIGHT / CELL) as usize + 1);
        let mut h = Vec::with_capacity(nx * ny);
        for j in 0..ny {
            for i in 0..nx {
                let (x, y) = (i as f64 * CELL, j as f64 * CELL);
                let u = (x - WIDTH * 0.5) / (WIDTH * 0.42);
                let v = (y - HEIGHT * 0.5) / (HEIGHT * 0.40);
                h.push(shaped(x, y, (u * u + v * v).sqrt(), fbm(noise, x, y)) as f32);
            }
        }
        let height = Terrain {
            nx,
            ny,
            cell: CELL,
            h,
        };
        let mut features = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let mut fresh = |rng: &mut SplitMix| loop {
            let n = invent_name(rng);
            if !names.contains(&n) {
                names.push(n.clone());
                return n;
            }
        };

        // the coast: every closed loop of the zero line long enough to be land, the longest first
        let mut loops: Vec<Vec<P2>> = height
            .contours(0.0)
            .into_iter()
            .filter(|l| l.len() > 3 && dist(l[0], l[l.len() - 1]) < 1e-6 && length(l) > 40.0)
            .collect();
        loops.sort_by(|a, b| length(b).total_cmp(&length(a)));
        for l in &loops {
            features.push(Feature {
                class: class::COAST,
                first_zoom: f64::NEG_INFINITY,
                width_px: 1.5,
                points: roughen(l, 2, 0.5, &mut rng),
            });
        }

        // rivers: from the highest summits, downhill to the sea
        let mut summits: Vec<(f32, usize, usize)> = Vec::new();
        for j in (2..ny - 2).step_by(3) {
            for i in (2..nx - 2).step_by(3) {
                let z = height.at(i, j);
                if z > 0.25
                    && (0..9)
                        .all(|k| (k == 4) || height.at(i + k % 3 * 2 - 2, j + k / 3 * 2 - 2) <= z)
                {
                    summits.push((z, i, j));
                }
            }
        }
        summits.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut sources: Vec<(usize, usize)> = Vec::new();
        for (_, i, j) in summits {
            let p = [i as f64 * CELL, j as f64 * CELL];
            if sources
                .iter()
                .all(|(a, b)| dist(p, [*a as f64 * CELL, *b as f64 * CELL]) > 70.0)
            {
                sources.push((i, j));
            }
            if sources.len() == 14 {
                break;
            }
        }
        // each land cell drains to one neighbor, pits filled (a priority flood from the sea), so every river finds
        // the coast; a river that meets one already drawn joins it there
        let down = height.drainage();
        let mut wet = vec![false; nx * ny];
        let mut rivers: Vec<Vec<P2>> = Vec::new();
        for &(si, sj) in &sources {
            let mut c = sj * nx + si;
            let mut path = vec![[si as f64 * CELL, sj as f64 * CELL]];
            let mut ends = false;
            while let Some(next) = down[c] {
                let joins = wet[c];
                wet[c] = true;
                c = next;
                path.push([(c % nx) as f64 * CELL, (c / nx) as f64 * CELL]);
                if joins || height.h[c] < 0.0 {
                    ends = true;
                    break;
                }
            }
            wet[c] = true;
            if ends && length(&path) > 60.0 {
                rivers.push(smooth(&roughen(&path, 1, 0.3, &mut rng), 2));
            }
        }
        rivers.sort_by(|a, b| length(b).total_cmp(&length(a)));
        let mut places: Vec<Place> = Vec::new();
        let place = |name: String, at: P2, (first_zoom, last_zoom): (f64, f64), rank: u8| Place {
            size_px: label_size(&name, rank),
            name,
            at,
            first_zoom,
            last_zoom,
            rank,
        };
        let from = |z: f64| (z, f64::INFINITY);
        for (k, r) in rivers.iter().enumerate() {
            features.push(Feature {
                class: class::RIVER,
                first_zoom: match k {
                    0..3 => f64::NEG_INFINITY,
                    3..7 => -0.75,
                    _ => 0.25,
                },
                width_px: 1.0,
                points: r.clone(),
            });
        }

        // towns on the low land near the shore, spread out; a road joins them round the island
        let centre = [WIDTH * 0.5, HEIGHT * 0.5];
        let mut towns: Vec<P2> = Vec::new();
        for _ in 0..4000 {
            let p = [rng.unit() * WIDTH, rng.unit() * HEIGHT];
            let z = height.sample(p);
            if (0.03..0.2).contains(&z) && towns.iter().all(|t| dist(*t, p) > 200.0) {
                towns.push(p);
            }
            if towns.len() == 7 {
                break;
            }
        }
        towns.sort_by(|a, b| {
            let ang = |p: &P2| (p[1] - centre[1]).atan2(p[0] - centre[0]);
            ang(a).total_cmp(&ang(b))
        });
        for w in 0..towns.len().saturating_sub(1) {
            let (a, b) = (towns[w], towns[w + 1]);
            let n = (dist(a, b) / 12.0).ceil().max(2.0) as usize;
            let phase = rng.unit() * std::f64::consts::TAU;
            let mut road: Vec<P2> = (0..=n)
                .map(|k| {
                    let t = k as f64 / n as f64;
                    let wob = (t * std::f64::consts::PI).sin() * (t * 9.0 + phase).sin() * 10.0;
                    let (dx, dy) = ((b[0] - a[0]) / n as f64, (b[1] - a[1]) / n as f64);
                    let len = (dx * dx + dy * dy).sqrt().max(1e-9);
                    [
                        a[0] + (b[0] - a[0]) * t - dy / len * wob,
                        a[1] + (b[1] - a[1]) * t + dx / len * wob,
                    ]
                })
                .collect();
            // a road keeps to the land: a point over the sea is walked toward the island's middle
            for p in road.iter_mut() {
                for _ in 0..80 {
                    if height.sample(*p) >= 0.04 {
                        break;
                    }
                    let (dx, dy) = (centre[0] - p[0], centre[1] - p[1]);
                    let l = (dx * dx + dy * dy).sqrt().max(1e-9);
                    *p = [p[0] + dx / l * 4.0, p[1] + dy / l * 4.0];
                }
            }
            features.push(Feature {
                class: class::ROAD,
                first_zoom: 0.0,
                width_px: 1.0,
                points: smooth(&road, 2),
            });
        }

        // contours: the land's shape, finer heights from closer zooms
        for step in 0..8 {
            let level = 0.15 + 0.1 * step as f32;
            let first = -0.75 + 0.3 * f64::from(step);
            for l in height.contours(level) {
                if length(&l) > 30.0 {
                    features.push(Feature {
                        class: class::CONTOUR,
                        first_zoom: first,
                        width_px: 0.75,
                        points: smooth(&l, 1),
                    });
                }
            }
        }

        // names: the island (until the view is well inside it), its towns, its summits, the valleys its rivers cut,
        // and hamlets on its roads and rivers. The zooms suit a whole-island view near zoom -1.3 (a card ~900 px wide).
        let name = fresh(&mut rng);
        places.push(place(name.clone(), centre, (f64::NEG_INFINITY, -0.25), 0));
        for t in &towns {
            let n = fresh(&mut rng);
            places.push(place(n, *t, from(-1.75), 1));
        }
        for &(i, j) in sources.iter().take(6) {
            let n = format!("{} Fell", fresh(&mut rng));
            places.push(place(n, [i as f64 * CELL, j as f64 * CELL], from(0.0), 2));
        }
        for r in &rivers {
            let at = r[r.len() * 2 / 5];
            let n = format!("{} Vale", fresh(&mut rng));
            places.push(place(n, at, from(1.0), 2));
        }
        let lines: Vec<&Feature> = features
            .iter()
            .filter(|f| f.class == class::ROAD || f.class == class::RIVER)
            .collect();
        for k in 0..24 {
            if lines.is_empty() {
                break;
            }
            let line = lines[k % lines.len()];
            let at = line.points[rng.below(line.points.len())];
            let n = fresh(&mut rng);
            places.push(place(n, at, from(1.75 + 0.1 * (k % 8) as f64), 3));
        }
        Island {
            seed,
            name,
            height,
            features,
            places,
        }
    }
}

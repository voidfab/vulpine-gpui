//! The point feed's test scene, made of numbers only: a ground of three crossed ridges, a few boxes and a few thin
//! posts standing on it, all placed from a seed (no file, no real place). It is a [`RangeField`] (a ray cast) and
//! knows each point's distance to its surface ([`Yard::distance`]), so a test can hold every return to the scene
//! without casting again.

use super::{Bands, RangeField};

/// One sine ridge of the ground: height `amp * sin(kx * x + kz * z + phase)`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ridge {
    amp: f32,
    kx: f32,
    kz: f32,
    phase: f32,
}

/// An axis-aligned block (a box or a post), world units, y up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Upright {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Upright {
    /// The signed distance from `p` to the block (negative inside).
    pub fn distance(&self, p: [f32; 3]) -> f32 {
        let mut outside = 0.0f32;
        let mut inside = f32::NEG_INFINITY;
        for ((lo, hi), at) in self.min.iter().zip(self.max).zip(p) {
            let c = (lo + hi) * 0.5;
            let h = (hi - lo) * 0.5;
            let d = (at - c).abs() - h;
            outside += d.max(0.0).powi(2);
            inside = inside.max(d);
        }
        outside.sqrt() + inside.min(0.0)
    }

    /// Where a ray enters the block, if it does within `max` (slab test).
    pub fn cast(&self, o: [f32; 3], d: [f32; 3], max: f32) -> Option<f32> {
        let (mut t0, mut t1) = (0.0f32, max);
        for (((o, d), lo), hi) in o.into_iter().zip(d).zip(self.min).zip(self.max) {
            if d.abs() < 1e-9 {
                if o < lo || o > hi {
                    return None;
                }
                continue;
            }
            let (mut n, mut f) = ((lo - o) / d, (hi - o) / d);
            if n > f {
                std::mem::swap(&mut n, &mut f);
            }
            t0 = t0.max(n);
            t1 = t1.min(f);
            if t0 > t1 {
                return None;
            }
        }
        Some(t0)
    }
}

/// The seeded yard (see the module).
#[derive(Clone, Debug, PartialEq)]
pub struct Yard {
    pub seed: u64,
    ridges: [Ridge; 3],
    /// The boxes first, then the posts.
    pub blocks: Vec<Upright>,
    pub boxes: usize,
}

/// A small seeded generator (splitmix64 over a counter).
struct Seq(u64);

impl Seq {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(1);
        super::unit(super::mix(self.0))
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

impl Yard {
    /// The yard for `seed`: three ridges, four boxes and four posts in a ring 2 to 9 units from the sensor's foot.
    pub fn new(seed: u64) -> Yard {
        let mut s = Seq(super::mix(seed ^ 0x5eed_ba11));
        let ridges = std::array::from_fn(|i| {
            let wavelength = s.range(3.0, 7.0);
            let k = std::f32::consts::TAU / wavelength;
            let a = s.range(0.0, std::f32::consts::PI) + i as f32 * 1.05;
            Ridge {
                amp: s.range(0.05, 0.11),
                kx: k * a.cos(),
                kz: k * a.sin(),
                phase: s.range(0.0, std::f32::consts::TAU),
            }
        });
        let mut yard = Yard {
            seed,
            ridges,
            blocks: Vec::new(),
            boxes: 0,
        };
        // (center x, center z, footprint radius) of what stands so far
        let mut placed: Vec<(f32, f32, f32)> = Vec::new();
        for i in 0..8 {
            let post = i >= 4;
            for _ in 0..64 {
                let bearing = s.range(0.0, std::f32::consts::TAU);
                let dist = s.range(if post { 2.0 } else { 3.0 }, if post { 9.0 } else { 8.0 });
                let (hx, hz, tall) = if post {
                    (0.07, 0.07, s.range(2.2, 3.0))
                } else {
                    (s.range(0.3, 0.8), s.range(0.3, 0.8), s.range(0.5, 1.4))
                };
                let (x, z) = (dist * bearing.sin(), dist * bearing.cos());
                let r = hx.max(hz) * std::f32::consts::SQRT_2;
                if placed
                    .iter()
                    .any(|(px, pz, pr)| ((x - px).powi(2) + (z - pz).powi(2)).sqrt() < r + pr + 0.6)
                {
                    continue;
                }
                let foot = yard.ground(x, z);
                // sunk well below the ground's rise across its footprint, so no gap shows under it
                yard.blocks.push(Upright {
                    min: [x - hx, foot - 0.4, z - hz],
                    max: [x + hx, foot + tall, z + hz],
                });
                placed.push((x, z, r));
                yard.boxes += usize::from(!post);
                break;
            }
        }
        yard
    }

    /// The ground's height at (x, z).
    pub fn ground(&self, x: f32, z: f32) -> f32 {
        self.ridges
            .iter()
            .map(|r| r.amp * (r.kx * x + r.kz * z + r.phase).sin())
            .sum()
    }

    /// The ground's slope at (x, z): d height / dx, d height / dz.
    pub fn slope(&self, x: f32, z: f32) -> (f32, f32) {
        self.ridges.iter().fold((0.0, 0.0), |(gx, gz), r| {
            let c = r.amp * (r.kx * x + r.kz * z + r.phase).cos();
            (gx + c * r.kx, gz + c * r.kz)
        })
    }

    /// The ground's steepest slope anywhere (a bound: the sum of each ridge's).
    pub fn steepest(&self) -> f32 {
        self.ridges
            .iter()
            .map(|r| r.amp * (r.kx * r.kx + r.kz * r.kz).sqrt())
            .sum()
    }

    /// The ground's highest point anywhere (a bound).
    pub fn top(&self) -> f32 {
        self.ridges.iter().map(|r| r.amp).sum()
    }

    /// The distance from `p` to the nearest surface: the blocks' exact distances, and the ground's height gap scaled
    /// by its slope there (to first order, the distance to the ground).
    pub fn distance(&self, p: [f32; 3]) -> f32 {
        let (gx, gz) = self.slope(p[0], p[2]);
        let ground = (p[1] - self.ground(p[0], p[2])).abs() / (1.0 + gx * gx + gz * gz).sqrt();
        self.blocks
            .iter()
            .map(|b| b.distance(p).abs())
            .fold(ground, f32::min)
    }

    /// Where a ray meets the ground: a march that never steps past it (each step the height gap over the steepest
    /// rate the gap can close), accepted within a tenth of a millimeter.
    fn cast_ground(&self, o: [f32; 3], d: [f32; 3], max: f32) -> Option<f32> {
        let top = self.top();
        let mut t = 0.0;
        if o[1] > top {
            if d[1] >= 0.0 {
                return None;
            }
            t = (o[1] - top) / -d[1];
        }
        let rate = (1.0 + self.steepest().powi(2)).sqrt();
        for _ in 0..400 {
            if t > max {
                return None;
            }
            let p = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
            let gap = p[1] - self.ground(p[0], p[2]);
            if gap < 1e-4 {
                return Some(t);
            }
            if d[1] >= 0.0 && p[1] > top {
                return None;
            }
            t += gap / rate;
        }
        None
    }

    /// The spans the yard is read against for color: range from the sensor, and height from the ground's lowest to
    /// the tallest post.
    pub fn bands(&self, max_range: f32) -> Bands {
        let tallest = self.blocks.iter().map(|b| b.max[1]).fold(1.0, f32::max);
        Bands {
            range: (0.5, max_range),
            height: (-self.top(), tallest),
        }
    }
}

impl RangeField for Yard {
    fn cast(&self, origin: [f32; 3], dir: [f32; 3], max: f32) -> Option<f32> {
        let ground = self.cast_ground(origin, dir, max);
        self.blocks
            .iter()
            .filter_map(|b| b.cast(origin, dir, max))
            .fold(ground, |near, t| Some(near.map_or(t, |n: f32| n.min(t))))
    }
}

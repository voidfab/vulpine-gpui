//! Two koi, in half-cell coordinates. Adapted from ascii-koi (Copyright
//! 2026 Jerry Xiao, Apache-2.0, LICENSE-APACHE). The long spine option is
//! after koi-no-yume (MIT, LICENSE-koi-no-yume). Here the seed is explicit,
//! water can sleep, and drawing twice never moves a fin.

use crate::wave::Pond;
use std::f64::consts::{PI, TAU};

mod raster;
pub use raster::PondPigment;

const SHORT: usize = 12;
const LONG: usize = 14;
const SPACING: f64 = 3.;

#[derive(Clone, Copy, Debug, Default)]
struct Point(f64, f64);

impl Point {
    fn distance(self, other: Self) -> f64 {
        (self.0 - other.0).hypot(self.1 - other.1)
    }

    fn towards(self, other: Self) -> f64 {
        (other.1 - self.1).atan2(other.0 - self.0)
    }

    fn offset(self, angle: f64, along: f64, across: f64) -> Self {
        let (s, c) = angle.sin_cos();
        Self(
            self.0 + c * along - s * across,
            self.1 + s * along + c * across,
        )
    }
}

#[derive(Debug)]
struct Seed(u32);

impl Seed {
    // Mulberry32 as used by the upstream GIF harness, without its forced
    // trajectory, rest override or pre-roll.
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let mut z = (self.0 ^ (self.0 >> 15)).wrapping_mul(self.0 | 1);
        z ^= z.wrapping_add((z ^ (z >> 7)).wrapping_mul(z | 61));
        f64::from(z ^ (z >> 14)) / 4294967296.
    }
}

#[derive(Debug)]
struct Fish {
    spine: [Point; LONG],
    ribbon: [Point; SHORT],
    joints: usize,
    s: f64,
    phase: f64,
    speed: f64,
    size: f64,
    center: Point,
    range: Point,
    rest: f64,
    next: f64,
}

fn angle_delta(angle: f64) -> f64 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// Follow each joint's previous position, not the head's bearing. Only
/// the first neck joint turns freely; even the ribbon has a bend limit.
fn follow(chain: &mut [Point], mut root: Point, mut axis: Option<f64>, spacing: f64, bend: f64) {
    for point in chain {
        let aim = root.towards(*point);
        let angle = match axis {
            Some(a) if root.distance(*point) < 1e-9 => a,
            Some(a) => a + angle_delta(aim - a).clamp(-bend, bend),
            None => aim,
        };
        *point = root.offset(angle, spacing, 0.);
        root = *point;
        axis = Some(angle);
    }
}

impl Fish {
    fn spawn(second: bool, dims: Point, seed: &mut Seed, joints: usize) -> Self {
        let Point(w, h) = dims;
        let next = 6000. + 14000. * seed.unit();
        let edge = (4. * seed.unit()) as u8;
        let position = seed.unit();
        let start = |i: usize| {
            let d = 3. + SPACING * i as f64;
            match edge {
                0 => Point(w * position, -d),
                1 => Point(w * position, h + d),
                2 => Point(-d, h * position),
                _ => Point(w + d, h * position),
            }
        };
        let (phase, speed, size, center, range) = if second {
            (
                2.1,
                0.023,
                0.8,
                Point(w * 0.6, h * 0.42),
                Point(w * 0.24, h * 0.22),
            )
        } else {
            (
                0.,
                0.018,
                1.,
                Point(w * 0.42, h * 0.5),
                Point(w * 0.3, h * 0.26),
            )
        };
        // The longer tails need room to turn. Put their two orbits on
        // opposite diagonals, without changing the 12-joint port's path.
        let (center, range) = if joints == LONG && second {
            (Point(w * 0.66, h * 0.56), Point(w * 0.21, h * 0.24))
        } else if joints == LONG {
            (Point(w * 0.34, h * 0.41), Point(w * 0.20, h * 0.21))
        } else {
            (center, range)
        };
        Self {
            spine: std::array::from_fn(start),
            ribbon: std::array::from_fn(|i| start(joints + i)),
            joints,
            s: phase,
            phase,
            speed,
            size: if w < 64. { size * 0.5 } else { size },
            center,
            range,
            rest: 0.,
            next,
        }
    }

    fn lead(&self, dims: Point) -> Point {
        let (s, p) = (self.s, self.phase);
        let inset = |v: f64, extent: f64| {
            let margin = 12_f64.min(extent * 0.45);
            v.clamp(margin, extent - margin)
        };
        Point(
            inset(
                self.center.0 + self.range.0 * ((s + p).sin() + 0.33 * (2.7 * s + p + 1.3).sin()),
                dims.0,
            ),
            inset(
                self.center.1
                    + self.range.1 * ((0.9 * s + p).cos() + 0.42 * (1.6 * s + p + 0.5).sin()),
                dims.1,
            ),
        )
    }

    fn tail(&self) -> (Point, f64) {
        let tip = self.spine[self.joints - 1];
        let axis = self.spine[self.joints - 2].towards(tip);
        (
            tip.offset(axis, 5.6 * self.size, (4. * self.s).sin() * 1.2 * self.size),
            axis,
        )
    }

    fn advance(
        &mut self,
        other: &Self,
        ms: f64,
        seed: &mut Seed,
        dims: Point,
        pointer: Option<[f64; 2]>,
    ) {
        let n = ms / 33.;
        if self.rest > 0. {
            self.rest -= ms;
            self.s += self.speed * n * 0.15;
        } else {
            self.next -= ms;
            if self.next <= 0. {
                self.rest = 2500. + 4000. * seed.unit();
                self.next = 9000. + 16000. * seed.unit();
            }
            self.s += self.speed * n;
        }
        let head = self.spine[0];
        let mut target = self.lead(dims);
        let mut repel = |point: Point, reach: f64, strength: f64| {
            let d = head.distance(point);
            if d <= 0.001 || d >= reach {
                return false;
            }
            let gain = (reach - d) * strength / d;
            target.0 += (head.0 - point.0) * gain;
            target.1 += (head.1 - point.1) * gain;
            true
        };
        if pointer.is_some_and(|[x, y]| repel(Point(x, y * 2.), 24., 0.5)) {
            self.rest = 0.;
        }
        if let Some(&nearest) = other.spine[..other.joints]
            .iter()
            .min_by(|&&a, &&b| head.distance(a).total_cmp(&head.distance(b)))
        {
            let clearance = if self.joints == LONG { 7. } else { 5. };
            repel(nearest, clearance * (1. + self.size + other.size), 0.9);
        }
        let cap = n * if self.rest > 0. { 0.3 } else { 1.1 };
        let ease = (1. - 0.84_f64.powf(n)).min(cap / head.distance(target).max(f64::EPSILON));
        let next = Point(
            head.0 + (target.0 - head.0) * ease,
            head.1 + (target.1 - head.1) * ease,
        );
        self.spine[0] = next;
        follow(&mut self.spine[1..self.joints], next, None, SPACING, 0.22);
        let (root, axis) = self.tail();
        follow(
            &mut self.ribbon,
            root,
            Some(axis),
            0.22 * SPACING * self.size,
            0.35,
        );
    }
}

/// One pair in one shoal. The regular twelve-joint body and the longer
/// fourteen-joint silhouette share the same steering and rest schedule.
#[derive(Debug)]
pub struct Swimmer {
    seed: Seed,
    fish: Option<[Fish; 2]>,
    dims: [usize; 2],
    joints: usize,
}

impl Swimmer {
    pub fn new(seed: u32) -> Self {
        Self {
            seed: Seed(seed),
            fish: None,
            dims: [0; 2],
            joints: SHORT,
        }
    }

    pub fn long_finned(seed: u32) -> Self {
        Self {
            joints: LONG,
            ..Self::new(seed)
        }
    }

    /// Head positions in the half-height pixel raster, in drawing order.
    pub fn heads(&self) -> [[f64; 2]; 2] {
        self.fish.as_ref().map_or([[0.; 2]; 2], |pair| {
            pair.each_ref().map(|f| [f.spine[0].0, f.spine[0].1])
        })
    }

    /// Advances the shoal and the pond together. Resting fish drift if the
    /// scene is awake but do not keep a quiet window redrawing for wakes.
    pub fn step(&mut self, dt_ms: f64, pond: &mut Pond) -> bool {
        let [w, h] = pond.size();
        let dims = Point(w as f64, (h * 2) as f64);
        if self.dims != [w, h] {
            self.dims = [w, h];
            self.fish = Some(
                [false, true].map(|second| Fish::spawn(second, dims, &mut self.seed, self.joints)),
            );
        }
        let Some([first, second]) = &mut self.fish else {
            return false;
        };
        let ms = if dt_ms.is_finite() {
            dt_ms.clamp(0., 100.)
        } else {
            0.
        };
        // Sequential separation: Sanke sees Kōhaku's new pose.
        first.advance(second, ms, &mut self.seed, dims, pond.pointer());
        second.advance(first, ms, &mut self.seed, dims, pond.pointer());
        let moving = first.rest <= 0. || second.rest <= 0.;
        let water = pond.advance(ms, |pond| {
            for f in [&*first, &*second] {
                if f.rest <= 0. {
                    let Point(x, y) = f.spine[0];
                    pond.disturb(x, y / 2., 0.18);
                    let Point(x, y) = f.spine[f.joints - 1];
                    pond.disturb(x, y / 2., 0.12);
                }
            }
        });
        moving || water
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prism_pond_rest_is_seeded_and_a_pointer_startles_the_near_fish() {
        let mut pair = Swimmer::new(12345);
        let mut pond = Pond::new(96, 32);
        for _ in 0..528 {
            pair.step(33., &mut pond);
        }
        assert!(pair.fish.as_ref().unwrap().iter().all(|f| f.rest <= 0.));
        pair.step(33., &mut pond);
        let second = &pair.fish.as_ref().unwrap()[1];
        assert!((2500.0..6500.).contains(&second.rest));
        assert!((9000.0..25000.).contains(&second.next));
        let phase = second.s;
        pair.step(33., &mut pond);
        assert!((pair.fish.as_ref().unwrap()[1].s - phase - 0.023 * 0.15).abs() < 1e-10);
        let [x, y] = pair.heads()[1];
        pond.set_pointer(Some([x + 1., y / 2.]));
        pair.step(33., &mut pond);
        assert_eq!(pair.fish.as_ref().unwrap()[1].rest, 0.);
    }

    #[test]
    fn prism_pond_both_spines_hold_their_bend_and_repainting_is_pure() {
        for mut pair in [Swimmer::new(12345), Swimmer::long_finned(12345)] {
            let mut pond = Pond::new(96, 32);
            for _ in 0..100 {
                pair.step(33., &mut pond);
                for f in pair.fish.as_ref().unwrap() {
                    for p in f.spine[..f.joints].windows(3) {
                        let bend = angle_delta(p[0].towards(p[1]) - p[1].towards(p[2]));
                        assert!(bend.abs() <= 0.220001);
                        assert!((p[1].distance(p[2]) - SPACING).abs() < 1e-8);
                    }
                }
            }
            let mut pixels = vec![0; 96 * 64];
            assert!(pair.raster(&mut pixels, 96, 32));
            assert!(pixels.contains(&(PondPigment::Eye as u8)));
            assert!(pixels.contains(&(PondPigment::Petal as u8)));
            let first = pixels.clone();
            assert!(pair.raster(&mut pixels, 96, 32));
            assert_eq!(first, pixels);
            assert!(!pair.raster(&mut pixels, 48, 64));
            for f in pair.fish.as_mut().unwrap() {
                f.rest = 6000.;
            }
            assert!((0..175).any(|_| !pair.step(33., &mut pond)));
        }
        assert_eq!(PondPigment::glyph(0, 0), None);
        assert_eq!(PondPigment::glyph(0, 1), Some(('*', PondPigment::Pearl)));
        assert_eq!(PondPigment::glyph(1, 3), Some(('#', PondPigment::Pearl)));
        assert_eq!(
            PondPigment::glyph(PondPigment::Eye as u8, 1),
            Some(('•', PondPigment::Eye))
        );
    }
}

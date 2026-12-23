//! Iris: an empty disc with a ring of fine fibers round it, woven from two families that lean opposite ways. It swells
//! with a level, leans toward a point, and a flare stretches the fibers into rays that close again.
//!
//! - The rim is [`ripple::Ring`](crate::ripple::Ring): a change of level kicks it, and the fibers stand on its water,
//!   so no two breaths look alike.
//! - [`FibreRing::level`] and [`FibreRing::lean`] glide on critically damped [`Spring`]s.
//! - [`FibreRing::flare`] runs round the ring from an angle and draws the fibers into a corona: straight rays along the
//!   ring's radii, one in [`STREAMERS`] long and the rest short, each fading to its tip. A fiber straightens before it
//!   lengthens. Then the flare pulls them in a little too far and lets them stand again.
//! - A faint swirl of grains lies among the fibers. A flare turns it by one whole sector of a pattern that repeats, so
//!   it too comes back to the picture it left.
//! - Every point is held between the disc and the reach by the way it is built. Once calm the fibers are the ones a
//!   fresh iris of the same seed and level has, to the bit, and [`FibreRing::needs_frame`] is false.
//!
//! The center is (0, 0), y down, lengths in the spec's own units. Pure and seeded: numbers only, no color and no
//! toolkit; an original design.

use std::f32::consts::{PI, TAU};

use crate::cellfx::mix;
use crate::easing::smoothstep;
use crate::ripple::{Ring, Water};
use crate::{Spring, SpringConfig};

/// Points in a fiber's line, root to tip.
pub const FIBRE_POINTS: usize = 6;
/// One fiber in this many flares into a long ray.
pub const STREAMERS: usize = 8;
/// How much of its light a full ray has lost at its tip.
const FADE: f32 = 0.85;
/// The grains repeat this many times round the ring.
const SECTORS: usize = 5;
/// Nodes in the rim's water, and what it is like: quick to calm, so a breath is over before the next is due.
const NODES: usize = 96;
const RIM: Water = Water {
    speed: 16.0,
    spring: 90.0,
    damping: 19.0,
    viscosity: 3.0,
    swing: 8.0,
    kick: 100.0,
    wide: 5.0,
    swell: 0.0,
    swell_attack: 0.05,
    swell_release: 0.35,
    rest: 0.01,
    variety: 0.5,
};
/// One fiber's flare, seconds, and how much later the far side of the ring starts.
const FLARE: f64 = 0.95;
const ROUND: f64 = 0.14;
/// How far into its opening a fiber is straight; from there it lengthens.
const STRAIGHT: f32 = 0.4;
/// Flares under way at once; one more is not taken.
const FLARES: usize = 6;
/// A level change this big kicks the rim in full.
const BREATH: f32 = 0.12;

/// An iris's make. Lengths are the host's own units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FibreRingSpec {
    pub fibres: usize,
    /// Rounded down to a whole number of sectors.
    pub grains: usize,
    /// The empty disc's radius, and the farthest a ray reaches.
    pub disc: f32,
    pub reach: f32,
    /// No motion: a level takes at once, and nothing leans or flares.
    pub still: bool,
}

impl FibreRingSpec {
    pub const DEFAULT: FibreRingSpec = FibreRingSpec {
        fibres: 480,
        grains: 180,
        disc: 40.0,
        reach: 76.0,
        still: false,
    };
}

/// A fiber as it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingFibre {
    /// Its line, root to tip.
    pub at: [(f32, f32); FIBRE_POINTS],
    /// How bright, 0..1.
    pub light: f32,
    /// How much of a ray it is now: 0 calm, 1 fully drawn out.
    pub ray: f32,
}

impl RingFibre {
    /// How bright it is `t` (0..1) of the way from root to tip: a calm fiber evenly, a ray less and less.
    pub fn light_at(&self, t: f32) -> f32 {
        self.light * (1.0 - FADE * self.ray * t)
    }
}

/// Which of `n` brightness bands a light (0..1) falls in, so a host can draw a band as one path.
pub fn band(light: f32, n: usize) -> usize {
    ((light * n as f32) as usize).min(n.saturating_sub(1))
}

/// A grain of the swirl: where, and how bright (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwirlGrain {
    pub x: f32,
    pub y: f32,
    pub light: f32,
}

/// What a fiber is born with. Lengths are shares of the ring's width.
#[derive(Clone, Copy, Debug)]
struct Strand {
    angle: f32,
    dir: (f32, f32),
    root: f32,
    long: f32,
    /// How far round its tip lies from its root, radians.
    curl: f32,
    /// How long a ray it flares into.
    ray: f32,
    light: f32,
}

#[derive(Clone, Copy, Debug)]
struct Mote {
    angle: f32,
    at: f32,
    light: f32,
    /// Sectors a flare turns it by.
    turns: f32,
}

/// See the module's words.
#[derive(Clone, Debug)]
pub struct FibreRing {
    spec: FibreRingSpec,
    seed: u32,
    strands: Vec<Strand>,
    motes: Vec<Mote>,
    rim: Ring,
    level: Spring,
    lean: [Spring; 2],
    /// Each flare's start and the angle it sets out from.
    flares: Vec<(f64, f32)>,
    breaths: u32,
    fibres: Vec<RingFibre>,
    grains: Vec<SwirlGrain>,
    now: f64,
    moving: bool,
}

/// When a spring at rest came to rest, on any host's clock.
const LONG_AGO: f64 = -1.0e9;

fn at_rest(v: f64, config: SpringConfig) -> Spring {
    Spring::new(v, v, 0.0, config, LONG_AGO)
}

fn share(n: u32) -> f32 {
    (mix(n) >> 8) as f32 / (1u32 << 24) as f32
}

/// How far a flare has drawn a fiber out, and how far it has pulled it in after, at `p` (0..1) of its time.
fn flare_at(p: f32) -> (f32, f32) {
    if p <= 0.0 || p >= 1.0 {
        return (0.0, 0.0);
    }
    let out = smoothstep(0.0, 0.18, p) * (1.0 - smoothstep(0.22, 0.74, p));
    let q = ((p - 0.45) / 0.55).max(0.0);
    let dip = if q > 0.0 { (PI * q).sin().powi(2) } else { 0.0 };
    (out, dip)
}

/// `x` held under 1, unchanged while small.
fn held(x: f32) -> f32 {
    x / (1.0 + x * x * x).cbrt()
}

impl FibreRing {
    /// Calm at `level` (0..1).
    pub fn new(spec: FibreRingSpec, seed: u32, level: f32) -> FibreRing {
        let spec = FibreRingSpec {
            disc: spec.disc.max(0.0),
            reach: spec.reach.max(spec.disc.max(0.0)),
            ..spec
        };
        let n = spec.fibres.max(1);
        let phases: [f32; 3] =
            std::array::from_fn(|i| TAU * share(mix(seed) ^ (0x51d0 + i as u32)));
        let strands = (0..n)
            .map(|i| {
                let u = |k: u32| share(mix(seed ^ (i as u32).wrapping_mul(0x9e37_79b9)) ^ k);
                let angle = TAU * (i as f32 + 0.8 * (u(0) - 0.5)) / n as f32;
                // tufts: slow waves round the ring, so it is never a comb
                let tuft = 0.5
                    + 0.175 * (3.0 * angle + phases[0]).sin()
                    + 0.175 * (7.0 * angle + phases[1]).sin()
                    + 0.15 * (16.0 * angle + phases[2]).sin();
                let long = 0.30 + 0.45 * tuft + 0.25 * u(1) * u(1);
                // two families leaning opposite ways, the under one shorter and dimmer: a weave
                let under = u(2) < 0.42;
                let curl = 0.55 + 0.40 * u(4);
                // one long ray in every STREAMERS neighbors, at a place of its own in each
                let group = share(mix(seed.rotate_left(5) ^ (0x57e4 + (i / STREAMERS) as u32)));
                let streams = (group * STREAMERS as f32) as usize == i % STREAMERS;
                Strand {
                    angle,
                    dir: (angle.cos(), angle.sin()),
                    root: 0.02 + 0.22 * u(3) * u(3),
                    long: if under { 0.8 * long } else { long },
                    curl: if under { -0.75 * curl } else { curl },
                    ray: if streams {
                        0.74 + 0.14 * u(5)
                    } else {
                        0.19 + 0.21 * u(5) * u(5)
                    },
                    light: if under {
                        0.10 + 0.45 * long * u(1)
                    } else {
                        0.15 + 0.80 * long * (0.35 + 0.65 * u(0))
                    },
                }
            })
            .collect();
        let per = spec.grains / SECTORS;
        let motes = (0..per * SECTORS)
            .map(|i| {
                let (k, sector) = ((i % per) as u32, i / per);
                let u = |j: u32| share(mix(seed.rotate_left(9) ^ (k + 1)) ^ (0xa5 + j));
                let at = 0.06 + 0.86 * u(1).powf(1.4);
                Mote {
                    angle: TAU * (sector as f32 + u(0)) / SECTORS as f32,
                    at,
                    light: 0.12 + 0.5 * u(2) * u(2),
                    turns: if at < 0.4 { 2.0 } else { 1.0 },
                }
            })
            .collect();
        let glide = SpringConfig::from_response(0.42, 1.0).with_rest(0.002, 0.02);
        let sway = SpringConfig::from_response(0.45, 1.0).with_rest(0.004, 0.04);
        let mut rim = Ring::with_water(NODES, u64::from(seed), RIM);
        rim.set_reduce_motion(spec.still);
        let mut iris = FibreRing {
            spec,
            seed,
            strands,
            motes,
            rim,
            level: at_rest(f64::from(clean(level)), glide),
            lean: [at_rest(0.0, sway); 2],
            flares: Vec::with_capacity(FLARES),
            breaths: 0,
            fibres: Vec::with_capacity(n),
            grains: Vec::with_capacity(per * SECTORS),
            now: 0.0,
            moving: false,
        };
        iris.build();
        iris
    }

    pub fn spec(&self) -> &FibreRingSpec {
        &self.spec
    }

    /// The fibers as [`FibreRing::step`] last left them, always in the same order.
    pub fn fibres(&self) -> &[RingFibre] {
        &self.fibres
    }

    pub fn grains(&self) -> &[SwirlGrain] {
        &self.grains
    }

    /// Whether anything still moves. False once calm.
    pub fn needs_frame(&self) -> bool {
        self.moving
    }

    /// How many flares are under way.
    pub fn flaring(&self) -> usize {
        self.flares.len()
    }

    /// The level it stands at or glides to.
    pub fn level_target(&self) -> f32 {
        self.level.target() as f32
    }

    /// Glides to `level` (0..1) from `now`: a breath, the rim stirred by as much as it changes. The same level again
    /// does nothing.
    pub fn level(&mut self, level: f32, now: f64) {
        let level = clean(level);
        let change = level - self.level_target();
        if change == 0.0 {
            return;
        }
        if self.spec.still {
            self.level = at_rest(f64::from(level), self.level.config());
            self.build();
            return;
        }
        self.step(now);
        self.level.retarget(f64::from(level), self.now);
        self.breaths = self.breaths.wrapping_add(1);
        let first = TAU * share(self.seed ^ self.breaths.rotate_left(13));
        let hard = 0.22 * (change.abs() / BREATH).min(1.0);
        self.stir(&[first, first + 2.4, first + 4.8], hard * change.signum());
        self.moving = true;
    }

    /// Leans toward (`x`, `y`), a direction no longer than 1; (0, 0) stands it up again.
    pub fn lean(&mut self, (x, y): (f32, f32), now: f64) {
        if self.spec.still || !(x.is_finite() && y.is_finite()) {
            return;
        }
        let d = x.hypot(y).max(1.0);
        let to = [f64::from(x / d), f64::from(y / d)];
        if [self.lean[0].target(), self.lean[1].target()] == to {
            return;
        }
        self.step(now);
        for (s, to) in self.lean.iter_mut().zip(to) {
            s.retarget(to, self.now);
        }
        self.moving = true;
    }

    /// The fibers flare into rays and close, those nearest `from` (radians, clockwise from the right) first. False when
    /// it holds still or as many flares as it takes are under way.
    pub fn flare(&mut self, from: f32, now: f64) -> bool {
        if self.spec.still || !from.is_finite() {
            return false;
        }
        self.step(now);
        if self.flares.len() >= FLARES {
            return false;
        }
        // the rim is left as it is: its waves lengthen fibers that still curl
        self.flares.push((self.now, from));
        self.moving = true;
        true
    }

    /// Calm at once where it was going: the level and the lean at their ends, no flare and still water.
    pub fn settle(&mut self) {
        for s in std::iter::once(&mut self.level).chain(&mut self.lean) {
            *s = at_rest(s.target(), s.config());
        }
        self.flares.clear();
        // the water has one way to be put to rest at once
        self.rim.set_reduce_motion(true);
        self.rim.set_reduce_motion(self.spec.still);
        self.moving = false;
        self.build();
    }

    /// Moves it to `now` (a clock that never runs back) and says whether anything still moves.
    pub fn step(&mut self, now: f64) -> bool {
        let was = self.now;
        if now.is_finite() {
            self.now = self.now.max(now);
        }
        if !self.moving {
            return false;
        }
        let now = self.now;
        self.rim.advance((now - was) as f32, 0.0);
        let mut moving = self.rim.needs_frame();
        for s in std::iter::once(&mut self.level).chain(&mut self.lean) {
            if s.is_settled(now) {
                *s = at_rest(s.target(), s.config());
            } else {
                moving = true;
            }
        }
        self.flares.retain(|(at, _)| now - at < FLARE + ROUND);
        self.moving = moving || !self.flares.is_empty();
        self.build();
        self.moving
    }

    /// Kicks the rim at each of `at` (radians).
    fn stir(&mut self, at: &[f32], hard: f32) {
        let field: Vec<f32> = (0..NODES)
            .map(|i| {
                let a = TAU * i as f32 / NODES as f32;
                at.iter()
                    .map(|b| hard * (-0.5 * (apart(a, *b) / 0.22).powi(2)).exp())
                    .sum()
            })
            .collect();
        self.rim.kick(&field);
    }

    /// The fibers and the grains as they stand at the iris's own time.
    fn build(&mut self) {
        let now = self.now;
        let FibreRingSpec { disc, reach, .. } = self.spec;
        let wide = reach - disc;
        let level = (self.level.position(now) as f32).clamp(0.0, 1.0);
        let (lx, ly) = (
            self.lean[0].position(now) as f32,
            self.lean[1].position(now) as f32,
        );
        let water = self.rim.surface();
        self.fibres.clear();
        for s in &self.strands {
            let (toward, across) = (s.dir.0 * lx + s.dir.1 * ly, s.dir.0 * ly - s.dir.1 * lx);
            let (mut out, mut dip) = (0.0f32, 0.0f32);
            for (at, from) in &self.flares {
                let wait = ROUND * f64::from(apart(s.angle, *from) / PI);
                let (o, d) = flare_at(((now - at - wait) / FLARE) as f32);
                // two at once draw it out no farther than one
                out = 1.0 - (1.0 - out) * (1.0 - o);
                dip = dip.max(d);
            }
            let wave = ring_at(&water, s.angle).tanh();
            let root = s.root + 0.05 * wave.max(0.0);
            let calm = held(
                (0.42 + 0.50 * level)
                    * s.long
                    * (1.0 + 0.6 * toward)
                    * (1.0 + 0.35 * wave)
                    * (1.0 - 0.4 * dip),
            );
            // a fiber straightens before it lengthens and is short again before it bends: never both long and curved
            let tip = calm + (s.ray - calm) * smoothstep(STRAIGHT, 1.0, out);
            let long = (1.0 - root) * tip;
            let bend = (s.curl + 0.35 * across)
                * (1.0 - smoothstep(0.0, STRAIGHT, out))
                * (0.5 + 0.5 * calm);
            let light = s.light * (0.7 + 0.45 * level) * (1.0 + 0.45 * toward);
            // the bend goes as the square of the way out, so each point turns on from the last by a little more: one
            // sine and cosine a fiber, not one a point
            let last = (FIBRE_POINTS - 1) as f32;
            let (sin, cos) = (bend / (last * last)).sin_cos();
            let more = (cos * cos - sin * sin, 2.0 * cos * sin);
            let (mut dir, mut turn) = (s.dir, (cos, sin));
            let mut at = [(0.0, 0.0); FIBRE_POINTS];
            for (j, p) in at.iter_mut().enumerate() {
                let r = (disc + wide * (root + long * j as f32 / last)).clamp(disc, reach);
                *p = (r * dir.0, r * dir.1);
                dir = turned(dir, turn);
                turn = turned(turn, more);
            }
            self.fibres.push(RingFibre {
                at,
                light: (light + (0.60 + 0.40 * s.ray - light) * out).clamp(0.0, 1.0),
                ray: out,
            });
        }
        let swirl: f32 = self
            .flares
            .iter()
            .map(|(at, _)| smoothstep(0.0, 1.0, ((now - at) / (FLARE + ROUND)) as f32))
            .sum();
        self.grains.clear();
        for m in &self.motes {
            let r = disc + wide * m.at * (0.7 + 0.3 * level);
            let (sin, cos) = (m.angle + swirl * m.turns * TAU / SECTORS as f32).sin_cos();
            self.grains.push(SwirlGrain {
                x: r * cos,
                y: r * sin,
                light: m.light,
            });
        }
    }
}

fn clean(level: f32) -> f32 {
    if level.is_finite() {
        level.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// `a` turned by `b`, each a cosine and a sine.
fn turned(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

/// The angle between two directions, 0..π.
fn apart(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

/// The water's height at `angle`, between its nodes.
fn ring_at(water: &[f32], angle: f32) -> f32 {
    let n = water.len();
    let at = (angle / TAU).rem_euclid(1.0) * n as f32;
    let i = at as usize % n;
    let f = at - at.floor();
    water[i] + (water[(i + 1) % n] - water[i]) * f
}

#[cfg(test)]
#[path = "iris_tests.rs"]
mod tests;

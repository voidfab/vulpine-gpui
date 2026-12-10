//! ripple: water on a closed rim. A ring of nodes under a damped wave equation, kicked where a voice rises, swollen
//! with its loudness and snapped exactly to rest once it is calm, so a host stops asking for frames
//! ([`Ring::needs_frame`]). [`Voice`] drives a ring from one level (0..1) a frame; [`switch_off`] is the CRT switch-off
//! a closing chip plays (a line, a dot, one ripple). `vulpine_gpui_components::wave_edge` paints both.
//!
//! Ported from earwig (its pill's edge; MIT, Copyright (c) 2026 Alex Decious; the notice is
//! `libs/gpui/gpui-motion/LICENSE-earwig`): the semi-implicit Euler step on a fixed 1/240 s clock (the same water at
//! 24, 60 or 144 Hz), the viscosity that keeps crests round, the spring that pulls long swells back, the kicks
//! high-passed so a kick lifts water from beside it and adds none, the drifting gain that keeps two syllables from
//! rippling alike, and the snap to rest. Reshaped here: any node count (earwig's is a pill's 248), no spectrum type (a
//! kick is a per-node field; [`Voice`] places a level's kicks on drifting spots, where earwig placed its bands along
//! the pill's long runs), and Reduce Motion (the ring holds still at rest).
//!
//! It depends on nothing beyond std, like the rest of the crate.

#[path = "switch_off.rs"]
pub mod switch_off;

use std::f32::consts::TAU;

/// Fixed simulation step, whatever the frame rate.
const STEP: f32 = 1. / 240.;
/// Longest frame simulated, so a stall does not spend ages catching up (at most 24 steps a frame).
const MAX_ADVANCE: f32 = 0.1;

/// The water's constants. [`Water::EARWIG`] is earwig's pill: about 5 px a node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Water {
    /// Wave speed, nodes a second.
    pub speed: f32,
    /// Pull back to rest (1/s²), so long swells settle instead of lingering.
    pub spring: f32,
    /// Velocity lost a second...
    pub damping: f32,
    /// ...and more for short ripples (nodes²/s), which keeps crests round.
    pub viscosity: f32,
    /// A typical swing rate (1/s): velocity over it is about how far a node will swing.
    pub swing: f32,
    /// Velocity a full kick puts in.
    pub kick: f32,
    /// Standard deviation, in nodes, of where a kick's water comes from (the high-pass's blur).
    pub wide: f32,
    /// Whole-ring swell at full loudness, and its attack and release in seconds.
    pub swell: f32,
    pub swell_attack: f32,
    pub swell_release: f32,
    /// Below this (a full wave is 1) an unpushed ring snaps to rest.
    pub rest: f32,
    /// Kick gain wanders within 1 ± this around the ring.
    pub variety: f32,
}

impl Water {
    /// earwig's water (`water.rs`'s constants).
    pub const EARWIG: Water = Water {
        speed: 40.,
        spring: 30.,
        damping: 5.,
        viscosity: 3.,
        swing: 8.,
        kick: 70.,
        wide: 10.,
        swell: 0.25,
        swell_attack: 0.05,
        swell_release: 0.35,
        rest: 0.01,
        variety: 0.6,
    };
}

impl Default for Water {
    fn default() -> Self {
        Water::EARWIG
    }
}

/// (times around the ring, drift in rad/s) of each of the gain's waves.
const VARIETY_WAVES: [(f32, f32); 4] = [(1., 1.5), (2., 2.3), (3., 3.4), (5., 4.7)];

/// Where kicks land stronger and weaker around the ring, drifting.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Variety {
    /// Phase and signed drift of each of [`VARIETY_WAVES`].
    waves: [(f32, f32); VARIETY_WAVES.len()],
}

impl Variety {
    #[allow(clippy::cast_precision_loss)]
    fn seeded(mut seed: u64) -> Self {
        // SplitMix64.
        let mut next = || {
            seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let z = (seed ^ (seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        Self {
            waves: VARIETY_WAVES.map(|(_, speed)| {
                let draw = next();
                let phase = TAU * (draw >> 40) as f32 / (1_u64 << 24) as f32;
                (phase, if draw & 1 == 0 { speed } else { -speed })
            }),
        }
    }

    /// The gain at `at` (radians around the ring).
    fn gain(&self, at: f32, variety: f32) -> f32 {
        let waves: f32 = VARIETY_WAVES
            .iter()
            .zip(&self.waves)
            .map(|((cycles, _), (phase, _))| (cycles * at + phase).sin())
            .sum();
        1. + variety * waves / VARIETY_WAVES.len() as f32
    }

    fn drift(&mut self, dt: f32) {
        for (phase, speed) in &mut self.waves {
            *phase = (*phase + *speed * dt).rem_euclid(TAU);
        }
    }

    /// The `k`th wave's phase as a share of the way round (0..1), where [`Voice`] puts its `k`th spot.
    fn spot(&self, k: usize) -> f32 {
        self.waves[k % self.waves.len()].0 / TAU
    }
}

/// A closed ring of water: heights (1 is a full wave) and their velocities.
#[derive(Clone, Debug)]
pub struct Ring {
    water: Water,
    height: Vec<f32>,
    velocity: Vec<f32>,
    /// Whole-ring offset on top of the ripples.
    swell: f32,
    /// Seconds not yet simulated.
    pending: f32,
    variety: Variety,
    /// The high-pass's normalised Gaussian taps (odd length).
    blur: Vec<f32>,
    /// A kick since the last [`Ring::advance`].
    kicked: bool,
    /// Reduce Motion: held at rest, every push ignored.
    still: bool,
}

impl Ring {
    /// A ring of `nodes` (at least 3) at rest; `seed` picks where kicks land stronger, so two rings ripple apart.
    pub fn new(nodes: usize, seed: u64) -> Ring {
        Ring::with_water(nodes, seed, Water::EARWIG)
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    pub fn with_water(nodes: usize, seed: u64, water: Water) -> Ring {
        let nodes = nodes.max(3);
        let reach = ((3. * water.wide.max(0.)).ceil() as usize).min(nodes / 2);
        let taps: Vec<f32> = (0..=2 * reach)
            .map(|k| {
                let d = k as f32 - reach as f32;
                if water.wide > 0. {
                    (-0.5 * (d / water.wide).powi(2)).exp()
                } else {
                    f32::from(u8::from(k == reach))
                }
            })
            .collect();
        let total: f32 = taps.iter().sum();
        Ring {
            water,
            height: vec![0.; nodes],
            velocity: vec![0.; nodes],
            swell: 0.,
            pending: 0.,
            variety: Variety::seeded(seed),
            blur: taps.into_iter().map(|t| t / total).collect(),
            kicked: false,
            still: false,
        }
    }

    pub fn nodes(&self) -> usize {
        self.height.len()
    }

    pub fn water(&self) -> Water {
        self.water
    }

    /// Reduce Motion on: the ring snaps to rest and stays there whatever pushes it.
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.still = on;
        if on {
            self.settle();
        }
    }

    pub fn reduce_motion(&self) -> bool {
        self.still
    }

    /// Kicks the water: `field` per node (missing nodes count 0), times the drifting gain, less its blurred local
    /// average, so a kick lifts water from beside it and the ring's mass never grows.
    #[allow(clippy::cast_precision_loss)]
    pub fn kick(&mut self, field: &[f32]) {
        if self.still || !field.iter().any(|&f| f != 0. && f.is_finite()) {
            return;
        }
        let n = self.nodes();
        let gained: Vec<f32> = (0..n)
            .map(|i| {
                let f = field
                    .get(i)
                    .copied()
                    .filter(|f| f.is_finite())
                    .unwrap_or(0.);
                f * self
                    .variety
                    .gain(TAU * i as f32 / n as f32, self.water.variety)
            })
            .collect();
        let reach = self.blur.len() / 2;
        for i in 0..n {
            let local: f32 = self
                .blur
                .iter()
                .enumerate()
                .map(|(k, w)| w * gained[(i + n * (reach + 1) + k - reach) % n])
                .sum();
            self.velocity[i] += self.water.kick * (gained[i] - local);
        }
        self.kicked = true;
    }

    /// `dt` seconds on, the ring swelling toward `loudness` (0..1). An unpushed ring (no loudness, no kick since the
    /// last call) that has calmed below the rest line snaps exactly to rest.
    pub fn advance(&mut self, dt: f32, loudness: f32) {
        let dt = if dt.is_finite() { dt.max(0.) } else { 0. };
        let loudness = if loudness.is_finite() {
            loudness.clamp(0., 1.)
        } else {
            0.
        };
        if self.still {
            self.kicked = false;
            return;
        }
        self.variety.drift(dt);
        let w = self.water;
        let loud = w.swell * loudness;
        let response = if loud > self.swell {
            w.swell_attack
        } else {
            w.swell_release
        };
        if response > 0. {
            self.swell += (loud - self.swell) * (1. - (-dt / response).exp());
        } else {
            self.swell = loud;
        }
        self.pending = (self.pending + dt).min(MAX_ADVANCE);
        while self.pending >= STEP {
            self.pending -= STEP;
            self.step();
        }
        let pushed = loudness > 0. || self.kicked;
        self.kicked = false;
        let calm = |values: &[f32], below: f32| values.iter().all(|x| x.abs() < below);
        if !pushed
            && self.swell < w.rest
            && calm(&self.height, w.rest)
            && calm(&self.velocity, w.rest * w.swing)
        {
            self.settle();
        }
    }

    /// One semi-implicit Euler step of the damped wave equation.
    fn step(&mut self) {
        let n = self.nodes();
        let w = self.water;
        let around = |values: &[f32], i: usize| {
            values[(i + n - 1) % n] + values[(i + 1) % n] - 2. * values[i]
        };
        let (height, velocity) = (&self.height, &mut self.velocity);
        let before = velocity.clone();
        for i in 0..n {
            let pull = w.speed * w.speed * around(height, i) + w.viscosity * around(&before, i)
                - w.damping * before[i]
                - w.spring * height[i];
            velocity[i] += pull * STEP;
        }
        for (h, v) in self.height.iter_mut().zip(&self.velocity) {
            *h += v * STEP;
        }
    }

    fn settle(&mut self) {
        self.height.iter_mut().for_each(|h| *h = 0.);
        self.velocity.iter_mut().for_each(|v| *v = 0.);
        self.swell = 0.;
        self.pending = 0.;
    }

    /// Each node's height with the swell on top (1 a full wave).
    pub fn surface(&self) -> Vec<f32> {
        self.height.iter().map(|h| h + self.swell).collect()
    }

    /// Whether the ring is exactly at rest.
    pub fn rests(&self) -> bool {
        self.swell == 0. && self.height.iter().chain(&self.velocity).all(|&x| x == 0.)
    }

    /// Whether a host must draw again: anything still moving. False at rest, so the host asks nothing.
    pub fn needs_frame(&self) -> bool {
        !self.rests()
    }

    /// Furthest any node stands out or is swinging to, so passing through rest does not read as calm.
    pub fn amplitude(&self) -> f32 {
        let furthest = |values: &[f32]| values.iter().fold(0_f32, |m, x| m.max(x.abs()));
        self.swell
            + furthest(&self.height)
            + furthest(&self.velocity) / self.water.swing.max(f32::EPSILON)
    }
}

/// Seconds a full level takes to fall silent, accelerating like a dropped object (earwig's pill).
const DROP: f32 = 0.13;
/// How many drifting spots a level's rise kicks, and their width in nodes.
const SPOTS: usize = 3;
const SPOT_WIDE: f32 = 3.;
/// A spot's share of a rise: a narrow spot outlives the high-pass that eats most of earwig's broad band field, so it
/// kicks at under a third to land in earwig's range (a sentence's crests 0.3 to 2 of a full wave).
const SPOT_KICK: f32 = 0.3;

/// A ring driven by one level a frame (the voice's, 0..1): the level jumps up with the voice and falls under gravity,
/// each rise kicks the water at a few drifting spots, and the level swells the whole ring.
#[derive(Clone, Debug)]
pub struct Voice {
    ring: Ring,
    level: f32,
    falling: f32,
}

impl Voice {
    pub fn new(nodes: usize, seed: u64) -> Voice {
        Voice::from_ring(Ring::new(nodes, seed))
    }

    pub fn from_ring(ring: Ring) -> Voice {
        Voice {
            ring,
            level: 0.,
            falling: 0.,
        }
    }

    /// `dt` seconds on with the voice at `level`; `None` once nothing is heard, which lets the ring settle.
    #[allow(clippy::cast_precision_loss)]
    pub fn advance(&mut self, dt: f32, level: Option<f32>) {
        let dt = if dt.is_finite() { dt.max(0.) } else { 0. };
        let target = level
            .filter(|l| l.is_finite())
            .map_or(0., |l| l.clamp(0., 1.));
        if self.ring.still {
            self.level = 0.;
            self.falling = 0.;
            self.ring.advance(dt, 0.);
            return;
        }
        let mut rise = 0.;
        if target >= self.level {
            rise = target - self.level;
            self.level = target;
            self.falling = 0.;
        } else {
            self.falling += 2. / (DROP * DROP) * dt;
            self.level = (self.level - self.falling * dt).max(target);
        }
        if rise > 0. {
            let n = self.ring.nodes();
            let spots: Vec<f32> = (0..SPOTS)
                .map(|k| self.ring.variety.spot(k) * n as f32)
                .collect();
            let field: Vec<f32> = (0..n)
                .map(|i| {
                    spots
                        .iter()
                        .map(|&c| {
                            let d = (i as f32 - c).rem_euclid(n as f32);
                            let d = d.min(n as f32 - d);
                            (-0.5 * (d / SPOT_WIDE).powi(2)).exp()
                        })
                        .sum::<f32>()
                        * rise
                        * SPOT_KICK
                })
                .collect();
            self.ring.kick(&field);
        }
        self.ring.advance(dt, self.level);
    }

    pub fn ring(&self) -> &Ring {
        &self.ring
    }

    pub fn ring_mut(&mut self) -> &mut Ring {
        &mut self.ring
    }

    /// The level after its fall (0..1).
    pub fn level(&self) -> f32 {
        self.level
    }

    pub fn set_reduce_motion(&mut self, on: bool) {
        self.ring.set_reduce_motion(on);
        if on {
            self.level = 0.;
            self.falling = 0.;
        }
    }

    /// Anything left to draw: the water moving or the level still falling.
    pub fn needs_frame(&self) -> bool {
        self.ring.needs_frame() || self.level > 0.
    }
}

#[cfg(test)]
#[path = "ripple_tests.rs"]
mod tests;

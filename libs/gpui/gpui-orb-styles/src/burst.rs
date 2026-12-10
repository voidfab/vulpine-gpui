//! The burst accents, a keyframed ring with petals thrown off the face ("pop", "triple").
//!
//! A host that wants the face to flare for a moment fires a [`BurstKind`]: the delight beat fires [`BurstKind::Triple`]
//! (a ring on each of its three bounces), and a host with a verb landed, or an onset it wants to mark, fires
//! [`BurstKind::Pop`] through [`crate::OrbFace::burst`]. The pure half here is the whole of it: a burst is a few
//! [`Part`]s (a ring that opens from the face's middle toward its edge, thinning and fading, and a ring of petals
//! that trails it), each a closed-form keyframe in the burst's age, so a test reads what the shader draws
//! ([`band_opacity`] is the shader's ring edge, line for line) and [`Burst::ends_at`] is the last part's end, not a
//! timer. [`crate::render::BurstPass`] draws one burst frame as one pass over the face's bounds, blended over it.
//!
//! The timing is hand-authored in the manner of tslfx's keyframed SDF effects (MIT; three.js TSL node graphs, so
//! nothing of its source is here: a ring's band, a petal's capsule and an ease-out are textbook signed-distance
//! shapes). Triple's rings start [`crate::delight::GAP`] seconds apart, so nothing flashes faster than three a second
//! (WCAG 2.3.1). **Reduce Motion** draws no burst. A burst in progress asks for frames; after [`Burst::ends_at`] the
//! face is at rest again and draws none.

use crate::delight::{Delight, GAP, WARM};

/// How many rings a burst frame carries (the uniform block's `rings`).
pub const RINGS: usize = 3;
/// Petals around a ring.
pub const PETALS: u32 = 6;
/// Floats in the block (`BurstUniforms` in `burst.wgsl`).
pub const BURST_FLOATS: usize = 24;

/// The burst's shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BurstKind {
    /// One ring and its petals: a verb landed, an onset marked.
    Pop,
    /// Three rings, one on each bounce of the delight beat, each fainter and turned half a petal from the last.
    Triple,
}

/// One ring of a burst: when it starts after the burst, how long it runs, how bright it is at most, whether it throws
/// petals, and how far its petals are turned (in petals).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub at: f64,
    pub dur: f64,
    pub alpha: f32,
    pub petals: bool,
    pub turn: f32,
}

/// A ring's life, seconds.
const LIFE: f64 = 0.5;

const POP: [Part; 1] = [Part {
    at: 0.0,
    dur: 0.6,
    alpha: 1.0,
    petals: true,
    turn: 0.0,
}];
const TRIPLE: [Part; 3] = [
    Part {
        at: 0.0,
        dur: LIFE,
        alpha: 1.0,
        petals: true,
        turn: 0.0,
    },
    Part {
        at: GAP,
        dur: LIFE,
        alpha: 0.75,
        petals: true,
        turn: 0.5,
    },
    Part {
        at: 2.0 * GAP,
        dur: LIFE,
        alpha: 0.5,
        petals: true,
        turn: 0.0,
    },
];

impl BurstKind {
    pub fn parts(self) -> &'static [Part] {
        match self {
            BurstKind::Pop => &POP,
            BurstKind::Triple => &TRIPLE,
        }
    }

    /// Seconds from the fire to the last part's end.
    pub fn duration(self) -> f64 {
        self.parts()
            .iter()
            .map(|p| p.at + p.dur)
            .fold(0.0, f64::max)
    }
}

/// A ring's radius when it opens and where it ends, as shares of the face's half side.
const R0: f32 = 0.10;
const R1: f32 = 0.92;
/// The ring's half thickness when it opens and at its end, shares of the half side.
const T0: f32 = 0.05;
const T1: f32 = 0.012;
/// The petals' length when the ring opens and at its end, shares of the half side.
const L0: f32 = 0.20;
const L1: f32 = 0.05;

/// One ring of a frame, in shares of the face's half side; `alpha` 0 is not drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RingKey {
    pub radius: f32,
    pub half_thickness: f32,
    pub alpha: f32,
    /// The petals' length, 0 for none.
    pub reach: f32,
    /// The petals' turn, radians.
    pub turn: f32,
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Part {
    /// The ring `age` seconds after the burst fired: opening on an ease-out, thinning, fading in over its first
    /// instants and out over its last two thirds; nothing before it starts or after it ends.
    pub fn key(&self, age: f64) -> RingKey {
        let t = ((age - self.at) / self.dur) as f32;
        if !(0.0..1.0).contains(&t) {
            return RingKey::default();
        }
        let e = 1.0 - (1.0 - t).powi(2);
        let alpha = self.alpha * smooth(0.0, 0.08, t) * (1.0 - smooth(0.35, 1.0, t));
        RingKey {
            radius: lerp(R0, R1, e),
            half_thickness: lerp(T0, T1, e),
            alpha,
            reach: if self.petals { lerp(L0, L1, t) } else { 0.0 },
            turn: self.turn * std::f32::consts::TAU / PETALS as f32,
        }
    }
}

/// The shader's ring edge: the opacity at `distance` from the band's centre line (shares of the half side), for a band
/// of `half` half thickness and `alpha`, its edge anti-aliased over `aa` inside the thickness. `alpha` at the centre
/// (the colour's own alpha), 0 from `half` outward.
pub fn band_opacity(distance: f32, half: f32, alpha: f32, aa: f32) -> f32 {
    alpha * (1.0 - smooth(half - aa, half, distance.abs()))
}

/// A burst in progress: its shape and the second it fired.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burst {
    pub kind: BurstKind,
    pub start: f64,
}

impl Burst {
    pub fn new(kind: BurstKind, start: f64) -> Burst {
        Burst { kind, start }
    }

    /// When the burst is over, closed form: the latest end of its parts.
    pub fn ends_at(&self) -> f64 {
        self.start + self.kind.duration()
    }

    /// Whether the burst draws at `now`.
    pub fn active(&self, now: f64) -> bool {
        now >= self.start && now < self.ends_at()
    }

    /// The rings at `now`, or none when the burst is not in progress.
    pub fn rings(&self, now: f64) -> Option<[RingKey; RINGS]> {
        if !self.active(now) {
            return None;
        }
        let mut rings = [RingKey::default(); RINGS];
        for (ring, part) in rings.iter_mut().zip(self.kind.parts()) {
            *ring = part.key(now - self.start);
        }
        Some(rings)
    }
}

/// The block for `rings` in `ink` (sRGB bytes): the pass writes the target's size into its first two floats.
pub fn uniforms(rings: &[RingKey; RINGS], ink: [u8; 3]) -> [f32; BURST_FLOATS] {
    let mut u = [0.0; BURST_FLOATS];
    u[2] = PETALS as f32;
    for (c, v) in ink.iter().zip(&mut u[4..7]) {
        *v = f32::from(*c) / 255.0;
    }
    for (k, ring) in rings.iter().enumerate() {
        u[8 + 4 * k..12 + 4 * k].copy_from_slice(&[
            ring.radius,
            ring.half_thickness,
            ring.alpha,
            ring.reach,
        ]);
        u[20 + k] = ring.turn;
    }
    u
}

/// The bursts a face plays: the one in progress, and what it saw of the delight beat.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bursts {
    burst: Option<Burst>,
    seen: Option<f64>,
    /// The burst in progress is the delight beat's own Triple (a dropped beat takes it with it).
    from_beat: bool,
}

impl Bursts {
    /// Fires `kind` at `now` (a host's verb landed; a second fire replaces the first).
    pub fn fire(&mut self, kind: BurstKind, now: f64) {
        self.burst = Some(Burst::new(kind, now));
        self.from_beat = false;
    }

    /// One frame at `now`: a delight beat that began since the last frame fires [`BurstKind::Triple`]; Reduce Motion
    /// draws none. Whether a burst is in progress.
    pub fn step(&mut self, delight: &Delight, reduced: bool, now: f64) -> bool {
        let since = delight.since();
        if since != self.seen {
            self.seen = since;
            match (since, reduced) {
                (Some(at), false) => {
                    self.fire(BurstKind::Triple, at.min(now));
                    self.from_beat = true;
                }
                // the beat was dropped (the mic went off, the face got busy): its burst goes with it
                (None, _) if self.from_beat => self.burst = None,
                _ => {}
            }
        }
        if reduced || self.burst.is_some_and(|b| now >= b.ends_at()) {
            self.burst = None;
        }
        self.burst.is_some()
    }

    /// The block to draw at `now`, if a burst is in progress. The ink is the delight beat's warm orange.
    pub fn block(&self, now: f64) -> Option<[f32; BURST_FLOATS]> {
        self.burst?.rings(now).map(|rings| uniforms(&rings, WARM))
    }
}

pub const BURST_WGSL: &str = include_str!("burst.wgsl");

#[cfg(test)]
#[path = "burst_tests.rs"]
mod tests;

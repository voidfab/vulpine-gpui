//! Coast: a value let go with a speed (a thrown card, a flung list) slows by the same share every instant, so it glides
//! and never stops with a jolt, and rests a time constant's worth of its speed on:
//! `rest = from + velocity x time constant`, in closed form. To stop on a snap point or inside a limit it hands over at
//! the release to this crate's [`Spring`], which starts with the same speed, so neither the value nor its speed jumps.
//!
//! After ginga's `Coast` (MIT OR Apache-2.0, Copyright (c) 2026 the ginga authors; taken under MIT, the notice in
//! `LICENSE-ginga` beside this crate), re-derived in f64 over seconds on the caller's clock and this crate's spring. 0
//! frames at rest: [`Throw::is_settled`] is the stop signal.

use std::fmt;

use crate::spring::{Spring, SpringConfig};

/// How close to its rest a glide must come to count as at rest (a hundredth of a unit, as a spring's `rest_delta`).
pub const PRECISION: f64 = 0.01;

/// How a value let go with a speed slows to a stop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coast {
    /// The share of its speed the value loses each second: the inverse of the time constant.
    rate: f64,
    /// The spring that takes over to reach a snap point or come back inside a limit.
    spring: SpringConfig,
}

/// Why a [`Coast`] could not be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoastError {
    /// The time constant is zero, negative or not a number.
    Zero,
}

impl fmt::Display for CoastError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "a coast needs a time constant above zero; to stop at once, set the value"
        )
    }
}

impl std::error::Error for CoastError {}

fn finite_or_zero(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

impl Coast {
    /// Stops soon: a time constant of 0.1 s (a card thrown aside, a slider's knob).
    pub const QUICK: Coast = Coast {
        rate: 10.0,
        spring: SpringConfig::SNAPPY,
    };
    /// Glides far: a time constant of 0.5 s (a long list).
    pub const SLOW: Coast = Coast {
        rate: 2.0,
        spring: SpringConfig::SNAPPY,
    };

    /// A coast whose speed falls to about a third (1/e) each `time_constant` seconds.
    pub fn new(time_constant: f64) -> Result<Coast, CoastError> {
        if !(time_constant.is_finite() && time_constant > 0.0) {
            return Err(CoastError::Zero);
        }
        Ok(Coast {
            rate: 1.0 / time_constant,
            spring: SpringConfig::SNAPPY,
        })
    }

    /// The same coast with another spring for its snap points and limits.
    pub const fn spring(mut self, spring: SpringConfig) -> Coast {
        self.spring = spring;
        self
    }

    /// Where a value let go at `from` with `velocity` (units a second) comes to rest.
    pub fn rest(&self, from: f64, velocity: f64) -> f64 {
        from + finite_or_zero(velocity) / self.rate
    }

    /// Lets the value go at `at` (seconds): it glides to [`Coast::rest`].
    pub fn release(&self, from: f64, velocity: f64, at: f64) -> Glide {
        Glide {
            from,
            velocity: finite_or_zero(velocity),
            rate: self.rate,
            start: at,
        }
    }

    /// Lets the value go toward the snap point nearest where it would rest; with no points it glides free.
    pub fn release_to_nearest(&self, from: f64, velocity: f64, points: &[f64], at: f64) -> Throw {
        let velocity = finite_or_zero(velocity);
        let rest = self.rest(from, velocity);
        let nearest = points
            .iter()
            .copied()
            .filter(|p| p.is_finite())
            .min_by(|a, b| (a - rest).abs().total_cmp(&(b - rest).abs()));
        match nearest {
            Some(target) => Throw::Snap(Spring::new(from, target, velocity, self.spring, at)),
            None => Throw::Glide(self.release(from, velocity, at)),
        }
    }

    /// Lets the value go inside `lo`..`hi` (either order; a limit that is not a number takes the other): it glides
    /// when it starts and would rest inside, else springs to the limit, keeping its speed.
    pub fn release_within(&self, from: f64, velocity: f64, lo: f64, hi: f64, at: f64) -> Throw {
        let (lo, hi) = match (lo.is_nan(), hi.is_nan()) {
            (true, true) => return Throw::Glide(self.release(from, velocity, at)),
            (true, false) => (hi, hi),
            (false, true) => (lo, lo),
            _ => (lo.min(hi), lo.max(hi)),
        };
        let velocity = finite_or_zero(velocity);
        let rest = self.rest(from, velocity);
        if (lo..=hi).contains(&from) && (lo..=hi).contains(&rest) {
            Throw::Glide(self.release(from, velocity, at))
        } else {
            let target = rest.clamp(lo, hi);
            Throw::Snap(Spring::new(from, target, velocity, self.spring, at))
        }
    }
}

/// A free glide: the speed decays as `e^(-rate t)`, the value toward its rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    from: f64,
    velocity: f64,
    rate: f64,
    start: f64,
}

impl Glide {
    /// Where it comes to rest.
    pub fn target(&self) -> f64 {
        self.from + self.velocity / self.rate
    }

    fn left(&self, t: f64) -> f64 {
        let dt = (t - self.start).max(0.0);
        self.velocity / self.rate * (-self.rate * dt).exp()
    }

    /// At rest within [`PRECISION`] of its target, for good (what is left only shrinks).
    pub fn is_settled(&self, t: f64) -> bool {
        self.left(t).abs() <= PRECISION
    }

    /// The value at `t`; exactly the target once settled.
    pub fn position(&self, t: f64) -> f64 {
        if self.is_settled(t) {
            self.target()
        } else {
            self.target() - self.left(t)
        }
    }

    /// The speed at `t`; 0 once settled.
    pub fn velocity(&self, t: f64) -> f64 {
        if self.is_settled(t) {
            0.0
        } else {
            self.left(t) * self.rate
        }
    }

    /// When it settles: `ln(distance / precision) / rate` after the release.
    pub fn settles_at(&self) -> f64 {
        let distance = (self.velocity / self.rate).abs();
        if distance <= PRECISION {
            self.start
        } else {
            self.start + (distance / PRECISION).ln() / self.rate
        }
    }
}

/// A released value: gliding free, or springing onto a snap point or back inside a limit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Throw {
    Glide(Glide),
    Snap(Spring),
}

impl Throw {
    pub fn target(&self) -> f64 {
        match self {
            Throw::Glide(g) => g.target(),
            Throw::Snap(s) => s.target(),
        }
    }

    pub fn is_settled(&self, t: f64) -> bool {
        match self {
            Throw::Glide(g) => g.is_settled(t),
            Throw::Snap(s) => s.is_settled(t),
        }
    }

    /// The value at `t`; exactly the target once settled.
    pub fn position(&self, t: f64) -> f64 {
        match self {
            Throw::Glide(g) => g.position(t),
            Throw::Snap(s) if s.is_settled(t) => s.target(),
            Throw::Snap(s) => s.position(t),
        }
    }

    pub fn velocity(&self, t: f64) -> f64 {
        match self {
            Throw::Glide(g) => g.velocity(t),
            Throw::Snap(s) if s.is_settled(t) => 0.0,
            Throw::Snap(s) => s.velocity(t),
        }
    }

    /// When it settles (a spring's first rested millisecond, searched; at most 10 s on).
    pub fn settles_at(&self) -> f64 {
        match self {
            Throw::Glide(g) => g.settles_at(),
            Throw::Snap(s) => {
                let start = s.start();
                (0..10_000)
                    .map(|ms| start + f64::from(ms) / 1000.0)
                    .find(|t| s.is_settled(*t))
                    .unwrap_or(start + 10.0)
            }
        }
    }
}

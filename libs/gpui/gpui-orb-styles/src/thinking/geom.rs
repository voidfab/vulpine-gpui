//! The shared math of the dotted sphere (thinking-orbs 0.3.1's `engine/core.ts`, MIT; see
//! `LICENSE-thinking-orbs`): the hash, value noise, the Fibonacci sphere and the spin-and-tilt projection. Every
//! painter works in `f64` like the JavaScript it is ported from, so a frame matches the upstream golden vectors.

use std::f64::consts::PI;

pub(crate) const TAU: f64 = 2.0 * PI;

#[inline]
pub(crate) fn frac(x: f64) -> f64 {
    x - x.floor()
}

#[inline]
pub(crate) fn lerp(a: f64, b: f64, f: f64) -> f64 {
    a + (b - a) * f
}

/// Deterministic hash in [0, 1): upstream's `fract(sin(dot) * 43758.5453)` on doubles. Kept bit for bit (not the
/// crate's integer hash) because every dot layout of the official states is seeded through it.
#[inline]
#[allow(clippy::excessive_precision)]
pub(crate) fn hash_d(a: f64, b: f64) -> f64 {
    let h = (a * 12.9898 + b * 78.233).sin() * 43758.5453;
    h - h.floor()
}

/// Value noise on a 2D lattice: smooth, deterministic, cheap.
pub(crate) fn vnoise(x: f64, y: f64) -> f64 {
    let (xi, yi) = (x.floor(), y.floor());
    let (mut fx, mut fy) = (x - xi, y - yi);
    fx = fx * fx * (3.0 - 2.0 * fx);
    fy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash_d(xi, yi);
    let b = hash_d(xi + 1.0, yi);
    let c = hash_d(xi, yi + 1.0);
    let d = hash_d(xi + 1.0, yi + 1.0);
    a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy
}

/// Stable directions on a unit sphere (the Fibonacci lattice).
#[inline]
pub(crate) fn fib_dir(i: usize, n: usize) -> [f64; 3] {
    let golden = PI * (3.0 - 5.0_f64.sqrt());
    let y = 1.0 - (2.0 * (i as f64 + 0.5)) / n as f64;
    let rad = (1.0 - y * y).sqrt();
    let a = i as f64 * golden;
    [rad * a.cos(), y, rad * a.sin()]
}

/// Shortest signed angular distance, wrapped to (-π, π].
#[inline]
pub(crate) fn angle_delta(a: f64, b: f64) -> f64 {
    (a - b).sin().atan2((a - b).cos())
}

/// Dot radii were tuned for a 300 pt frame; sub-linear scaling keeps small orbs legible.
#[inline]
pub(crate) fn radius_scale(size: f64, pow: f64) -> f64 {
    (size / 300.0).powf(pow)
}

/// A count as JavaScript's `for (i = 0; i < n; i++)` reads it: the loop runs `ceil(n)` times, never below zero,
/// capped so no option can ask for an unbounded frame.
#[inline]
pub(crate) fn count(n: f64) -> usize {
    if n.is_finite() && n > 0.0 {
        n.ceil().min(4096.0) as usize
    } else {
        0
    }
}

/// Spin, tilt and an orthographic projection, computed once per frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Proj {
    st: f64,
    ct: f64,
    sy: f64,
    cyw: f64,
    cx: f64,
    cy: f64,
    scale: f64,
}

impl Proj {
    pub(crate) fn new(yaw: f64, tilt: f64, cx: f64, cy: f64, scale: f64) -> Self {
        Self {
            st: tilt.sin(),
            ct: tilt.cos(),
            sy: yaw.sin(),
            cyw: yaw.cos(),
            cx,
            cy,
            scale,
        }
    }

    #[inline]
    pub(crate) fn project(&self, x: f64, y: f64, z: f64) -> [f64; 3] {
        let x1 = x * self.cyw + z * self.sy;
        let z1 = -x * self.sy + z * self.cyw;
        let y1 = y * self.ct - z1 * self.st;
        let z2 = y * self.st + z1 * self.ct;
        [self.cx + x1 * self.scale, self.cy - y1 * self.scale, z2]
    }
}

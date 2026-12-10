//! The outer body's geometry: a closed (2,3) trefoil projected onto a sphere, the rails beside it and the wave along it.
//!
//! Ported from thinking-orbs-mega's `src/seam/knot.ts` (MIT, Fox9 / voidfab; LICENSE-thinking-orbs-mega). A torus knot
//! T(p, q) closes only when p and q are integers, so the topology stays integer and the phase lives in the tube, the
//! speed and the colour.

use std::f32::consts::TAU;

use super::Variant;

/// How a variant sets the two bodies together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub knot_scale: f32,
    pub tube: f32,
    pub hollow: f32,
    /// How far the pointer folds the field.
    pub fold: f32,
    /// The inner body's radius.
    pub internal_scale: f32,
}

impl Layout {
    pub fn of(variant: Variant) -> Layout {
        match variant {
            Variant::Halo => Layout {
                knot_scale: 1.16,
                tube: 0.26,
                hollow: 0.4,
                fold: 1.0,
                internal_scale: 0.34,
            },
            Variant::Well => Layout {
                knot_scale: 0.9,
                tube: 0.36,
                hollow: 0.2,
                fold: 1.7,
                internal_scale: 0.26,
            },
            Variant::Conduit => Layout {
                knot_scale: 1.0,
                tube: 0.34,
                hollow: 0.22,
                fold: 1.15,
                internal_scale: 0.28,
            },
        }
    }
}

pub type P3 = [f32; 3];

/// `u` wrapped into [0, 2π).
pub fn wrap_tau(u: f32) -> f32 {
    let v = u % TAU;
    if v < 0.0 {
        v + TAU
    } else {
        v
    }
}

/// The raw torus knot; `phi` walks the tube's cross-section.
pub fn torus_knot_raw(t: f32, p: f32, q: f32, big_r: f32, r: f32, phi: f32) -> P3 {
    let cq = (q * t + phi).cos();
    let rad = big_r + r * cq;
    [
        rad * (p * t).cos(),
        r * (q * t + phi).sin() * 1.15,
        rad * (p * t).sin(),
    ]
}

/// The knot projected onto a sphere of radius 1.05: the compact sigil.
pub fn torus_knot(t: f32, p: f32, q: f32, big_r: f32, r: f32) -> P3 {
    let [x, y, z] = torus_knot_raw(t, p, q, big_r, r, 0.0);
    let len = (x * x + y * y + z * z).sqrt();
    let len = if len > 0.0 { len } else { 1.0 };
    [x / len * 1.05, y / len * 1.05, z / len * 1.05]
}

/// A rail beside the projected knot: offset in its Frenet frame by `spread` at angle `phi` (offsetting before the
/// projection would fold every rail back onto the knot).
pub fn torus_knot_rail(t: f32, p: f32, q: f32, phi: f32, spread: f32) -> P3 {
    let a = torus_knot(t, p, q, 1.0, 0.34);
    let b = torus_knot(t + 0.02, p, q, 1.0, 0.34);
    let u = norm([b[0] - a[0], b[1] - a[1], b[2] - a[2]]);
    let n = norm(cross(a, u));
    let bn = cross(u, n);
    let (s, c) = phi.sin_cos();
    [
        a[0] + spread * (c * n[0] + s * bn[0]),
        a[1] + spread * (c * n[1] + s * bn[1]),
        a[2] + spread * (c * n[2] + s * bn[2]),
    ]
}

/// The wave: a knot sample at `u` pushed along its radius at time `t` by `amount` (0 to 1).
pub fn wave_displace(p: P3, u: f32, t: f32, amount: f32) -> P3 {
    if amount <= 0.001 {
        return p;
    }
    let s = 1.0 + (u * 8.0 - t * 9.0).sin() * amount * 0.26;
    [p[0] * s, p[1] * s, p[2] * s]
}

fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(v: P3) -> P3 {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let l = if l > 0.0 { l } else { 1.0 };
    [v[0] / l, v[1] / l, v[2] / l]
}

/// The closed ribbon: n + 1 samples over [0, 2π], the last the first, rebuilt only when the knot or its tube changes.
#[derive(Clone, Debug, Default)]
pub struct Ribbon {
    p: i32,
    q: i32,
    tube: f32,
    pub points: Vec<P3>,
}

impl Ribbon {
    pub fn ensure(&mut self, p: f32, q: f32, tube: f32, n: usize) {
        let (pi, qi) = (p.round() as i32, q.round() as i32);
        if self.points.len() == n + 1
            && self.p == pi
            && self.q == qi
            && (self.tube - tube).abs() < 1e-3
        {
            return;
        }
        self.p = pi;
        self.q = qi;
        self.tube = tube;
        self.points.clear();
        for i in 0..=n {
            let t = i as f32 / n as f32 * TAU;
            self.points
                .push(torus_knot(t, pi as f32, qi as f32, 1.0, tube));
        }
        // the exact close: the last sample is the first, whatever the float drift
        self.points[n] = self.points[0];
    }

    /// Whether the last sample is the first.
    pub fn closed(&self) -> bool {
        match (self.points.first(), self.points.last()) {
            (Some(a), Some(b)) if self.points.len() > 1 => a == b,
            _ => false,
        }
    }
}

/// A rail's angle in the tube now.
pub fn rail_phi(rail: usize, threads: usize, t: f32, speed: f32) -> f32 {
    let n = threads.max(1) as f32;
    rail as f32 / n * TAU + t * (0.12 + speed * 1.35)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ribbon_closes_and_is_rebuilt_only_on_a_change() {
        let mut r = Ribbon::default();
        assert!(!r.closed());
        r.ensure(2.0, 3.0, 0.34, 240);
        assert_eq!(r.points.len(), 241);
        assert!(r.closed());
        let first = r.points[1];
        r.ensure(2.2, 2.9, 0.3405, 240);
        assert_eq!(
            r.points[1], first,
            "a fractional knot rounds to the same integers"
        );
        r.ensure(2.0, 3.0, 0.5, 240);
        assert_ne!(r.points[1], first);
    }

    #[test]
    fn the_knot_sits_on_the_sphere_and_a_rail_beside_it() {
        for i in 0..50 {
            let t = i as f32 * 0.13;
            let [x, y, z] = torus_knot(t, 2.0, 3.0, 1.0, 0.34);
            assert!(((x * x + y * y + z * z).sqrt() - 1.05).abs() < 1e-4);
            let a = torus_knot(t, 2.0, 3.0, 1.0, 0.34);
            let r = torus_knot_rail(t, 2.0, 3.0, 1.0, 0.13);
            let d = ((r[0] - a[0]).powi(2) + (r[1] - a[1]).powi(2) + (r[2] - a[2]).powi(2)).sqrt();
            assert!((d - 0.13).abs() < 1e-3, "{d}");
        }
    }

    #[test]
    fn the_wave_moves_a_sample_only_when_it_is_on() {
        let p = [0.5, 0.2, -0.3];
        assert_eq!(wave_displace(p, 1.0, 2.0, 0.0), p);
        assert_ne!(wave_displace(p, 1.0, 2.0, 1.0), p);
        assert!((wrap_tau(-0.5) - (TAU - 0.5)).abs() < 1e-5);
    }
}

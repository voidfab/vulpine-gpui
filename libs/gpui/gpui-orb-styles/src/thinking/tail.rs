//! Ours: the chase, a fox after its own tail. One dotted run around a tilted ring: a hot nose, a lean body, the brush
//! swelling behind it and the brush's pale tip just ahead of the nose. The gap between nose and tip opens and closes
//! (almost caught, never quite) and the lap surges and eases on two tempi, so it never loops evenly. A faint shell
//! inside the ring is the little world it runs around.

use super::geom::{radius_scale, Proj, TAU};
use super::opts::{Opts, K};
use super::sphere::ghost_sphere;
use super::Linework;
use std::f64::consts::PI;

pub(crate) fn tail(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let c = size / 2.0;
    let r = c * 0.76 * o.get(K::Spread, 1.0);
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    let n = o.get(K::DotN, 30.0).round().clamp(6.0, 512.0) as usize;
    let pt = Proj::new(t * 0.09, 0.62 + 0.1 * (t * 0.31).sin(), c, c, 1.0);
    let nose = t * 1.55 + 0.42 * (t * 0.83).sin() + 0.2 * (t * 0.37).sin();
    let gap = 0.62 + 0.38 * (t * 0.71 + 1.0).sin();
    let arc = TAU - gap;
    let (r_base, r_depth) = (o.get(K::RBase, 1.0), o.get(K::RDepth, 1.5));
    for i in 0..n {
        let u = i as f64 / (n - 1) as f64;
        let ang = nose - u * arc;
        // the brush sways more toward its tip
        let sway = 0.11 * u * (ang * 2.0 + t * 1.3).sin();
        let [px, py, z] = pt.project(ang.cos() * r, sway * r, ang.sin() * r);
        let depth = ((z / r + 1.0) / 2.0).clamp(0.0, 1.0);
        let body = (1.0 - u / 0.22).max(0.0);
        let brush = (PI * ((u - 0.3) / 0.7).clamp(0.0, 1.0).powf(0.8))
            .sin()
            .max(0.0);
        let tip = ((u - 0.84) / 0.16).clamp(0.0, 1.0);
        // a flatter profile than a comet's: the run is lit all the way round, the nose only a little heavier
        let girth = 0.62 + 0.62 * body.powf(1.5) + 0.72 * brush;
        let lit = body.max(tip);
        let white = (0.42 - 0.28 * depth) * (1.0 - lit) + 0.08 * lit;
        // the run stays readable on its far half: depth dims it, it does not hide it
        let alpha = (0.7 + 0.3 * depth) * (0.62 + 0.38 * body.max(brush).max(tip));
        out.dot(
            px,
            py,
            z,
            (r_base + r_depth) * (0.6 + 0.4 * depth) * girth * rs,
            white,
            alpha,
        );
        out.hot(body.powf(0.7));
    }
    // the little world it runs around: a faint shell inside the ring
    ghost_sphere(&pt, r * 0.74, o.get(K::GhostN, 90.0), rs, out);
}

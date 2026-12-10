//! The fork extras as the megafork carries them (`thinking-orbs-mega`, MIT; see `LICENSE-thinking-orbs`): rest (the
//! animated fork's idle), focus, gyro and echo (gpui-thinking-orbs' focusing, pondering and recalling, ported back
//! through `engine/rest.ts`), the sonar (`engine/rings.ts`, waiting) and the voice-orb field (`engine/presence.ts`:
//! presence, cognition, speaking).
//!
//! Ours: each painter marks its live part with `Linework::hot` (a core, a traveller, the sweep).

use super::geom::{fib_dir, frac, hash_d, radius_scale, vnoise, Proj, TAU};
use super::opts::{Opts, K};
use super::{Linework, Mode};
use std::f64::consts::PI;

/// A Fibonacci shell that turns lazily, nods, and lets each dot creep on its own small circle.
pub(crate) fn rest(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let c = size / 2.0;
    let r = c * 0.82;
    let pt = Proj::new(
        t * o.get(K::Spin, 0.34),
        0.34 + 0.08 * (t * 0.17).sin(),
        c,
        c,
        1.0,
    );
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    let n = o.get(K::DotN, 170.0).round().max(8.0) as usize;
    let breath = o.get(K::Breath, 0.018);
    let drift = o.get(K::Drift, 0.022);
    let a_far = o.get(K::AFar, 0.72);
    for i in 0..n.min(4096) {
        let [dx, dy, dz] = fib_dir(i, n);
        let h1 = hash_d(i as f64, 3.1);
        let h2 = hash_d(i as f64, 7.7);
        let (ax, az) = if dz.abs() > 0.9 {
            (1.0, 0.0)
        } else {
            (0.0, 1.0)
        };
        let (mut ux, mut uy, mut uz) = (dy * az, dz * ax - dx * az, -dy * ax);
        let ul = (ux * ux + uy * uy + uz * uz).sqrt();
        let ul = if ul == 0.0 { 1.0 } else { ul };
        ux /= ul;
        uy /= ul;
        uz /= ul;
        let (vx, vy, vz) = (dy * uz - dz * uy, dz * ux - dx * uz, dx * uy - dy * ux);
        let ph = h2 * TAU + t * o.get(K::DriftRate, 0.31);
        let (cp, sp) = (ph.cos() * drift, ph.sin() * drift);
        let rr = r * (1.0 + breath * (t * o.get(K::BreathRate, 0.53) + h1 * TAU).sin());
        let [px, py, z] = pt.project(
            (dx + ux * cp + vx * sp) * rr,
            (dy + uy * cp + vy * sp) * rr,
            (dz + uz * cp + vz * sp) * rr,
        );
        let depth = ((z / r + 1.0) / 2.0).clamp(0.0, 1.0);
        let rad = (o.get(K::RBase, 0.7) + o.get(K::RDepth, 2.0) * depth) * rs;
        let white = o.get(K::InkFar, 0.62) - o.get(K::InkSpan, 0.54) * depth;
        out.dot(px, py, z, rad, white, a_far + (1.0 - a_far) * depth);
    }
}

fn unit(i: usize, n: usize) -> (f64, f64) {
    let a = i as f64 / n as f64 * TAU;
    (a.cos(), a.sin())
}

/// Iris-like streams converge on a small focal core.
pub(crate) fn focus(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let center = size / 2.0;
    let extent = size * 0.38 * o.get(K::Spread, 1.0);
    let lanes = o.get(K::Lanes, 6.0).round().max(1.0) as usize;
    let segs = o.get(K::Segs, 12.0).round().max(1.0) as usize;
    let core_n = o.get(K::Particles, 5.0).round().max(1.0) as usize;
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    let r_base = o.get(K::RBase, 0.9);
    let r_depth = o.get(K::RDepth, 1.25);
    let openness = 0.5 + 0.5 * (t * 0.9).sin();
    let inner = 0.12 + 0.2 * openness;
    let rotation = t * 0.11;
    for lane in 0..lanes.min(64) {
        let (dx0, dy0) = unit(lane, lanes);
        for i in 0..segs.min(512) {
            let u = (i as f64 + 0.5) / segs as f64;
            let radial = inner + (1.0 - inner) * u;
            let curl = (0.88 - 0.24 * openness) * (1.0 - u).powf(1.25);
            let (st, ct) = (rotation + curl).sin_cos();
            let dx = dx0 * ct - dy0 * st;
            let dy = dx0 * st + dy0 * ct;
            let shimmer = 0.96 + 0.05 * (t * 1.4 + lane as f64 * 0.8).sin();
            out.dot(
                center + dx * extent * radial,
                center + dy * extent * radial,
                0.0,
                (r_base + r_depth * (1.0 - u)) * shimmer * rs,
                0.12 + 0.52 * u,
                0.48 + 0.52 * (PI * u).sin(),
            );
        }
    }
    let core_r = size * (0.035 + 0.004 * (t * 1.5).sin());
    for i in 0..core_n.min(64) {
        let (px, py) = unit(i, core_n);
        out.dot(
            center + px * core_r,
            center + py * core_r,
            0.0,
            (r_base + r_depth * 1.15) * rs,
            0.08,
            1.0,
        );
        out.hot(1.0);
    }
}

/// Counter-rotating great circles: a gyroscope with a thought running each loop.
pub(crate) fn gyro(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let center = size / 2.0;
    let radius = size * 0.385 * o.get(K::Spread, 1.0);
    let rings = o.get(K::Lanes, 3.0).round().clamp(1.0, 6.0) as usize;
    let segs = o.get(K::Segs, 24.0).round().max(3.0) as usize;
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    let r_base = o.get(K::RBase, 0.8);
    let r_depth = o.get(K::RDepth, 1.5);
    let proj = Proj::new(t * 0.055, 0.18, center, center, radius);
    for ring in 0..rings {
        let rf = ring as f64;
        let spread = if rings > 1 {
            rf / (rings - 1) as f64 - 0.5
        } else {
            0.0
        };
        let (sx, cx) = (spread * 1.55 + 0.12 * (t * 0.16 + rf).sin()).sin_cos();
        let (sy, cy) = (rf * PI / rings as f64 + 0.32).sin_cos();
        let direction = if ring % 2 == 0 { 1.0 } else { -1.0 };
        let orient = |ca: f64, sa: f64| {
            let (y1, z1) = (sa * cx, sa * sx);
            (ca * cy + z1 * sy, y1, -ca * sy + z1 * cy)
        };
        for i in 0..segs.min(512) {
            let (ca, sa) = unit(i, segs);
            let (x, y, z) = orient(ca, sa);
            let [px, py, dz] = proj.project(x, y, z);
            let depth = (dz + 1.0) * 0.5;
            let rad = (r_base * 0.9 + r_depth * 0.5 * depth) * rs;
            out.dot(px, py, dz, rad, 0.62 - 0.34 * depth, 0.34 + 0.4 * depth);
        }
        let travel = t * (0.72 + rf * 0.08) * direction + rf * TAU / rings as f64;
        for (trail, offset) in [(0, 0.0), (1, -0.22 * direction)] {
            let (x, y, z) = orient((travel + offset).cos(), (travel + offset).sin());
            let [px, py, dz] = proj.project(x, y, z);
            let depth = (dz + 1.0) * 0.5;
            let strength = if trail == 0 { 1.0 } else { 0.48 };
            out.dot(
                px,
                py,
                dz + 0.002,
                (r_base + r_depth * depth + 1.65 * strength) * rs,
                0.44 - 0.42 * depth - 0.2 * strength,
                (0.55 + 0.45 * depth) * strength,
            );
            out.hot(strength);
        }
    }
}

/// Concentric echoes leave a steady core and dissolve at the boundary.
pub(crate) fn echo(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let center = size / 2.0;
    let extent = size * 0.4 * o.get(K::Spread, 1.0);
    let rings = o.get(K::Lanes, 4.0).round().max(1.0) as usize;
    let segs = o.get(K::Segs, 18.0).round().max(3.0) as usize;
    let core_n = o.get(K::Particles, 3.0).round().max(1.0) as usize;
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    let r_base = o.get(K::RBase, 0.85);
    let r_depth = o.get(K::RDepth, 1.05);
    for ring in 0..rings.min(64) {
        let phase = frac(t * 0.14 + ring as f64 / rings as f64);
        let radius = extent * (0.13 + 0.87 * phase);
        let life = (PI * phase).sin().max(0.0);
        let (st, ct) = (ring as f64 * 0.37 - t * 0.1).sin_cos();
        for i in 0..segs.min(512) {
            let (px, py) = unit(i, segs);
            let (x, y) = (px * ct - py * st, px * st + py * ct);
            out.dot(
                center + x * radius,
                center + y * radius,
                0.0,
                (r_base + r_depth * (1.0 - phase)) * rs,
                0.18 + 0.52 * phase,
                life.powf(0.58),
            );
        }
    }
    let core_r = size * 0.025;
    for i in 0..core_n.min(64) {
        let (px, py) = unit(i, core_n);
        out.dot(
            center + px * core_r,
            center + py * core_r,
            0.0,
            (r_base + r_depth * 1.4) * rs,
            0.06,
            1.0,
        );
        out.hot(1.0);
    }
}

/// Sonar: rings expand from the centre and fade, aged by their ink; the emitter pulses once per ring.
pub(crate) fn sonar(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let c = size / 2.0;
    let max_r = c * o.get(K::Reach, 0.9);
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    let ring_n = o.get(K::RingN, 4.0).round().max(1.0) as usize;
    let ring_dots = o.get(K::RingDots, 34.0).round().max(4.0);
    let spin = t * o.get(K::Spin, 0.25);
    let period = o.get(K::Period, 1.6);
    for k in 0..ring_n.min(64) {
        let kf = k as f64;
        let fr = (t / period + kf / ring_n as f64) % 1.0;
        let r = max_r * fr;
        if r < 0.5 {
            continue;
        }
        let fade_in = (fr / 0.1).min(1.0);
        let alpha = o.get(K::RingA, 1.0) * fade_in * (1.0 - o.get(K::Fade, 0.3) * fr);
        if alpha < 0.03 {
            continue;
        }
        let n = (ring_dots * (0.34 + 0.66 * fr)).round().max(6.0) as usize;
        let off = spin * if k % 2 == 0 { 1.0 } else { -1.0 } + kf * 0.7;
        let rad = (o.get(K::RBase, 2.3) - o.get(K::RTaper, 1.0) * fr) * rs;
        let white = o.get(K::InkNear, 0.08) + o.get(K::InkSpan, 0.5) * fr;
        for i in 0..n.min(1024) {
            let ang = i as f64 / n as f64 * TAU + off;
            out.dot(
                c + ang.cos() * r,
                c + ang.sin() * r,
                kf * 0.001,
                rad,
                white,
                alpha,
            );
        }
    }
    let pulse = 1.0 - ((t / period) % (1.0 / ring_n as f64)) * ring_n as f64;
    out.dot(
        c,
        c,
        1.0,
        (o.get(K::RCore, 1.8) + o.get(K::RPulse, 0.9) * pulse) * rs,
        0.06,
        1.0,
    );
    out.hot(1.0);
}

/// The voice-orb field: a Fibonacci lattice under value noise; cognition adds a longitude sweep, speaking adds
/// latitude ripples (`energy` swells it and adds a halo; no preset sets it).
pub(crate) fn field(kind: Mode, size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let c = size / 2.0;
    let r = c * 0.78;
    let n = o.get(K::DotN, 160.0).round().max(24.0) as usize;
    let energy = o.get(K::Energy, 0.0);
    let pt = Proj::new(t * 0.07, 0.32 + 0.04 * (t * 0.21).sin(), c, c, 1.0);
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    let breath = 0.018 * (t * 0.48).sin() + energy * 0.04;
    for i in 0..n.min(4096) {
        let [dx, dy, dz] = fib_dir(i, n);
        let edge = 0.035 * vnoise(dx * 2.1 + t * 0.11, dy * 2.1 - t * 0.09)
            + 0.018 * vnoise(dx * 4.2 - t * 0.17, dz * 4.2 + t * 0.13);
        let mut rr = r * (1.0 + breath + edge);
        if kind == Mode::Ripple {
            let lat = dy.clamp(-1.0, 1.0).acos();
            rr *= 1.0 + 0.055 * (lat * 8.0 - t * 3.4).sin() * (0.45 + energy);
        }
        let [px, py, z] = pt.project(dx * rr, dy * rr, dz * rr);
        let depth = ((z / r + 1.0) / 2.0).clamp(0.0, 1.0);
        let kd = (dx * -0.45 + dy * 0.55 + dz * 0.7).max(0.0);
        let mut white = 0.62 - 0.42 * depth - 0.12 * kd;
        let mut a = 0.22 + 0.62 * depth;
        let mut hot = 0.0;
        if kind == Mode::Cognition {
            let lon = dz.atan2(dx);
            let sweep = (t * 1.15) % TAU - PI;
            let d_lon = (lon - sweep).sin().atan2((lon - sweep).cos());
            let band = (-(d_lon * d_lon) / 0.18).exp();
            white -= band * 0.28;
            a += band * 0.22;
            hot = band;
        }
        if kind == Mode::Field {
            a *= 0.72 + 0.18 * depth;
        }
        let rad = (o.get(K::RBase, 0.75) + o.get(K::RDepth, 1.7) * depth) * rs;
        out.dot(px, py, z, rad, white, a);
        out.hot(hot);
    }
    if energy > 0.35 {
        let halo = (n as f64 * 0.12).round() as usize;
        for i in 0..halo {
            let [dx, dy, dz] = fib_dir(i * 3 + 1, halo * 3);
            let [px, py, z] = pt.project(dx * r * 1.14, dy * r * 1.14, dz * r * 1.14);
            let depth = (z / r + 1.0) / 2.0;
            out.dot(
                px,
                py,
                z,
                0.55 * rs,
                0.2,
                0.12 + 0.25 * energy * depth.max(0.0),
            );
        }
    }
}

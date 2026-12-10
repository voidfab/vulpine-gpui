//! The sphere painters of thinking-orbs 0.3.1 (MIT; see `LICENSE-thinking-orbs`), ported line for line from the
//! megafork's `engine/orbits.ts`, `lattice.ts`, `braid.ts` and `ribbon.ts`: orbits (working), the globe (searching),
//! the rubik solver (solving), the wave (listening), the braid (weaving) and the ribbon, face-on the ring (composing,
//! breathing).
//!
//! Ours: each painter marks its live part with `Linework::hot` (the particles, the scan, the band in hand, the crest)
//! for a palette's accent. The geometry is upstream's, untouched.

use super::geom::{angle_delta, count, fib_dir, frac, hash_d, radius_scale, Proj, TAU};
use super::opts::{Opts, K};
use super::Linework;
use std::f64::consts::PI;

/// Particles on tilted orbits, each orbit a ghost path.
pub(crate) fn orbits(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let c = size / 2.0;
    let r = c * 0.82;
    let pt = Proj::new(t * 0.12, 0.3, c, c, 1.0);
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    let orbit_n = count(o.get(K::OrbitN, 12.0));
    let ghost_n = o.get(K::GhostN, 40.0);
    let particles = o.get(K::Particles, 3.0);
    for orb in 0..orbit_n {
        let h1 = hash_d(orb as f64, 1.7);
        let h2 = hash_d(orb as f64, 5.2);
        let h3 = hash_d(orb as f64, 8.9);
        let ro = r * (0.45 + 0.52 * h1);
        let th = h1 * TAU;
        let phi = (2.0 * h2 - 1.0).acos();
        // the orbit plane's basis (u, v perpendicular to the normal n)
        let (nx, ny, nz) = (phi.sin() * th.cos(), phi.cos(), phi.sin() * th.sin());
        let (mut ux, mut uy, uz) = (-ny, nx, 0.0);
        let ul = (ux * ux + uy * uy).sqrt().max(1e-6);
        ux /= ul;
        uy /= ul;
        let (vx, vy, vz) = (ny * uz - nz * uy, nz * ux - nx * uz, nx * uy - ny * ux);
        let speed = (0.25 + 0.55 * h3) * if h3 > 0.5 { 1.0 } else { -1.0 };
        let on_orbit = |a: f64| {
            let (ca, sa) = (a.cos(), a.sin());
            pt.project(
                (ux * ca + vx * sa) * ro,
                (uy * ca + vy * sa) * ro,
                (uz * ca + vz * sa) * ro,
            )
        };
        for k in 0..count(ghost_n) {
            let [px, py, z] = on_orbit(k as f64 / ghost_n * TAU);
            let depth = (z / ro + 1.0) / 2.0;
            let a = o.get(K::GhostA, 0.5) * (0.4 + 0.6 * depth);
            out.dot(px, py, z, o.get(K::GhostR, 0.9) * rs, 0.72, a);
        }
        for m in 0..count(particles) {
            let [px, py, z] = on_orbit(t * speed + m as f64 / particles * TAU + h2 * 6.0);
            let depth = (z / ro + 1.0) / 2.0;
            let rad = (o.get(K::PartR, 1.2) + o.get(K::PartRDepth, 1.6) * depth) * rs;
            out.dot(px, py, z, rad, 0.3 - 0.22 * depth, 1.0);
            out.hot(1.0);
        }
    }
}

/// Walk a lat/long lattice on the unit sphere, thinning each ring by its latitude.
fn lattice(rings: f64, lon_density: f64, mut visit: impl FnMut(usize, f64, f64, f64)) {
    for li in 0..=count(rings.floor()) {
        let lat = -PI / 2.0 + (li as f64 / rings) * PI;
        let (cos_lat, sin_lat) = (lat.cos(), lat.sin());
        let lon_count = (cos_lat.abs() * lon_density).round().max(1.0);
        for lj in 0..count(lon_count) {
            let lon = lj as f64 / lon_count * TAU;
            visit(li, cos_lat, sin_lat, lon);
        }
    }
}

/// A lat/long field; a scan meridian sweeps it as a size ripple.
pub(crate) fn globe(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let spin = 0.5;
    let c = size / 2.0;
    let tilt = 0.4 + 0.06 * (t * 0.35).sin();
    let pt = Proj::new(t * spin, tilt, c, c, c * 0.82);
    let scan = t * (spin + (1.7 - spin) * o.get(K::ScanMul, 1.0));
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    let dim = o.get(K::DimBase, 1.0);
    let lattice_rings = o.get(K::LatRings, 17.0);
    lattice(
        lattice_rings,
        o.get(K::LonDensity, 44.0),
        |_, cos_lat, sin_lat, lon| {
            let [px, py, z] = pt.project(cos_lat * lon.cos(), sin_lat, cos_lat * lon.sin());
            let depth = (z + 1.0) / 2.0;
            let d = angle_delta(lon + t * spin, scan);
            let boost = (-(d * d) / 0.18).exp() * z.max(0.0);
            let rad = (o.get(K::RBase, 0.6)
                + o.get(K::RDepth, 1.7) * depth
                + o.get(K::RBoost, 1.0) * boost)
                * rs;
            let white = o.get(K::InkFar, 0.62) - o.get(K::InkSpan, 0.54) * depth;
            out.dot(px, py, z, rad, white, dim + (1.0 - dim) * boost.min(1.0));
            out.hot(boost);
        },
    );
}

/// The most solver moves a frame keeps (upstream's moves are 14 at most in any preset).
const MAX_MOVES: usize = 64;

#[derive(Clone, Copy, Default)]
struct Move {
    axis: u8,
    lo: f64,
    hi: f64,
    ang: f64,
}

/// Bands twist in quarter turns: rapid eased moves scramble, then replay in reverse, rest, repeat.
pub(crate) fn rubik(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let c = size / 2.0;
    let pt = Proj::new(t * 0.55, 0.35 + 0.1 * (t * 0.9).sin(), c, c, c * 0.82);
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    let n = count(o.get(K::MoveCount, 14.0)).min(MAX_MOVES);
    let mut moves = [Move::default(); MAX_MOVES];
    for (i, mv) in moves.iter_mut().enumerate().take(n) {
        let i = i as f64;
        let lo = -1.0 + 0.5 * (hash_d(i, 5.9) * 4.0).floor().min(3.0);
        let dir = if hash_d(i, 7.7) < 0.5 { 1.0 } else { -1.0 };
        *mv = Move {
            axis: (hash_d(i, 2.3) * 3.0).floor().min(2.0) as u8,
            lo,
            hi: lo + 0.5,
            ang: dir * PI / 2.0,
        };
    }
    // the solve cycle: how far each move has turned, and the one turning now
    let (slot_dur, rest) = (0.42, 1.2);
    let mut amount = [0.0_f64; MAX_MOVES];
    let mut active = None;
    let span = 2.0 * n as f64 * slot_dur;
    let tc = t % (span + rest);
    if tc < span {
        let slot = (tc / slot_dur).floor();
        let p = (tc - slot * slot_dur) / slot_dur;
        let ep = 1.0 - (1.0 - (p / 0.7).min(1.0)).powi(3);
        let slot = slot as usize;
        if slot < n {
            amount[..slot].fill(1.0);
            amount[slot] = ep;
            active = Some(slot);
        } else if slot < 2 * n {
            let u = 2 * n - 1 - slot;
            amount[..u].fill(1.0);
            amount[u] = 1.0 - ep;
            active = Some(u);
        }
    }
    lattice(
        o.get(K::LatRings, 15.0),
        o.get(K::LonDensity, 40.0),
        |_, cos_lat, sin_lat, lon| {
            let (mut x, mut y, mut z) = (cos_lat * lon.cos(), sin_lat, cos_lat * lon.sin());
            let mut in_active = false;
            for (i, mv) in moves.iter().enumerate().take(n) {
                if amount[i] <= 0.0 {
                    continue;
                }
                let coord = match mv.axis {
                    0 => x,
                    1 => y,
                    _ => z,
                };
                if coord < mv.lo || coord >= mv.hi {
                    continue;
                }
                if active == Some(i) {
                    in_active = true;
                }
                let (sa, ca) = (mv.ang * amount[i]).sin_cos();
                match mv.axis {
                    0 => (y, z) = (y * ca - z * sa, y * sa + z * ca),
                    1 => (x, z) = (x * ca + z * sa, -x * sa + z * ca),
                    _ => (x, y) = (x * ca - y * sa, x * sa + y * ca),
                }
            }
            let [px, py, zr] = pt.project(x, y, z);
            let depth = (zr + 1.0) / 2.0;
            let hand = if in_active {
                o.get(K::RActive, 0.3)
            } else {
                0.0
            };
            let rad = (o.get(K::RBase, 0.6) + o.get(K::RDepth, 1.7) * depth + hand) * rs;
            let white = o.get(K::InkFar, 0.62)
                - o.get(K::InkSpan, 0.54) * depth
                - if in_active { 0.14 } else { 0.0 };
            out.dot(px, py, zr, rad, white, 1.0);
            out.hot(if in_active { 1.0 } else { 0.0 });
        },
    );
}

/// A waveform rolls through the latitude rings.
pub(crate) fn wave(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let c = size / 2.0;
    let r = c * 0.874;
    let pt = Proj::new(t * 0.18, 0.38, c, c, 1.0);
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    lattice(
        o.get(K::Rings, 15.0),
        o.get(K::LonDensity, 40.0),
        |ri, cos_lat, sin_lat, lon| {
            let ri = ri as f64;
            // two waves, different tempi: organic, never quite repeating
            let w = 0.62 * (t * 2.1 - ri * 0.52).sin() + 0.38 * (t * 1.27 + ri * 0.83).sin();
            let rr = r * (0.88 + 0.105 * w);
            let [px, py, z] = pt.project(
                cos_lat * lon.cos() * rr,
                sin_lat * rr,
                cos_lat * lon.sin() * rr,
            );
            let depth = (z / r + 1.0) / 2.0;
            let crest = w.max(0.0);
            let rad =
                (o.get(K::RBase, 0.6) + o.get(K::RDepth, 1.7) * depth) * (1.0 + 0.4 * crest) * rs;
            out.dot(px, py, z, rad, 0.66 - 0.56 * depth - 0.1 * crest, 1.0);
            // ours: only the crest's peak is the hot part
            out.hot(((crest - 0.6) / 0.4).max(0.0));
        },
    );
}

/// The faint sphere behind the braid and the ribbon.
pub(crate) fn ghost_sphere(pt: &Proj, r: f64, n: f64, rs: f64, out: &mut Linework) {
    for i in 0..count(n) {
        let d = fib_dir(i, n as usize);
        let [px, py, z] = pt.project(d[0] * r, d[1] * r, d[2] * r);
        let depth = (z / r + 1.0) / 2.0;
        out.dot(px, py, z, 0.8 * rs, 0.78, 0.1 + 0.22 * depth);
    }
}

/// Three strands plait around the sphere, trading places as they breathe.
pub(crate) fn braid(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let c = size / 2.0;
    let r = c * 0.76;
    let pt = Proj::new(t * 0.4, 0.3, c, c, 1.0);
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    ghost_sphere(&pt, r, o.get(K::GhostN, 150.0), rs, out);
    let strand_n = o.get(K::StrandN, 52.0);
    let turns = o.get(K::Turns, 3.0);
    for s in 0..3 {
        let phase = s as f64 / 3.0 * TAU;
        for i in 0..count(strand_n) {
            let u = (frac(i as f64 / strand_n + t * 0.045) * 2.0 - 1.0) * 0.96;
            let surf = (1.0 - u * u).max(0.0).sqrt();
            let end_fade = ((1.0 - u.abs()) / 0.1).min(1.0);
            let a = u * PI * turns + phase;
            let weave = 1.0 + 0.075 * (u * PI * turns * 2.0 + phase * 2.0 + t * 0.8).sin();
            let rr = surf * r * weave;
            let [px, py, zr] = pt.project(a.cos() * rr, u * r * weave, a.sin() * rr);
            let depth = (zr / r + 1.0) / 2.0;
            let rad = (o.get(K::RBase, 1.2) + o.get(K::RDepth, 1.8) * depth) * rs;
            out.dot(
                px,
                py,
                zr,
                rad,
                0.55 - 0.45 * depth,
                end_fade * (0.45 + 0.55 * depth),
            );
            // ours: one strand of the three is the hot one
            out.hot(if s == 0 { 0.85 } else { 0.0 });
        }
    }
}

/// An undulating sash of parallel strands on a great circle; face-on, a ring whose radius undulates.
pub(crate) fn ribbon(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let c = size / 2.0;
    let r = c * 0.78;
    let spin = o.get(K::Spin, 1.0);
    let cam_tilt = 0.3;
    let pt = Proj::new(t * 0.1 * spin, cam_tilt, c, c, 1.0);
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    ghost_sphere(&pt, r, o.get(K::GhostN, 150.0), rs, out);
    let face_on = o.get(K::FaceOn, 0.0) != 0.0;
    let ya = t * 0.24 * spin;
    let ta = if face_on {
        -cam_tilt
    } else {
        0.55 + 0.3 * (t * 0.18).sin() * spin
    };
    let (ux, uy, uz) = (ya.cos(), 0.0, ya.sin());
    let (vx, vy, vz) = (-uz * ta.sin(), ta.cos(), ux * ta.sin());
    let (nx, ny, nz) = (uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx);
    let wob_mul = o.get(K::WobMul, 1.0);
    let base_r = if face_on {
        r / (1.0 + 0.85 * 0.23 * wob_mul)
    } else {
        r
    };
    let segs = o.get(K::Segs, 88.0);
    let lanes = (o.get(K::Lanes, 5.0) * o.get(K::BandMul, 1.0))
        .round()
        .max(1.0);
    let half = (lanes - 1.0) / 2.0;
    for w in 0..count(lanes) {
        let w = w as f64;
        let lane_off = (w - half) * 0.075;
        let edge = (w - half).abs() / half.max(1.0);
        for k in 0..count(segs) {
            let a = k as f64 / segs * TAU;
            let wob = (0.16 * (a * 3.0 - t * 1.7 + w * 0.22).sin()
                + 0.07 * (a * 5.0 + t * 1.1).sin())
                * wob_mul;
            let radial = if face_on { 1.0 + wob } else { 1.0 };
            let off = if face_on { lane_off } else { lane_off + wob };
            let x = ux * a.cos() + vx * a.sin() + nx * off;
            let y = uy * a.cos() + vy * a.sin() + ny * off;
            let z = uz * a.cos() + vz * a.sin() + nz * off;
            let l = (x * x + y * y + z * z).sqrt();
            let rr = base_r * radial;
            let [px, py, zr] = pt.project(x / l * rr, y / l * rr, z / l * rr);
            let depth = (zr / r + 1.0) / 2.0;
            let rad =
                (o.get(K::RBase, 1.1) + o.get(K::RDepth, 1.7) * depth) * (1.0 - 0.25 * edge) * rs;
            out.dot(
                px,
                py,
                zr,
                rad,
                0.52 - 0.44 * depth + 0.18 * edge,
                0.4 + 0.6 * depth,
            );
            // ours: the sash's middle lane is the hot one
            out.hot(if edge < 0.2 { 0.8 } else { 0.0 });
        }
    }
}

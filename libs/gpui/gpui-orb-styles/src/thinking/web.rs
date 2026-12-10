//! The connecting state's constellation (thinking-orbs 0.3.1's `engine/web.ts`, MIT; see `LICENSE-thinking-orbs`):
//! nodes drift on the sphere under slow value noise, any pair closer than `thr` grows an edge, and bright packets run
//! between node pairs picked again every so often.
//!
//! The Web look (`styles/web.wgsl`) draws the same constellation on the GPU, seeded by the crate's integer hash (a
//! GPU's sin is not one function on every Mac) with each packet faded in and out at the ends of its run:
//! [`Seed::House`] is that look's CPU twin. The connecting state keeps upstream's seed ([`Seed::Upstream`]).

use super::geom::{count, fib_dir, frac, hash_d, lerp, radius_scale, vnoise, Proj};
use super::opts::{Opts, K};
use super::Linework;

/// The most nodes a frame keeps (the presets ask for 41 at most).
const MAX_NODES: usize = 128;

/// What seeds the drift and the packets' routes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Seed {
    /// Upstream's sin hash on doubles (the connecting state; the golden vectors).
    Upstream,
    /// The crate's integer hash and value noise (`crate::hash`, the prelude's twin), the packets faded at their ends.
    House,
}

impl Seed {
    fn noise(self, x: f64, y: f64) -> f64 {
        match self {
            Seed::Upstream => vnoise(x, y),
            Seed::House => f64::from(crate::hash::noise([x as f32, y as f32])),
        }
    }

    fn hash(self, a: f64, b: f64) -> f64 {
        match self {
            Seed::Upstream => hash_d(a, b),
            Seed::House => f64::from(crate::hash::hash([a as f32, b as f32])),
        }
    }

    /// A packet's ink over its run (`f` in 0..1): upstream's is constant; the house seed's comes in from nothing and
    /// goes out again (`wb_fade` in web.wgsl), so the jump to its next route is never seen.
    pub(crate) fn fade(self, f: f64) -> f64 {
        match self {
            Seed::Upstream => 1.0,
            Seed::House => {
                let s = |e0: f64, e1: f64, x: f64| {
                    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                };
                s(0.0, 0.12, f) * (1.0 - s(0.88, 1.0, f))
            }
        }
    }
}

pub(crate) fn web(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    web_seeded(size, t, o, Seed::Upstream, out);
}

/// [`web`] on a seed of the caller's.
pub(crate) fn web_seeded(size: f64, t: f64, o: &Opts, seed: Seed, out: &mut Linework) {
    let c = size / 2.0;
    let r = c * 0.8 * o.get(K::Spread, 1.0);
    // the projector carries the radius as its scale: node vectors stay unit length, distances are on the unit sphere
    let pt = Proj::new(t * 0.12, 0.32, c, c, r);
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    let node_n = o.get(K::NodeN, 30.0);
    let n = count(node_n).min(MAX_NODES);
    let thr = o.get(K::Thr, 0.72);
    let node_r = o.get(K::NodeR, 1.4);
    let node_r_depth = o.get(K::NodeRDepth, 1.8);

    let mut nodes = [[0.0_f64; 3]; MAX_NODES];
    for (i, node) in nodes.iter_mut().enumerate().take(n) {
        let d = fib_dir(i, node_n as usize);
        let f = i as f64;
        let x = d[0] + 0.3 * (seed.noise(f * 0.31 + 9.0, t * 0.24) - 0.5) * 2.0;
        let y = d[1] + 0.3 * (seed.noise(f * 0.53 + 27.0, t * 0.21) - 0.5) * 2.0;
        let z = d[2] + 0.3 * (seed.noise(f * 0.77 + 55.0, t * 0.27) - 0.5) * 2.0;
        let l = (x * x + y * y + z * z).sqrt();
        *node = [x / l, y / l, z / l];
    }
    let nodes = &nodes[..n];

    // edges between close neighbours, alpha by proximity and depth
    let line_w = (o.get(K::LineW, 0.8) * rs).max(0.6);
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (nodes[i], nodes[j]);
            let dist =
                ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
            if dist >= thr {
                continue;
            }
            let [x1, y1, z1] = pt.project(a[0], a[1], a[2]);
            let [x2, y2, z2] = pt.project(b[0], b[1], b[2]);
            let depth = ((z1 + z2) / 2.0 + 1.0) / 2.0;
            out.line(
                x1,
                y1,
                x2,
                y2,
                0.42,
                (1.0 - dist / thr) * (0.3 + 0.55 * depth),
                line_w,
            );
        }
    }

    for (i, node) in nodes.iter().enumerate() {
        let [px, py, z] = pt.project(node[0], node[1], node[2]);
        let depth = (z + 1.0) / 2.0;
        let pulse = 1.0 + 0.25 * (t * 1.4 + i as f64 * 2.7).sin();
        out.dot(
            px,
            py,
            z,
            (node_r + node_r_depth * depth) * pulse * rs,
            0.55 - 0.45 * depth,
            1.0,
        );
    }

    // signals: bright packets running between paired nodes
    for s in 0..count(o.get(K::Signals, 5.0)) {
        let s = s as f64;
        let seg = (t * 0.55 + s * 7.31).floor();
        let a = (seed.hash(seg, s * 3.1 + 1.7) * node_n).floor() as usize;
        let b = (seed.hash(seg, s * 5.7 + 4.2) * node_n).floor() as usize;
        if a == b || a >= n || b >= n {
            continue;
        }
        let f = frac(t * 0.55 + s * 7.31);
        let x = lerp(nodes[a][0], nodes[b][0], f);
        let y = lerp(nodes[a][1], nodes[b][1], f);
        let z = lerp(nodes[a][2], nodes[b][2], f);
        let l = (x * x + y * y + z * z).sqrt().max(1e-6);
        let [px, py, zr] = pt.project(x / l, y / l, z / l);
        let depth = (zr + 1.0) / 2.0;
        out.dot(
            px,
            py,
            zr,
            (node_r * 1.5 + node_r_depth * depth) * rs,
            0.05,
            (0.5 + 0.5 * depth) * seed.fade(f),
        );
        // ours: the packets are the hot part
        out.hot(1.0);
    }
}

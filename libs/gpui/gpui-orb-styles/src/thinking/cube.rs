//! The building state's cube (the megafork's `ports/solid/src/engine/cube.ts`, MIT; see `LICENSE-thinking-orbs`): a
//! dotted wireframe cube tumbling on two axes, each of its twelve edges a row of depth-shaded dots, as the megafork's
//! Solid port draws it (the `building` state).

use super::geom::{radius_scale, Proj};
use super::opts::{Opts, K};
use super::Linework;

/// The twelve edges, corner to corner (front face, back face, the four that join them), in upstream's order.
pub(crate) const EDGES: [[f64; 6]; 12] = [
    [1.0, 1.0, 1.0, -1.0, 1.0, 1.0],
    [-1.0, 1.0, 1.0, -1.0, -1.0, 1.0],
    [-1.0, -1.0, 1.0, 1.0, -1.0, 1.0],
    [1.0, -1.0, 1.0, 1.0, 1.0, 1.0],
    [1.0, 1.0, -1.0, -1.0, 1.0, -1.0],
    [-1.0, 1.0, -1.0, -1.0, -1.0, -1.0],
    [-1.0, -1.0, -1.0, 1.0, -1.0, -1.0],
    [1.0, -1.0, -1.0, 1.0, 1.0, -1.0],
    [1.0, 1.0, 1.0, 1.0, 1.0, -1.0],
    [-1.0, 1.0, 1.0, -1.0, 1.0, -1.0],
    [-1.0, -1.0, 1.0, -1.0, -1.0, -1.0],
    [1.0, -1.0, 1.0, 1.0, -1.0, -1.0],
];

/// The dots on each edge: upstream's `max(2, floor(ghostN ?? 12))`, capped like every count here.
pub(crate) fn dots_per_edge(o: &Opts) -> usize {
    let n = o.get(K::GhostN, 12.0);
    if n.is_finite() {
        n.floor().clamp(2.0, 4096.0) as usize
    } else {
        2
    }
}

/// A tumbling cube of dotted edges (its corners drawn once per edge that meets there, as upstream's are).
pub(crate) fn cube(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let c = size / 2.0;
    // scaled down so the corners do not clip
    let r = c * 0.55;
    let spin = o.get(K::Spin, 1.0);
    let pt = Proj::new(t * 0.2 * spin, t * 0.15 * spin, c, c, 1.0);
    let rs = radius_scale(size, o.get(K::RsPow, 0.6));
    let n = dots_per_edge(o);
    // a corner's furthest reach in depth
    let max_z = r * 1.732;
    let (r_base, r_depth) = (o.get(K::RBase, 1.1), o.get(K::RDepth, 1.7));
    for [x1, y1, z1, x2, y2, z2] in EDGES {
        for i in 0..n {
            let f = i as f64 / (n - 1) as f64;
            let [px, py, pz] = pt.project(
                (x1 + (x2 - x1) * f) * r,
                (y1 + (y2 - y1) * f) * r,
                (z1 + (z2 - z1) * f) * r,
            );
            let depth = (pz / max_z + 1.0) / 2.0;
            out.dot(
                px,
                py,
                pz,
                (r_base + r_depth * depth) * rs,
                0.52 - 0.44 * depth,
                0.4 + 0.6 * depth,
            );
        }
    }
}

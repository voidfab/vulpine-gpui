//! The shaping state (thinking-orbs 0.3.1's `engine/morph.ts`, MIT; see `LICENSE-thinking-orbs`): a dotted outline
//! cycling circle, triangle, square. Each shape is a closed path by arc length from the top centre, clockwise; every
//! frame blends the two neighbouring paths and lays the dots evenly along the blend.

use super::geom::TAU;
use super::opts::{Opts, K};
use super::Linework;
use std::f64::consts::PI;

const HOLD: f64 = 1.4;
const MORPH: f64 = 0.9;
const SEG: f64 = HOLD + MORPH;
/// Samples along the blended outline.
const M: usize = 160;
/// The most dots the outline carries.
const MAX_DOTS: usize = 512;

const TRIANGLE: [[f64; 2]; 3] = [[0.0, -0.26], [0.24, 0.16], [-0.24, 0.16]];
// five vertices so the walk starts at the top centre like the other shapes
const SQUARE: [[f64; 2]; 5] = [
    [0.0, -0.2],
    [0.2, -0.2],
    [0.2, 0.2],
    [-0.2, 0.2],
    [-0.2, -0.2],
];

fn poly(verts: &[[f64; 2]], f: f64) -> [f64; 2] {
    let n = verts.len();
    let len = |i: usize| {
        let (a, b) = (verts[i], verts[(i + 1) % n]);
        (b[0] - a[0]).hypot(b[1] - a[1])
    };
    let total: f64 = (0..n).map(len).sum();
    let mut target = f * total;
    let mut i = 0;
    while target > len(i) && i < n - 1 {
        target -= len(i);
        i += 1;
    }
    let (a, b) = (verts[i], verts[(i + 1) % n]);
    let l = len(i);
    let ff = if l != 0.0 { (target / l).min(1.0) } else { 0.0 };
    [a[0] + (b[0] - a[0]) * ff, a[1] + (b[1] - a[1]) * ff]
}

fn shape(k: usize, f: f64) -> [f64; 2] {
    match k {
        0 => {
            let a = -PI / 2.0 + f * TAU;
            [a.cos() * 0.24, a.sin() * 0.24]
        }
        1 => poly(&TRIANGLE, f),
        _ => poly(&SQUARE, f),
    }
}

fn smooth(x: f64) -> f64 {
    x * x * (3.0 - 2.0 * x)
}

pub(crate) fn morph(size: f64, t: f64, o: &Opts, out: &mut Linework) {
    let tc = t % (SEG * 3.0);
    let k = (tc / SEG).floor() as usize % 3;
    let local = tc - k as f64 * SEG;
    let m = if local > HOLD {
        smooth((local - HOLD) / MORPH)
    } else {
        0.0
    };
    let spread = o.get(K::Spread, 1.0);
    let mut pts = [[0.0_f64; 2]; M];
    for (i, p) in pts.iter_mut().enumerate() {
        let f = i as f64 / M as f64;
        let (a, b) = (shape(k, f), shape((k + 1) % 3, f));
        *p = [
            (a[0] + (b[0] - a[0]) * m) * spread,
            (a[1] + (b[1] - a[1]) * m) * spread,
        ];
    }
    let pulse = 1.0 + 0.02 * (local * 3.1).sin();
    let mut lens = [0.0_f64; M];
    let mut total = 0.0;
    for i in 0..M {
        let (a, b) = (pts[i], pts[(i + 1) % M]);
        lens[i] = (b[0] - a[0]).hypot(b[1] - a[1]);
        total += lens[i];
    }
    // the radius follows rDot alone (the size knob); the count sets the gaps
    let n = ((34.0 * o.get(K::IconD, 1.0)).round().max(6.0) as usize).min(MAX_DOTS);
    let re = o.get(K::RDot, 0.021) * 1.35 * spread;
    let c = size / 2.0;
    let (mut seg, mut acc) = (0, 0.0);
    for k2 in 0..n {
        let target = k2 as f64 / n as f64 * total;
        while acc + lens[seg] < target && seg < M - 1 {
            acc += lens[seg];
            seg += 1;
        }
        let (a, b) = (pts[seg], pts[(seg + 1) % M]);
        let f = if lens[seg] != 0.0 {
            ((target - acc) / lens[seg]).min(1.0)
        } else {
            0.0
        };
        let x = (a[0] + (b[0] - a[0]) * f) * pulse;
        let y = (a[1] + (b[1] - a[1]) * f) * pulse;
        out.dot(
            c + x * size,
            c + y * size,
            0.0,
            (re * size).max(0.35),
            0.1,
            1.0,
        );
    }
}

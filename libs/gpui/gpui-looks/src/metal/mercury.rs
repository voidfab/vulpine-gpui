//! The metal family's liquid chrome as a flat material: Mercury's chrome (the Labs orb look in vulpine-gpui-orb-styles,
//! this repository's own, built by eye on its own renders) for a pill, a badge or a text instead of a ball. Seven sine
//! lobes bend a mirror of a made-up room; the image is pushed toward bright and dark, brightened at grazing angles,
//! crossed by fold lines with a bright lip, tinted cyan to violet where a thin film would show, and its highlights
//! compressed by a tanh. The CPU twin of `mercury_material` in [`super::MSL`].

use super::MetalLook;

const KS: [[f32; 2]; 7] = [
    [2.3, 0.7],
    [-1.1, 2.6],
    [3.1, -1.9],
    [0.6, -3.4],
    [-2.9, -1.2],
    [4.6, 2.1],
    [-3.8, 4.1],
];
const AMPS: [f32; 7] = [0.42, 0.36, 0.26, 0.22, 0.18, 0.12, 0.1];
const RATES: [f32; 7] = [0.21, -0.17, 0.29, -0.23, 0.13, 0.31, -0.27];
/// The fringe's three inks (straight sRGB): cyan, cobalt, violet.
pub const FRINGE: [[f32; 3]; 3] = [[0.525, 0.894, 1.0], [0.29, 0.455, 1.0], [0.627, 0.486, 1.0]];

fn sstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The studio (y up): a bright ceiling, a mid-grey room, a darker floor, a dim horizon, a key and a cool fill.
fn studio(d: [f32; 3]) -> [f32; 3] {
    let mut l = 0.36 + (1.0 - 0.36) * sstep(-0.7, 0.85, d[1]);
    l *= 1.0 - 0.45 * (-((d[1] + 0.08) * 5.0).powi(2)).exp();
    let key = norm3([-0.5, 0.65, 0.55]);
    let fill = norm3([0.8, -0.05, 0.6]);
    let k = 1.4 * (-6.0 * (1.0 - dot3(d, key))).exp();
    let f = 0.6 * (-5.0 * (1.0 - dot3(d, fill))).exp();
    let base = l + k;
    [
        base * 0.94 + f * 0.7,
        base * 0.98 + f * 0.85,
        base * 1.06 + f * 1.15,
    ]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = dot3(a, a).sqrt().max(1e-6);
    [a[0] / l, a[1] / l, a[2] / l]
}

/// The material at `uv` (0..1 over the sheet, y down) at `time` (seconds, the speed applied), premultiplied, opaque.
pub fn sample(look: &MetalLook, uv: [f32; 2], time: f32) -> [f32; 4] {
    let q = [(uv[0] - 0.5) * 3.2 * 1.3, (uv[1] - 0.5) * 1.4 * 1.3];
    let (mut h, mut gx, mut gy) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..7 {
        let phase = KS[i][0] * q[0] + KS[i][1] * q[1] + RATES[i] * time + i as f32 * 1.7;
        h += AMPS[i] * phase.sin();
        let c = AMPS[i] * phase.cos();
        gx += c * KS[i][0];
        gy += c * KS[i][1];
    }
    let s = 1.0 + 5.0 * 0.55;
    let th = (s * h).tanh();
    let norm = 1.0 / (s * 0.9).tanh();
    let fold = th * norm;
    let fslope = s * (1.0 - th * th) * norm * (gx * gx + gy * gy).sqrt();
    let n = norm3([-0.49 * gx, -0.49 * gy, 1.0]);
    let r = [
        2.0 * n[2] * n[0],
        2.0 * n[2] * n[1],
        2.0 * n[2] * n[2] - 1.0,
    ];
    let mut env = studio([r[0], -r[1], r[2]]);
    let lum = 0.2126 * env[0] + 0.7152 * env[1] + 0.0722 * env[2];
    let lc = lum.clamp(0.0, 1.0);
    let curved = lc + (lc * lc * (3.0 - 2.0 * lc) - lc) * 0.7 + (lum - 1.0).max(0.0);
    let k = curved / lum.max(1e-3);
    env = env.map(|c| c * k);
    let cosv = n[2].clamp(0.0, 1.0);
    let fres = 0.62 + 0.38 * (1.0 - cosv).powi(5);
    let sheen = 0.21 * (1.0 - cosv).powi(3);
    let line = (-fold * fold * 60.0).exp() * (fslope * 0.05).clamp(0.0, 1.0);
    let lip = 0.35 * (-((fold - 0.18) * 9.0).powi(2)).exp() * (fslope * 0.04).clamp(0.0, 1.0);
    let thin = (0.7 * line + 0.75 * (1.0 - cosv).powf(2.5)).clamp(0.0, 1.0);
    let phase = 0.4 * h + 1.4 * (1.0 - cosv);
    let w = [0.0f32, 0.333, 0.667].map(|o| 0.5 + 0.5 * (std::f32::consts::TAU * (phase + o)).cos());
    let sum = (w[0] + w[1] + w[2]).max(1e-3);
    let amount = 0.4 * thin;
    let mut out = [0.0f32; 4];
    for c in 0..3 {
        let mut v = look.tint[c] * env[c] * fres + sheen;
        v *= 1.0 - 0.7 * line;
        v += lip;
        let film = (FRINGE[0][c] * w[0] + FRINGE[1][c] * w[1] + FRINGE[2][c] * w[2]) / sum;
        v += (v * film * 1.5 + film * 0.15 - v) * amount;
        out[c] = (v * 1.3).tanh();
    }
    out[3] = 1.0;
    out
}

//! The Vulpi Mark as fields: the brand mark's outline, ears, visor and seam (the mark's 256 box mapped to a unit frame,
//! y up, the head about 1.9 wide and tall) as signed distances, a relief, a coat's lay and a tone. The strand looks
//! draw from them: the traces sample two baked textures ([textures]), the coat grows from baked roots ([roots]).
//! Numbers only: nothing here knows a window or a GPU.

pub type P = [f32; 2];

/// The outline's right half, chin to the crown's centre (the left half is its mirror).
pub const OUTLINE: [P; 12] = [
    [0.000, -0.969],
    [0.134, -0.905],
    [0.308, -0.773],
    [0.498, -0.604],
    [0.745, -0.348],
    [0.848, -0.228],
    [0.895, -0.158],
    [0.934, -0.041],
    [0.770, 0.566],
    [0.667, 0.891],
    [0.205, 0.307],
    [0.000, 0.307],
];
/// The ice visor's right half, its notch to its lower tip.
pub const VISOR: [P; 8] = [
    [0.000, -0.429],
    [0.202, -0.312],
    [0.396, -0.212],
    [0.727, -0.102],
    [0.417, -0.519],
    [0.233, -0.682],
    [0.069, -0.807],
    [0.000, -0.850],
];
/// The right ear's cyan triangle.
pub const EAR: [P; 3] = [[0.641, 0.672], [0.338, 0.245], [0.772, 0.125]];
/// The orange seam (not mirrored).
pub const SEAM: [P; 4] = [[0.07, 0.307], [0.07, 0.18], [-0.18, -0.07], [-0.18, -0.335]];
/// Where the voice leaves the head.
pub const MOUTH: P = [0.0, -0.62];
/// The textures' side, and the half-width of the frame they cover.
pub const SIDE: usize = 384;
pub const SPAN: f32 = 1.25;
/// The floats a root holds.
pub const ROOT_FLOATS: usize = 16;

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: P, b: P) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: P) -> f32 {
    dot(a, a).sqrt()
}
fn norm(a: P) -> P {
    let l = len(a).max(1e-6);
    [a[0] / l, a[1] / l]
}
fn mix2(a: P, b: P, t: f32) -> P {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn seg_d(p: P, a: P, b: P) -> f32 {
    let (pa, ba) = (sub(p, a), sub(b, a));
    let h = (dot(pa, ba) / dot(ba, ba).max(1e-9)).clamp(0.0, 1.0);
    len([pa[0] - ba[0] * h, pa[1] - ba[1] * h])
}

fn crosses(q: P, a: P, b: P) -> bool {
    (a[1] > q[1]) != (b[1] > q[1]) && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
}

/// A signed distance (negative inside) to the shape whose edges are given; closed says the last point joins the
/// first, otherwise the shape is closed by the axis x = 0 (and q.x is 0 or more).
fn shape(q: P, points: &[P], closed: bool) -> f32 {
    let n = points.len();
    let edges = if closed { n } else { n - 1 };
    let mut d = f32::MAX;
    let mut inside = false;
    for i in 0..edges {
        let (a, b) = (points[i], points[(i + 1) % n]);
        d = d.min(seg_d(q, a, b));
        inside ^= crosses(q, a, b);
    }
    if inside {
        -d
    } else {
        d
    }
}

/// The head's signed distance.
pub fn head(p: P) -> f32 {
    shape([p[0].abs(), p[1]], &OUTLINE, false)
}
pub fn visor(p: P) -> f32 {
    shape([p[0].abs(), p[1]], &VISOR, false)
}
pub fn ear(p: P) -> f32 {
    shape([p[0].abs(), p[1]], &EAR, true)
}
/// The distance to the seam's line.
pub fn seam(p: P) -> f32 {
    SEAM.windows(2)
        .map(|w| seg_d(p, w[0], w[1]))
        .fold(f32::MAX, f32::min)
}

fn gauss(p: P, c: P, r: P) -> f32 {
    let q = [(p[0] - c[0]) / r[0], (p[1] - c[1]) / r[1]];
    (-dot(q, q)).exp()
}

/// The relief: 0 outside, a bevelled dome with a snout, a brow and hollow ears inside.
pub fn height(p: P) -> f32 {
    let d = head(p);
    if d >= 0.0 {
        return 0.0;
    }
    let bevel = smooth(0.0, 0.24, -d);
    let dome = 0.42 + 0.22 * (1.0 - (p[0] * p[0]).min(1.0));
    let snout = 0.62 * gauss(p, [0.0, -0.58], [0.30, 0.34]);
    let brow = 0.12 * gauss(p, [0.0, 0.10], [0.55, 0.16]);
    let hollow = 0.22 * smooth(0.0, 0.08, -ear(p));
    (bevel * (dome + snout + brow) - hollow * bevel).max(0.0)
}

fn mask(d: f32) -> f32 {
    smooth(0.012, -0.012, d)
}

/// The tone the mark gives a place: the visor brightest, the ears, then the face; 0 outside.
pub fn tone(p: P) -> f32 {
    mask(head(p)) * (0.30 + 0.70 * mask(visor(p)) + 0.48 * mask(ear(p))).min(1.0)
}

fn head_normal(p: P) -> P {
    let e = 0.006;
    norm([
        head([p[0] + e, p[1]]) - head([p[0] - e, p[1]]),
        head([p[0], p[1] + e]) - head([p[0], p[1] - e]),
    ])
}

/// The coat's lay: up and out from the chin, to the tip inside an ear, a little along the rim near the outline.
pub fn groom(p: P) -> P {
    let mut g = norm(sub(p, [0.0, -1.04]));
    let side = if p[0] < 0.0 { -1.0 } else { 1.0 };
    let tip = [side * 0.667, 0.891];
    let near = smooth(0.02, 0.2, len(sub(tip, p)));
    g = norm(mix2(g, norm(sub(tip, p)), 0.85 * mask(ear(p)) * near));
    let n = head_normal(p);
    let mut t = [-n[1], n[0]];
    if dot(t, g) < 0.0 {
        t = [-t[0], -t[1]];
    }
    norm(mix2(g, t, 0.35 * (-(head(p).abs()) * 9.0).exp()))
}

/// How much a place on the relief faces the key light, 0.3..1.
fn facing(p: P) -> f32 {
    let h = 0.008;
    let dx = (height([p[0] + h, p[1]]) - height([p[0] - h, p[1]])) / (2.0 * h) * 0.9;
    let dy = (height([p[0], p[1] + h]) - height([p[0], p[1] - h])) / (2.0 * h) * 0.9;
    let l = (dx * dx + dy * dy + 1.0).sqrt();
    let key = [-0.42f32, 0.62, 0.66];
    let k = (key[0] * key[0] + key[1] * key[1] + key[2] * key[2]).sqrt();
    let lit = (-dx * key[0] - dy * key[1] + key[2]) / (l * k);
    0.30 + 0.70 * (lit * 1.5 + 0.25).clamp(0.0, 1.0)
}

/// IEEE 754 binary16 from an f32 (round to nearest).
pub fn half(v: f32) -> u16 {
    let b = v.to_bits();
    let s = (b >> 16) & 0x8000;
    let e = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let m = b & 0x7f_ffff;
    if e <= 0 {
        if e < -10 {
            return s as u16;
        }
        let m = (m | 0x80_0000) >> (1 - e);
        return (s | ((m + 0x1000) >> 13)) as u16;
    }
    if e >= 31 {
        return (s | 0x7c00) as u16;
    }
    (s | (((e as u32) << 10) + ((m + 0x1000) >> 13))) as u16
}

/// The two textures' bytes (RGBA half floats, row 0 the top, [SIDE] square over +-[SPAN]): (signed distance, relief,
/// 0, 0) and (ear, visor, seam distance, tone).
pub fn textures() -> [Vec<u8>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    let mut put = |k: usize, v: [f32; 4]| {
        for c in v {
            out[k].extend_from_slice(&half(c).to_le_bytes());
        }
    };
    for y in 0..SIDE {
        for x in 0..SIDE {
            let p = [
                ((x as f32 + 0.5) / SIDE as f32 - 0.5) * 2.0 * SPAN,
                (0.5 - (y as f32 + 0.5) / SIDE as f32) * 2.0 * SPAN,
            ];
            put(0, [head(p), height(p), 0.0, 0.0]);
            put(1, [mask(ear(p)), mask(visor(p)), seam(p), tone(p)]);
        }
    }
    out
}

/// A hash of an integer and a salt, 0..1 (PCG's output step).
fn hash(n: u32, salt: u32) -> f32 {
    let mut x = n
        .wrapping_mul(747_796_405)
        .wrapping_add(salt.wrapping_mul(2_891_336_453).wrapping_add(1));
    x = ((x >> ((x >> 28) + 4)) ^ x).wrapping_mul(277_803_737);
    x = (x >> 22) ^ x;
    x as f32 / u32::MAX as f32
}

/// The first count roots of the coat, [ROOT_FLOATS] floats each: the place, the lay, (ear, visor, seam, rim),
/// (facing, two hashes, guard hair) and (the pull to its lock, the distance to the mouth, a phase). They follow a
/// low-discrepancy sequence, so any shorter run of them covers the head as evenly (a cheaper rung draws the first).
pub fn roots(count: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(count * ROOT_FLOATS);
    let mut i = 0u32;
    while out.len() < count * ROOT_FLOATS && i < 4_000_000 {
        i += 1;
        let f = f64::from(i);
        let p = [
            (((0.754_877_666_2 * f + 0.5).fract() - 0.5) * 1.96) as f32,
            (((0.569_840_291_0 * f + 0.5).fract() - 0.5) * 1.98 - 0.04) as f32,
        ];
        let d = head(p);
        if d > -0.006 {
            continue;
        }
        let g = groom(p);
        let cell = [(p[0] * 22.0).floor(), (p[1] * 22.0).floor()];
        let key = (cell[0] as i32 as u32).wrapping_mul(7919) ^ (cell[1] as i32 as u32);
        let lock = [
            (cell[0] + 0.5 + (hash(key, 1) - 0.5) * 0.7) / 22.0 - p[0],
            (cell[1] + 0.5 + (hash(key, 2) - 0.5) * 0.7) / 22.0 - p[1],
        ];
        let to_mouth = [p[0] - MOUTH[0], (p[1] - MOUTH[1]) * 0.92];
        out.extend_from_slice(&[
            p[0],
            p[1],
            g[0],
            g[1],
            mask(ear(p)),
            mask(visor(p)),
            1.0 - smooth(0.012, 0.022, seam(p)),
            (-(d.abs()) * 9.0).exp(),
            facing(p),
            hash(i, 3),
            hash(i, 4),
            f32::from(u8::from(hash(i, 5) > 0.89)),
            lock[0],
            lock[1],
            len(to_mouth),
            hash(i, 6),
        ]);
    }
    out
}

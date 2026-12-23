//! The relief material: an outline inflated into a plush relief and lit through a small matcap, after
//! Libraries.dev bot-avatars (MIT, Copyright (c) 2026 Jakub Antalik; `LICENSE-bot-avatars` beside this crate):
//! `src/plastic.ts`'s `buildForm` (its distance transform, its binomial blur, its torsion pillow solved by a cascaded
//! Poisson sweep, its normals with the silhouette turned to graze, its horizon occlusion) and the idea of its 64 x 64
//! matcap, ported to Rust; the matcap's material is re-derived (a Lambert wrap, a Blinn highlight, a rim, and Opal's
//! angle-dependent sheen, the spectrum).
//!
//! Once per outline (and size) the outline's coverage ([`coverage`]) becomes a [`HeightField`]: a signed distance, a pillow
//! height field (the torsion function of the outline, so a lobe is a dome, a thin ray a round tube, and two lobes meet
//! in a soft valley with no crease), its normals and a baked occlusion. Per frame only the [`Matcap`] is lit again
//! (64 x 64 cells, one colour per normal) when the light moves, and each texel is a bilinear read of it
//! ([`shade`]): a turning light costs 4,096 cells and one lookup a texel.
//!
//! Coordinates: design units, the outline's box [0, 100] in both axes with [`PAD`] around it; a grid of `n` texels
//! covers [-PAD, 100 + PAD]; y runs down (a normal's y is positive pointing down the screen). Numbers only: no window,
//! no GPU.

/// The grid covers design units [-PAD, 100 + PAD].
pub const PAD: f32 = 3.0;
pub const SPAN: f32 = 100.0 + 2.0 * PAD;
/// The matcap's side, in cells.
pub const MATCAP: usize = 64;
/// The light's height off the screen plane (upstream's 48 degrees).
pub const ELEVATION: f32 = 48.0 * std::f32::consts::PI / 180.0;
const INF: f64 = 1e12;
/// Subsamples a texel side when an outline is rasterised.
const SUB: usize = 4;

/// The coverage (0 to 255) of the union of closed `polygons` (each even-odd within itself) on an `n` x `n` grid over
/// [-PAD, 100 + PAD], at 4 x 4 samples a texel.
pub fn coverage(polygons: &[&[[f32; 2]]], n: usize) -> Vec<u8> {
    let unit = SPAN / n as f32;
    let columns = n * SUB;
    let mut out = vec![0u8; n * n];
    let mut row = vec![false; columns];
    let mut counts = vec![0u16; n];
    let mut xs: Vec<f32> = Vec::new();
    for y in 0..n {
        counts.fill(0);
        for sy in 0..SUB {
            let py = -PAD + (y as f32 + (sy as f32 + 0.5) / SUB as f32) * unit;
            row.fill(false);
            for poly in polygons {
                xs.clear();
                for i in 0..poly.len() {
                    let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                    if (a[1] > py) != (b[1] > py) {
                        xs.push(a[0] + (py - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                }
                xs.sort_by(f32::total_cmp);
                for span in xs.as_chunks::<2>().0 {
                    let k = |x: f32| ((x + PAD) / unit * SUB as f32 - 0.5).ceil().max(0.0) as usize;
                    for cell in row
                        .iter_mut()
                        .take(k(span[1]).min(columns))
                        .skip(k(span[0]))
                    {
                        *cell = true;
                    }
                }
            }
            for (k, _) in row.iter().enumerate().filter(|(_, on)| **on) {
                counts[k / SUB] += 1;
            }
        }
        for x in 0..n {
            out[y * n + x] = (u32::from(counts[x]) * 255 / (SUB * SUB) as u32) as u8;
        }
    }
    out
}

/// Felzenszwalb and Huttenlocher's 1-D squared distance transform; `s` gets the nearest site's index.
fn edt1d(f: &[f64], d: &mut [f64], s: &mut [usize], v: &mut [usize], z: &mut [f64]) {
    let n = f.len();
    let mut k = 0usize;
    v[0] = 0;
    z[0] = -1e30;
    z[1] = 1e30;
    for q in 1..n {
        // z[0] is -1e30, below any intersection, so the walk back always stops by k = 0.
        let x = loop {
            let vk = v[k];
            let x = (f[q] + (q * q) as f64 - f[vk] - (vk * vk) as f64) / (2.0 * (q - vk) as f64);
            if x > z[k] || k == 0 {
                break x;
            }
            k -= 1;
        };
        k += 1;
        v[k] = q;
        z[k] = x;
        z[k + 1] = 1e30;
    }
    k = 0;
    for q in 0..n {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let dq = q as f64 - v[k] as f64;
        d[q] = dq * dq + f[v[k]];
        s[q] = v[k];
    }
}

/// The squared distance (texels) from every texel to the nearest texel whose mask is `site`, and that texel's index.
fn edt2d(mask: &[u8], site: u8, n: usize) -> (Vec<f64>, Vec<usize>) {
    let (mut f, mut d) = (vec![0.0; n], vec![0.0; n]);
    let (mut s, mut v, mut z) = (vec![0usize; n], vec![0usize; n], vec![0.0; n + 1]);
    let mut g = vec![0.0; n * n];
    let mut row = vec![0usize; n * n];
    for x in 0..n {
        for y in 0..n {
            f[y] = if mask[y * n + x] == site { 0.0 } else { INF };
        }
        edt1d(&f, &mut d, &mut s, &mut v, &mut z);
        for y in 0..n {
            g[y * n + x] = d[y];
            row[y * n + x] = s[y];
        }
    }
    let mut out = vec![0.0; n * n];
    let mut near = vec![0usize; n * n];
    for y in 0..n {
        let o = y * n;
        f.copy_from_slice(&g[o..o + n]);
        edt1d(&f, &mut d, &mut s, &mut v, &mut z);
        for x in 0..n {
            out[o + x] = d[x];
            near[o + x] = row[o + s[x]] * n + s[x];
        }
    }
    (out, near)
}

/// The separable binomial blur [1 4 6 4 1] / 16, edges clamped.
fn blur5(a: &mut [f32], n: usize) {
    let mut tmp = vec![0.0; n * n];
    let at = |i: isize| i.clamp(0, n as isize - 1) as usize;
    for y in 0..n {
        let o = y * n;
        for x in 0..n {
            let xi = x as isize;
            tmp[o + x] = (a[o + at(xi - 2)]
                + 4.0 * a[o + at(xi - 1)]
                + 6.0 * a[o + x]
                + 4.0 * a[o + at(xi + 1)]
                + a[o + at(xi + 2)])
                * 0.0625;
        }
    }
    for x in 0..n {
        for y in 0..n {
            let yi = y as isize;
            a[y * n + x] = (tmp[at(yi - 2) * n + x]
                + 4.0 * tmp[at(yi - 1) * n + x]
                + 6.0 * tmp[y * n + x]
                + 4.0 * tmp[at(yi + 1) * n + x]
                + tmp[at(yi + 2) * n + x])
                * 0.0625;
        }
    }
}

/// The torsion function: Laplacian phi = -1 inside, phi = 0 outside, by Gauss-Seidel with over-relaxation, cascaded from
/// a quarter-size grid so the smooth part converges cheaply and the fine sweeps only settle the boundary.
fn poisson(cov: &[u8], n: usize, unit: f32) -> Vec<f32> {
    struct Level {
        n: usize,
        mask: Vec<bool>,
        phi: Vec<f32>,
    }
    let mut levels: Vec<Level> = Vec::new();
    let (mut ln, mut f) = (n, 1usize);
    loop {
        let mut mask = vec![false; ln * ln];
        for y in 0..ln {
            for x in 0..ln {
                let mut sum = 0u32;
                for j in 0..f {
                    for i in 0..f {
                        sum += u32::from(cov[(y * f + j) * n + x * f + i]);
                    }
                }
                mask[y * ln + x] = sum >= 128 * (f * f) as u32;
            }
        }
        levels.push(Level {
            n: ln,
            mask,
            phi: vec![0.0; ln * ln],
        });
        if f == 4 || ln % 2 != 0 {
            break;
        }
        ln /= 2;
        f *= 2;
    }
    let sweep = |level: &mut Level, s: f32, iters: usize, omega: f32| {
        let (ln, s2) = (level.n, s * s);
        for _ in 0..iters {
            for y in 1..ln.saturating_sub(1) {
                for x in 1..ln - 1 {
                    let i = y * ln + x;
                    if !level.mask[i] {
                        continue;
                    }
                    let p = &level.phi;
                    let v = (p[i - 1] + p[i + 1] + p[i - ln] + p[i + ln] + s2) * 0.25;
                    level.phi[i] += omega * (v - level.phi[i]);
                }
            }
        }
    };
    for l in (0..levels.len()).rev() {
        let f = 1usize << l;
        if l + 1 < levels.len() {
            let (fine, coarse) = levels.split_at_mut(l + 1);
            let (level, from) = (&mut fine[l], &coarse[0]);
            let (ln, cn) = (level.n, from.n);
            for y in 0..ln {
                let fy = ((y as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (cn - 1) as f32);
                let (y0, ty) = (fy as usize, fy.fract());
                let y1 = (y0 + 1).min(cn - 1);
                for x in 0..ln {
                    let i = y * ln + x;
                    if !level.mask[i] {
                        continue;
                    }
                    let fx = ((x as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (cn - 1) as f32);
                    let (x0, tx) = (fx as usize, fx.fract());
                    let x1 = (x0 + 1).min(cn - 1);
                    let c = &from.phi;
                    level.phi[i] = (c[y0 * cn + x0] * (1.0 - tx) + c[y0 * cn + x1] * tx)
                        * (1.0 - ty)
                        + (c[y1 * cn + x0] * (1.0 - tx) + c[y1 * cn + x1] * tx) * ty;
                }
            }
        }
        let level = &mut levels[l];
        let omega = (2.0 / (1.0 + (std::f32::consts::PI / level.n as f32).sin()) - 0.05).min(1.9);
        let s = unit * f as f32;
        let iters = match l {
            2 => 100,
            1 => 30,
            _ => 16,
        };
        sweep(level, s, 4, 1.0);
        sweep(level, s, iters, omega);
        sweep(level, s, 8, 1.0);
    }
    levels.swap_remove(0).phi
}

/// An outline's pillow: its signed distance (design units, positive inside, the medial crease rounded) and its height
/// (the torsion function's square root, puffed up with `half_depth` and with how wide the shape is inside).
pub fn pillow(cov: &[u8], n: usize, half_depth: f32) -> (Vec<f32>, Vec<f32>) {
    let unit = SPAN / n as f32;
    let mask: Vec<u8> = cov.iter().map(|&c| u8::from(c >= 128)).collect();
    let (d_in, _) = edt2d(&mask, 0, n);
    let (d_out, _) = edt2d(&mask, 1, n);
    let mut sd: Vec<f32> = (0..n * n)
        .map(|i| {
            let a = f32::from(cov[i]) / 255.0;
            unit * if a > 0.0 && a < 1.0 {
                a - 0.5
            } else if mask[i] == 1 {
                d_in[i].sqrt() as f32 - 0.5
            } else {
                0.5 - d_out[i].sqrt() as f32
            }
        })
        .collect();
    blur5(&mut sd, n);
    blur5(&mut sd, n);
    let phi = poisson(cov, n, unit);
    let phi_max = phi.iter().copied().fold(0.0f32, f32::max);
    let r_in = 2.0 * phi_max.sqrt();
    let h_max = (1.5 * half_depth + 0.32 * r_in).min(1.4 * r_in);
    let kh = if phi_max > 0.0 {
        h_max / phi_max.sqrt()
    } else {
        0.0
    };
    let mut height: Vec<f32> = phi
        .iter()
        .map(|&p| if p > 0.0 { kh * p.sqrt() } else { 0.0 })
        .collect();
    blur5(&mut height, n);
    for (h, &c) in height.iter_mut().zip(cov) {
        if c == 0 && *h < 1e-3 {
            *h = 0.0;
        }
    }
    (sd, height)
}

/// One outline's form, built once: coverage, distance, height, normals and occlusion, a texel each.
#[derive(Clone, Debug, PartialEq)]
pub struct HeightField {
    pub n: usize,
    /// Coverage, 0 to 1.
    pub cover: Vec<f32>,
    /// Signed distance to the outline, design units, positive inside.
    pub sd: Vec<f32>,
    /// The pillow's height, design units.
    pub height: Vec<f32>,
    /// The surface's unit normal (x right, y down, z toward the viewer).
    pub normal: Vec<[f32; 3]>,
    /// Ambient occlusion, 1 open sky to 0 shut.
    pub ao: Vec<f32>,
}

const DX: [isize; 8] = [1, 1, 0, -1, -1, -1, 0, 1];
const DY: [isize; 8] = [0, 1, 1, 1, 0, -1, -1, -1];
const DL: [f32; 8] = [
    1.0,
    std::f32::consts::SQRT_2,
    1.0,
    std::f32::consts::SQRT_2,
    1.0,
    std::f32::consts::SQRT_2,
    1.0,
    std::f32::consts::SQRT_2,
];

impl HeightField {
    /// The form of one outline from its coverage (`n` x `n`, [`coverage`]'s grid), puffed up by `half_depth`.
    pub fn build(cov: &[u8], n: usize, half_depth: f32) -> HeightField {
        let (sd, height) = pillow(cov, n, half_depth);
        HeightField::from_height(cov, sd, height, n)
    }

    /// The form over a height field a caller composed (a pillow with raised and hollowed parts): normals, the
    /// silhouette turned to graze, horizon occlusion. Outside texels near the edge borrow their nearest inside texel's
    /// normal, so a scaled drawing never bleeds a dark rim.
    pub fn from_height(cov: &[u8], sd: Vec<f32>, height: Vec<f32>, n: usize) -> HeightField {
        let unit = SPAN / n as f32;
        let mask: Vec<u8> = cov.iter().map(|&c| u8::from(c >= 128)).collect();
        let (d_out, near_in) = edt2d(&mask, 1, n);
        let steps: &[isize] = if n <= 64 {
            &[1, 2, 3, 5, 8]
        } else if n <= 96 {
            &[1, 2, 4, 7, 11]
        } else {
            &[1, 2, 4, 7, 11, 15]
        };
        let last = n as isize - 1;
        let h = &height;
        let mut normal = vec![[0.0, 0.0, 1.0]; n * n];
        let mut ao = vec![1.0; n * n];
        for y in 0..n {
            for x in 0..n {
                let i = y * n + x;
                let src = if mask[i] == 1 {
                    i
                } else if d_out[i] <= 64.0 {
                    near_in[i]
                } else {
                    continue;
                };
                let (sx, sy) = ((src % n) as isize, (src / n) as isize);
                let idx = |x: isize, y: isize| {
                    (y.clamp(0, last) * n as isize + x.clamp(0, last)) as usize
                };
                let (xl, xr, yu, yd) = (
                    idx(sx - 1, sy),
                    idx(sx + 1, sy),
                    idx(sx, sy - 1),
                    idx(sx, sy + 1),
                );
                let mut nv = [
                    -(h[xr] - h[xl]) / (2.0 * unit),
                    -(h[yd] - h[yu]) / (2.0 * unit),
                    1.0,
                ];
                normalize(&mut nv);
                let depth = sd[src].max(0.0);
                if depth < 2.0 {
                    // toward the in-plane outward direction, so the silhouette grazes
                    let (mut gx, mut gy) = (sd[xr] - sd[xl], sd[yd] - sd[yu]);
                    let gl = gx.hypot(gy);
                    let gl = if gl > 0.0 { gl } else { 1.0 };
                    gx /= gl;
                    gy /= gl;
                    let w = 0.7 * (1.0 - depth / 2.0);
                    nv = [
                        nv[0] + w * (-gx - nv[0]),
                        nv[1] + w * (-gy - nv[1]),
                        nv[2] * (1.0 - w),
                    ];
                    normalize(&mut nv);
                }
                normal[i] = nv;
                let h0 = h[src];
                let mut occ = 0.0;
                for d in 0..8 {
                    let mut m: f32 = 0.0;
                    for &r in steps {
                        let q = idx(sx + DX[d] * r, sy + DY[d] * r);
                        m = m.max((h[q] - h0) / (r as f32 * unit * DL[d]));
                    }
                    occ += m / (1.0 + m * m).sqrt();
                }
                let e = 1.0 - (depth / 3.0).min(1.0);
                ao[i] = (1.0 - 0.9 * occ / 8.0).max(0.0).powf(1.5) * (1.0 - 0.2 * e * e);
            }
        }
        HeightField {
            n,
            cover: cov.iter().map(|&c| f32::from(c) / 255.0).collect(),
            sd,
            height,
            normal,
            ao,
        }
    }
}

fn normalize(v: &mut [f32; 3]) {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 0.0 {
        v.iter_mut().for_each(|c| *c /= l);
    }
}

/// Where the light comes from: `azimuth` round the screen (radians; 0 from the right, a quarter turn from the top) and
/// `elevation` off the screen plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    pub azimuth: f32,
    pub elevation: f32,
}

impl Default for Light {
    /// From the upper left, 48 degrees up (upstream's elevation).
    fn default() -> Light {
        Light {
            azimuth: 0.75 * std::f32::consts::PI,
            elevation: ELEVATION,
        }
    }
}

impl Light {
    /// The unit vector toward the light (x right, y down, z toward the viewer).
    pub fn direction(&self) -> [f32; 3] {
        let (c, s) = (self.elevation.cos(), self.elevation.sin());
        [self.azimuth.cos() * c, -self.azimuth.sin() * c, s]
    }

    /// The light turned `by` radians round the screen.
    pub fn turned(&self, by: f32) -> Light {
        Light {
            azimuth: self.azimuth + by,
            ..*self
        }
    }
}

/// How a surface takes the light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// Light every side gets.
    pub ambient: f32,
    /// How far the lit side wraps round the terminator (soft plush), 0 to 1.
    pub wrap: f32,
    /// The highlight's strength and tightness.
    pub spec: f32,
    pub shine: f32,
    /// A light rim where the surface turns away.
    pub rim: f32,
    /// Opal's sheen: colour that changes with the angle, this strong.
    pub opal: f32,
}

impl Material {
    /// A glossy toy plastic.
    pub const PLASTIC: Material = Material {
        ambient: 0.3,
        wrap: 0.3,
        spec: 0.5,
        shine: 40.0,
        rim: 0.12,
        opal: 0.0,
    };
    /// The same, under Opal's angle-dependent sheen (the spectrum).
    pub const OPAL: Material = Material {
        ambient: 0.28,
        wrap: 0.3,
        spec: 0.45,
        shine: 36.0,
        rim: 0.08,
        opal: 0.75,
    };
}

/// One matcap cell: what a texel facing this way gets.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    /// Multiplies the base colour.
    pub diffuse: f32,
    /// Added white (the highlight and the rim).
    pub spec: f32,
    /// Added colour, linear (Opal's sheen; black for plastic).
    pub sheen: [f32; 3],
}

/// Opal's spectrum round the turn (voice-ring's aura SPECTRUM: gold, coral, pink, violet, blue, azure, lilac, rose),
/// sRGB.
const OPAL: [[u8; 3]; 8] = [
    [255, 150, 90],
    [255, 110, 120],
    [255, 80, 170],
    [190, 80, 255],
    [90, 92, 255],
    [60, 132, 255],
    [170, 90, 255],
    [240, 104, 165],
];

/// The sRGB transfer, decoded.
pub fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// The sRGB transfer, encoded.
pub fn to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Opal's spectrum at `t` (one turn round it per unit), linear.
pub fn opal_at(t: f32) -> [f32; 3] {
    let x = t.rem_euclid(1.0) * OPAL.len() as f32;
    let (i, m) = (x as usize % OPAL.len(), x.fract());
    let m = m * m * (3.0 - 2.0 * m);
    let (a, b) = (OPAL[i], OPAL[(i + 1) % OPAL.len()]);
    [0, 1, 2]
        .map(|k| to_linear((f32::from(a[k]) + (f32::from(b[k]) - f32::from(a[k])) * m) / 255.0))
}

/// A lit sphere: one cell per normal, `MATCAP` x `MATCAP` over (nx, ny) in [-1, 1].
#[derive(Clone, Debug, PartialEq)]
pub struct Matcap {
    pub cells: Vec<Cell>,
}

/// What one normal's (x, y) gets from `material` under `light` (the view straight on): the matcap's lighting for a
/// single direction, so a host lighting a handful of facets (`glass_slab`'s bevel) needs no 64 x 64 table. A normal
/// past the unit disc is put on its rim.
pub fn cell(material: &Material, light: Light, nx: f32, ny: f32) -> Cell {
    let l = light.direction();
    let mut hv = [l[0], l[1], l[2] + 1.0];
    normalize(&mut hv);
    let (nx, ny) = on_disc(nx, ny);
    let (spec, lambert, grazing) = gloss(material, l, hv, nx, ny);
    let sheen = if material.opal > 0.0 {
        let fresnel = 0.12 + 0.88 * grazing.powi(2);
        let turn = ny.atan2(nx) / std::f32::consts::TAU;
        let c = opal_at(0.1 + 0.55 * grazing + 0.35 * turn - light.azimuth / std::f32::consts::TAU);
        c.map(|v| v * fresnel * material.opal)
    } else {
        [0.0; 3]
    };
    Cell {
        diffuse: material.ambient + (1.0 - material.ambient) * lambert,
        spec,
        sheen,
    }
}

/// A normal's (x, y) past the unit disc, put on its rim.
pub(crate) fn on_disc(nx: f32, ny: f32) -> (f32, f32) {
    let r2 = nx * nx + ny * ny;
    if r2 > 1.0 {
        let r = r2.sqrt();
        (nx / r, ny / r)
    } else {
        (nx, ny)
    }
}

/// The colourless part of [`cell`] for a normal's (x, y) on the disc: the highlight with the rim, the wrapped Lambert
/// share, and how far the normal turns from the eye (0 facing it, 1 at the silhouette). `l` points to the light, `hv`
/// half way between it and the eye; both unit.
pub(crate) fn gloss(
    material: &Material,
    l: [f32; 3],
    hv: [f32; 3],
    nx: f32,
    ny: f32,
) -> (f32, f32, f32) {
    let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
    let ndl = nx * l[0] + ny * l[1] + nz * l[2];
    let lambert = ((ndl + material.wrap) / (1.0 + material.wrap)).max(0.0);
    let ndh = (nx * hv[0] + ny * hv[1] + nz * hv[2]).max(0.0);
    let grazing = 1.0 - nz;
    let spec = material.spec * ndh.powf(material.shine)
        + material.rim * grazing.powi(3) * (0.5 + 0.5 * lambert);
    (spec, lambert, grazing)
}

impl Matcap {
    /// The matcap of `material` under `light` (the view is straight on).
    pub fn new(material: &Material, light: Light) -> Matcap {
        let cells = (0..MATCAP * MATCAP)
            .map(|k| {
                let (i, j) = (k % MATCAP, k / MATCAP);
                let nx = (i as f32 + 0.5) / MATCAP as f32 * 2.0 - 1.0;
                let ny = (j as f32 + 0.5) / MATCAP as f32 * 2.0 - 1.0;
                cell(material, light, nx, ny)
            })
            .collect();
        Matcap { cells }
    }

    /// The cell for a normal's (x, y), bilinear between the four nearest.
    pub fn at(&self, nx: f32, ny: f32) -> Cell {
        let m = MATCAP as f32;
        let fx = ((nx * 0.5 + 0.5) * m - 0.5).clamp(0.0, m - 1.0);
        let fy = ((ny * 0.5 + 0.5) * m - 0.5).clamp(0.0, m - 1.0);
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(MATCAP - 1), (y0 + 1).min(MATCAP - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let c = |x: usize, y: usize| self.cells[y * MATCAP + x];
        let w = [
            (c(x0, y0), (1.0 - tx) * (1.0 - ty)),
            (c(x1, y0), tx * (1.0 - ty)),
            (c(x0, y1), (1.0 - tx) * ty),
            (c(x1, y1), tx * ty),
        ];
        let mut out = Cell::default();
        for (cell, k) in w {
            out.diffuse += cell.diffuse * k;
            out.spec += cell.spec * k;
            for (o, s) in out.sheen.iter_mut().zip(cell.sheen) {
                *o += s * k;
            }
        }
        out
    }
}

/// The form drawn through the matcap: `base` gives each texel's colour (sRGB, 0 to 1, by texel index); the result is
/// `n` x `n` BGRA bytes, premultiplied (a GPUI picture's order), transparent outside the outline.
pub fn shade(form: &HeightField, matcap: &Matcap, base: impl Fn(usize) -> [f32; 3]) -> Vec<u8> {
    let mut out = vec![0u8; form.n * form.n * 4];
    for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let a = form.cover[i];
        if a <= 0.0 {
            continue;
        }
        let [nx, ny, _] = form.normal[i];
        let cell = matcap.at(nx, ny);
        let ao = form.ao[i];
        let rgb = base(i).map(to_linear);
        let lit = [0, 1, 2].map(|k| {
            let v = rgb[k] * cell.diffuse * ao + cell.spec * (0.4 + 0.6 * ao) + cell.sheen[k] * ao;
            to_srgb(v) * a
        });
        let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        px.copy_from_slice(&[byte(lit[2]), byte(lit[1]), byte(lit[0]), byte(a)]);
    }
    out
}

#[cfg(test)]
#[path = "relief_tests.rs"]
mod tests;

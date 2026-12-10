//! The generating field: img-fx's colour field on the CPU, one evaluation per mosaic cell.
//!
//! A port of img-fx's fragment shader (src/engine/shaders.ts, lifted from its author's image.html): the simplex noise
//! and its fbm, the five-stop Gaussian palette, the soft blend of five slots, the warp, the blob, the 26 effect
//! branches of computeEffect, the optional five-tap blur and the highlight wave. img-fx draws its mosaic in two passes
//! (the effect once per cell into a grid-sized target, then the cell mask per pixel), so the expensive half was always
//! per cell: here that half runs on the CPU and the cheap half is a few quads a cell ([`super::frame`]). The arithmetic
//! is GLSL's, in f32, with GL's coordinates (uv's origin at the bottom left).
//!
//! Ported from img-fx (MIT, Copyright (c) 2026 Jakub Antalik); the notice is LICENSE-img-fx beside this crate.

use super::{Effect, Params, Rgb};
use vulpine_gpui_motion::easing::smoothstep;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct V2 {
    x: f32,
    y: f32,
}

fn v2(x: f32, y: f32) -> V2 {
    V2 { x, y }
}

impl std::ops::Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 {
        v2(self.x + o.x, self.y + o.y)
    }
}

impl std::ops::Sub for V2 {
    type Output = V2;
    fn sub(self, o: V2) -> V2 {
        v2(self.x - o.x, self.y - o.y)
    }
}

impl std::ops::Mul<f32> for V2 {
    type Output = V2;
    fn mul(self, k: f32) -> V2 {
        v2(self.x * k, self.y * k)
    }
}

impl std::ops::Add<f32> for V2 {
    type Output = V2;
    fn add(self, k: f32) -> V2 {
        v2(self.x + k, self.y + k)
    }
}

impl std::ops::Sub<f32> for V2 {
    type Output = V2;
    fn sub(self, k: f32) -> V2 {
        v2(self.x - k, self.y - k)
    }
}

impl V2 {
    fn dot(self, o: V2) -> f32 {
        self.x * o.x + self.y * o.y
    }

    fn length(self) -> f32 {
        self.dot(self).sqrt()
    }
}

fn fract(x: f32) -> f32 {
    x - x.floor()
}

fn mod289(x: f32) -> f32 {
    x - (x * (1.0 / 289.0)).floor() * 289.0
}

fn permute(x: f32) -> f32 {
    mod289((x * 34.0 + 1.0) * x)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// GLSL's pow for a base that rounding may take a hair under 0.
fn pow0(x: f32, e: f32) -> f32 {
    x.max(0.0).powf(e)
}

/// Ashima's 2D simplex noise (the shader's `snoise`), in about -1..1.
fn snoise(v: V2) -> f32 {
    const C: [f32; 4] = [0.211_324_87, 0.366_025_4, -0.577_350_26, 0.024_390_243];
    let s = (v.x + v.y) * C[1];
    let i = v2((v.x + s).floor(), (v.y + s).floor());
    let t = (i.x + i.y) * C[0];
    let x0 = v2(v.x - i.x + t, v.y - i.y + t);
    let i1 = if x0.x > x0.y {
        v2(1.0, 0.0)
    } else {
        v2(0.0, 1.0)
    };
    // x12 = x0.xyxy + C.xxzz; x12.xy -= i1
    let x12a = v2(x0.x + C[0] - i1.x, x0.y + C[0] - i1.y);
    let x12b = v2(x0.x + C[2], x0.y + C[2]);
    let i = v2(mod289(i.x), mod289(i.y));
    let p = [
        permute(permute(i.y) + i.x),
        permute(permute(i.y + i1.y) + i.x + i1.x),
        permute(permute(i.y + 1.0) + i.x + 1.0),
    ];
    let corners = [x0, x12a, x12b];
    let mut sum = 0.0;
    for n in 0..3 {
        let mut m = (0.5 - corners[n].dot(corners[n])).max(0.0);
        m *= m;
        m *= m;
        let x = 2.0 * fract(p[n] * C[3]) - 1.0;
        let h = x.abs() - 0.5;
        let a0 = x - (x + 0.5).floor();
        m *= 1.792_842_9 - 0.853_734_7 * (a0 * a0 + h * h);
        sum += m * (a0 * corners[n].x + h * corners[n].y);
    }
    130.0 * sum
}

/// The field's inputs for a frame: the preset's parameters and the mosaic's cell counts (Gradient Sweep's flicker
/// cells are the mosaic's).
pub(crate) struct Ctx<'a> {
    pub p: &'a Params,
    pub grid: (f32, f32),
}

impl Ctx<'_> {
    fn fbm(&self, mut p: V2, oct: f32) -> f32 {
        let mut val = 0.0;
        let mut amp = 0.5;
        let n = oct as i32;
        for i in 0..4 {
            if i >= n {
                break;
            }
            val += amp * snoise(p);
            p = p * 2.0;
            amp *= 0.5;
        }
        val
    }

    fn nfbm(&self, p: V2) -> f32 {
        self.fbm(p, 2.0 + self.p.complexity * 2.0)
    }

    fn palette(&self, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        let k = 64.0;
        let a = &self.p.alphas;
        let w = [
            a[0] * (-k * t * t).exp(),
            a[1] * (-k * (t - 0.25) * (t - 0.25)).exp(),
            a[2] * (-k * (t - 0.5) * (t - 0.5)).exp(),
            a[3] * (-k * (t - 0.75) * (t - 0.75)).exp(),
            a[4] * (-k * (t - 1.0) * (t - 1.0)).exp(),
        ];
        let total: f32 = w.iter().sum::<f32>() + 0.0001;
        let c = &self.p.colors;
        let mut out = Rgb::BLACK;
        for n in 0..5 {
            out = out + c[n] * w[n];
        }
        out * (1.0 / total)
    }

    fn soft_blend(&self, a: f32, b: f32, c: f32) -> Rgb {
        let sq = |x: f32| {
            let x = x.clamp(0.0, 1.0);
            x * x
        };
        let (a, b, c) = (sq(a), sq(b), sq(c));
        let d = sq(a * 0.7 + c * 0.3);
        let e = sq(b * 0.5 + c * 0.5);
        let al = &self.p.alphas;
        let w = [a * al[0], b * al[1], c * al[2], d * al[3], e * al[4]];
        let total: f32 = w.iter().sum();
        let floor_w = (0.001 - total).max(0.0);
        let col = &self.p.colors;
        let fallback = (col[0] + col[1] + col[2] + col[3] + col[4]) * 0.2;
        let mut out = fallback * floor_w;
        for n in 0..5 {
            out = out + col[n] * w[n];
        }
        out * (1.0 / (total + floor_w))
    }

    fn warp(&self, p: V2, t: f32) -> V2 {
        let s = self.p.distortion * 2.0;
        v2(
            self.nfbm(p + v2(t * 0.1, 0.0)),
            self.nfbm(p + v2(0.0, t * 0.12) + 5.0),
        ) * s
    }

    fn sweep_ease(&self, x: f32) -> f32 {
        match self.p.sweep_ease {
            1 => x * x * (3.0 - 2.0 * x),
            2 => {
                let p = 1.0 - x;
                1.0 - p * p * p
            }
            3 => {
                if x < 0.5 {
                    4.0 * x * x * x
                } else {
                    1.0 - (-2.0 * x + 2.0).powi(3) * 0.5
                }
            }
            4 => 1.0 - 2f32.powf(-10.0 * x) * (1.0 - x),
            _ => x,
        }
    }

    fn blob(&self, p: V2, center: V2, radius: f32) -> f32 {
        let r = radius * (0.5 + self.p.shape * 0.8);
        let soft = 0.05 + self.p.softness * 0.4;
        smoothstep(r + soft, r - soft * 0.5, (p - center).length())
    }

    /// computeEffect: the effect's colour at `uv` (GL's, origin bottom left) at time `t` (seconds times speed).
    #[allow(clippy::too_many_lines)]
    fn compute(&self, uv: V2, aspect: f32, t: f32) -> Rgb {
        let pr = self.p;
        let (dist, soft, cpx, shp) = (pr.distortion, pr.softness, pr.complexity, pr.shape);
        let int = pr.intensity;
        let mut p = (uv - 0.5) * pr.scale;
        p.x *= aspect;
        p = p + v2(pr.direction.cos(), pr.direction.sin()) * (t * 0.15);
        let nf = |q: V2| self.nfbm(q);
        let sn = snoise;
        match pr.effect {
            Effect::SineDrift => {
                let mut val = (p.x * 3.0 + t).sin() * 0.5 + 0.5;
                val += (p.y * 2.0 + t * 0.7).sin() * 0.3;
                val += ((p.x + p.y) * (1.0 + cpx * 3.0) - t * 0.5).sin() * 0.2;
                let w = self.warp(p, t);
                val += (w.x + w.y) * 0.15;
                self.palette((val * int).clamp(0.0, 1.0))
            }
            Effect::Interference => {
                let freq = 3.0 + cpx * 8.0;
                let mut val = (p.x * freq + t).sin();
                val += (p.y * freq + t * 1.3).sin();
                val += ((p.x + p.y) * freq * 0.7 + t * 0.7).sin();
                val += (p.length() * freq * 0.8 - t * 1.5).sin();
                let w = self.warp(p, t);
                val += (w.x + w.y) * dist;
                let val = val * 0.2 * int + 0.5;
                self.palette(val.clamp(0.0, 1.0))
            }
            Effect::DomainWarp => {
                let q = v2(nf(p + t * 0.3), nf(p + v2(5.2, 1.3) + t * 0.2));
                let val = nf(p + q * (1.0 + dist * 3.0) + t * 0.1);
                let val = val * int * 0.5 + 0.5;
                self.palette(val.clamp(0.0, 1.0))
            }
            Effect::Ripple => {
                let d = p.length();
                let mut val = (d * (3.0 + cpx * 6.0) - t * 2.0).sin() * 0.5 + 0.5;
                val *= (-d * (0.3 + shp)).exp();
                val += (p.y.atan2(p.x) * (1.5 + cpx * 2.0) + t).sin() * 0.15;
                self.palette((val * int).clamp(0.0, 1.0))
            }
            Effect::Marble => {
                let s = 0.5 + shp * 0.6;
                let q = v2(
                    nf(p * s + v2(t * 0.12, t * 0.08)),
                    nf(p * s + v2(t * 0.09, -t * 0.11)),
                );
                let k = 1.0 + dist * 2.0;
                let r = v2(
                    nf(p + q * k + v2(1.7, 9.2) + t * 0.06),
                    nf(p + q * k + v2(8.3, 2.8) - t * 0.08),
                );
                let val = nf(p + r * 2.0);
                let lo = -0.3 - soft * 0.5;
                let hi = 0.5 + soft * 0.5;
                self.palette(smoothstep(lo, hi, val * int))
            }
            Effect::AuroraBands => {
                let n1 = nf(v2(p.x * 0.5 + t * 0.15, p.y * (1.0 + cpx * 1.5)));
                let n2 = nf(v2(p.x * 0.3 - t * 0.1, p.y * (0.8 + cpx) + 3.0));
                let band = (p.y * 3.0 + n1 * (1.0 + dist * 2.0) + t * 0.3).sin() * 0.5 + 0.5;
                let shimmer = (p.y * 4.0 + n2 * 1.5 - t * 0.2).sin() * 0.5 + 0.5;
                let w1 = band * (0.5 + 0.5 * (p.x * 1.5 + t * 0.2 + n1).sin());
                let w2 = shimmer * (0.5 + 0.5 * (p.x - t * 0.15 + n2).cos());
                let w3 = nf(p * 0.5 + t * 0.05) * 0.5 + 0.5;
                self.soft_blend(w1 * int, w2 * int, w3 * 0.6 * int)
            }
            Effect::Blobs => {
                let wp = self.warp(p * 1.2, t);
                let r = 0.15 + shp * 0.2;
                let c1 = v2((t * 0.3).sin() * 0.3, (t * 0.2).cos() * 0.4) + wp * 0.2;
                let c2 = v2((t * 0.25).cos() * 0.4, (t * 0.35).sin() * 0.3 - 0.2) + wp * 0.15;
                let c3 = v2(-(t * 0.2).sin() * 0.3, -(t * 0.3).cos() * 0.35) + wp * 0.18;
                let b1 = self.blob(p, c1, r);
                let b2 = self.blob(p, c2, r * 1.2);
                let b3 = self.blob(p, c3, r);
                let bg = nf(p * 0.5 + t * 0.05) * 0.3 + 0.15;
                self.soft_blend(
                    (b1 + bg * 0.5) * int,
                    (b2 + bg * 0.3) * int,
                    (b3 + bg * 0.4) * int,
                )
            }
            Effect::GaussianGlow => {
                let sz = 0.4 + shp * 0.6;
                let sigma = sz * sz * 2.0;
                let a = [
                    v2(
                        -0.45 + (t * 0.07).sin() * 0.06,
                        0.45 + (t * 0.09).cos() * 0.05,
                    ),
                    v2(
                        0.45 + (t * 0.08).cos() * 0.06,
                        0.45 + (t * 0.06).sin() * 0.05,
                    ),
                    v2((t * 0.05).sin() * 0.1, (t * 0.07).cos() * 0.1),
                    v2(
                        -0.4 + (t * 0.06).cos() * 0.07,
                        -0.3 + (t * 0.08).sin() * 0.06,
                    ),
                    v2(
                        0.4 + (t * 0.07).sin() * 0.06,
                        -0.4 + (t * 0.05).cos() * 0.06,
                    ),
                ];
                let g = a.map(|c| (-(p - c).dot(p - c) / sigma).exp());
                let nudge = if dist > 0.01 {
                    sn(p * (0.5 + cpx) + t * 0.04) * dist * 0.08
                } else {
                    0.0
                };
                self.soft_blend(
                    (g[0] + g[3] + nudge) * int,
                    (g[1] + g[4] + nudge) * int,
                    (g[2] + nudge) * int,
                )
            }
            Effect::Fluid => {
                let s = 0.7 + cpx * 0.5;
                let w1 = v2(nf(p * s + t * 0.1), nf(p * s + v2(3.3, 7.7) + t * 0.08));
                let k = 1.0 + dist;
                let w2 = v2(
                    nf(p * 0.6 + w1 * k + t * 0.06),
                    nf(p * 0.6 + w1 * k + v2(1.7, 4.2) - t * 0.07),
                );
                let f1 = nf(p + w2 * 1.5);
                let f2 = nf(p + w2 * 1.5 + v2(4.1, 2.3));
                let f3 = nf(p + w2 * 1.5 + v2(7.5, 6.1));
                self.soft_blend(
                    (f1 * 0.5 + 0.5) * int,
                    (f2 * 0.5 + 0.5) * int,
                    (f3 * 0.5 + 0.5) * int,
                )
            }
            Effect::Caustics => {
                let sw = v2(
                    (p.y * 2.0 + t * 0.3).sin() * 0.15 + sn(p * 1.5 + t * 0.15) * dist * 0.3,
                    (p.x * 1.8 + t * 0.25).cos() * 0.15
                        + sn(p * 1.5 + v2(5.0, 0.0) + t * 0.12) * dist * 0.3,
                );
                let wp = p + sw;
                let caustic = (sn(wp * (1.5 + cpx * 2.0) + t * 0.2) * 0.5 + 0.5)
                    + (sn(wp * (2.0 + cpx * 2.0) - t * 0.15) * 0.5 + 0.5) * 0.5;
                let caustic = caustic / 1.5;
                let depth = nf(v2(p.x * 0.3, p.y * 0.8) + t * 0.05) * 0.5 + 0.5;
                self.soft_blend(depth * int, (1.0 - depth) * int, caustic * int)
            }
            Effect::Ribbons => {
                let angle = 0.6 + shp * 1.2;
                let (ca, sa) = (angle.cos(), angle.sin());
                let rp = v2(p.x * ca - p.y * sa, p.x * sa + p.y * ca);
                let n1 = nf(rp * 0.8 + t * 0.12) * (1.0 + dist * 2.0);
                let n2 = nf(rp * 0.6 + v2(3.0, 0.0) + t * 0.1) * (1.0 + dist * 1.5);
                let wave = (rp.x * (2.0 + cpx * 2.0) + n1 + t * 0.3).sin();
                let wave2 = (rp.x * (1.5 + cpx * 1.5) + n2 - t * 0.2).sin();
                let d1 = rp.y - wave * 0.35;
                let d2 = rp.y - 0.15 - wave2 * 0.3;
                let r1 = (-2.0 * d1 * d1).exp() * int;
                let r2 = (-2.0 * d2 * d2).exp() * int;
                let bg = nf(p * 0.4 + t * 0.03) * 0.5 + 0.5;
                self.soft_blend(r1, r2, bg * 0.5 * int)
            }
            Effect::Nebula => {
                let q = v2(
                    nf(p * 0.5 + v2(t * 0.05, 0.0)),
                    nf(p * 0.5 + v2(0.0, t * 0.07)),
                );
                let k = 1.0 + dist * 1.5;
                let r = v2(
                    nf(p * 0.6 + q * k + v2(1.7, 9.2) + t * 0.03),
                    nf(p * 0.6 + q * k + v2(8.3, 2.8) + t * 0.04),
                );
                let f = nf(p + r * 1.5);
                let f2 = nf(p * 0.7 + r + v2(3.0, 7.0));
                self.soft_blend(
                    (f * 0.5 + 0.5) * int,
                    (f2 * 0.5 + 0.5) * int,
                    (nf(p * 0.4 - t * 0.02) * 0.5 + 0.5) * int,
                )
            }
            Effect::Folds => {
                let w = self.warp(p * 0.5, t * 0.7);
                let f1 = (p.x * (1.5 + cpx * 2.0) + w.x * 1.5 + t * 0.2).sin() * 0.5 + 0.5;
                let f2 = (p.y * (1.2 + cpx * 1.5) + w.y * 1.5 - t * 0.15).sin() * 0.5 + 0.5;
                let f3 =
                    ((p.x - p.y) * (0.8 + cpx * 0.8) + (w.x + w.y) + t * 0.1).sin() * 0.5 + 0.5;
                self.soft_blend(f1 * int, f2 * int, f3 * 0.7 * int)
            }
            Effect::Lava => {
                let spread = 0.25 + shp * 0.35;
                let w = self.warp(p, t * 0.5);
                let c1 = v2((t * 0.08).sin() * spread, (t * 0.11).cos() * spread) + w * 0.15;
                let c2 = v2((t * 0.09).cos() * spread * 1.3, (t * 0.07).sin() * spread) + w * 0.12;
                let c3 = v2(-(t * 0.1).sin() * spread, -(t * 0.08).cos() * spread * 1.2) + w * 0.1;
                let falloff = 0.3 + soft * 0.7;
                let d1 = 1.0 - smoothstep(0.0, falloff, (p - c1 + w * (dist * 0.3)).length());
                let d2 = 1.0 - smoothstep(0.0, falloff, (p - c2 + w * (dist * 0.25)).length());
                let d3 = 1.0 - smoothstep(0.0, falloff, (p - c3 + w * (dist * 0.2)).length());
                let detail = nf(p * 2.0 + t * 0.05) * cpx * 0.3;
                self.soft_blend(
                    (d1 + detail) * int,
                    (d2 + detail) * int,
                    (d3 + detail) * int,
                )
            }
            Effect::Vortex => {
                let w = self.warp(p * 0.6, t * 0.6);
                let angle = (p.y + w.y * dist).atan2(p.x + w.x * dist);
                let radius = p.length();
                let f1 = (angle * (2.0 + cpx * 4.0)
                    + radius * (3.0 + cpx * 3.0)
                    + t * 0.4
                    + nf(p + t * 0.1) * dist * 2.0)
                    .sin()
                    * 0.5
                    + 0.5;
                let f2 = (angle * (1.5 + cpx * 2.5) - radius * 2.0 - t * 0.3
                    + nf(p * 0.6 + t * 0.08) * dist * 1.5)
                    .sin()
                    * 0.5
                    + 0.5;
                let bg = nf(p * 0.3 + t * 0.03) * 0.5 + 0.5;
                self.soft_blend(f1 * int, f2 * int, bg * 0.5 * int)
            }
            Effect::Clouds => {
                let drift = v2(t * 0.06, t * 0.03);
                let mut c1 = nf((p + drift) * (0.4 + cpx * 0.5)) * 0.5 + 0.5;
                let mut c2 = nf((p + drift + v2(3.7, 1.2)) * (0.35 + cpx * 0.4)) * 0.5 + 0.5;
                let c3 = nf((p + drift + v2(7.1, 4.5)) * (0.3 + cpx * 0.35)) * 0.5 + 0.5;
                let w = self.warp(p * 0.2, t * 0.4);
                c1 += w.x * dist * 0.3;
                c2 += w.y * dist * 0.25;
                self.soft_blend(c1 * int, c2 * int, c3 * int)
            }
            Effect::Curtains => {
                let w = self.warp(v2(p.x * 0.3, p.y * 0.6), t * 0.5);
                let c1 = (p.x * (1.5 + cpx * 2.0) + w.x * (1.0 + dist * 2.0) + t * 0.15).sin()
                    * 0.5
                    + 0.5;
                let c2 = (p.x * (1.0 + cpx * 1.5) + w.y * (1.0 + dist * 1.5) - t * 0.12 + 2.0)
                    .sin()
                    * 0.5
                    + 0.5;
                let c3 = (p.x * (0.8 + cpx) + (w.x + w.y) * 0.5 * (1.0 + dist) + t * 0.08 + 4.0)
                    .sin()
                    * 0.5
                    + 0.5;
                let fade = nf(v2(p.x * 0.3, p.y * 0.5) + t * 0.03) * 0.5 + 0.5;
                self.soft_blend(
                    c1 * fade * int,
                    c2 * fade * int,
                    c3 * (1.0 - fade * 0.4) * int * 0.7,
                )
            }
            Effect::Smoke => {
                let w = self.warp(p * 0.8, t * 0.6);
                let w2 = self.warp(p * 0.5 + w * 0.4, t * 0.4);
                let r1 =
                    (sn((p + w * (dist * 0.5)) * (1.5 + cpx * 2.0) + t * 0.1) * 0.5 + 0.5) * int;
                let r2 = (sn((p + w2 * (dist * 0.4)) * (1.2 + cpx * 1.5) + t * 0.08 + 3.0) * 0.5
                    + 0.5)
                    * int;
                let r3 = (sn((p + (w + w2) * (dist * 0.3)) * (0.8 + cpx) - t * 0.06 + 7.0) * 0.5
                    + 0.5)
                    * int;
                self.soft_blend(r1, r2, r3)
            }
            Effect::Metaballs => {
                let w = self.warp(p * 0.5, t * 0.5);
                let size = 0.2 + shp * 0.3;
                let (mut t1, mut t2) = (0.0, 0.0);
                for i in 0..5 {
                    let fi = i as f32;
                    let c1 = v2(
                        (t * 0.1 + fi * 2.1).sin() * 0.4,
                        (t * 0.13 + fi * 1.7).cos() * 0.35,
                    ) + w * (dist * 0.15);
                    let c2 = v2(
                        (t * 0.12 + fi * 1.9).cos() * 0.35,
                        (t * 0.09 + fi * 2.3).sin() * 0.4,
                    ) + w * (dist * 0.12);
                    t1 += size * size / ((p - c1).dot(p - c1) + 0.02);
                    t2 += size * size / ((p - c2).dot(p - c2) + 0.02);
                }
                let t1 = (t1 * 0.25).clamp(0.0, 1.0);
                let t2 = (t2 * 0.25).clamp(0.0, 1.0);
                let t3 = nf(p + w * (dist * 0.3) + t * 0.05) * 0.5 + 0.5;
                self.soft_blend(t1 * int, t2 * int, t3 * 0.7 * int)
            }
            Effect::Spiral => {
                let w = self.warp(p * 0.4, t * 0.4);
                let angle = p.y.atan2(p.x);
                let radius = p.length();
                let s1 = (angle * (1.5 + cpx * 2.0)
                    + radius * (3.0 + cpx * 3.0)
                    + t * 0.3
                    + w.x * dist * 1.5)
                    .sin()
                    * 0.5
                    + 0.5;
                let s2 = (angle * (1.2 + cpx * 1.5) - radius * (2.5 + cpx * 2.5) - t * 0.25
                    + w.y * dist * 1.5
                    + 1.5)
                    .sin()
                    * 0.5
                    + 0.5;
                // img-fx adds 3.14 here, not pi
                let s3 = ((angle + 314.0 / 100.0) * (0.8 + cpx)
                    + radius * (2.0 + cpx * 2.0)
                    + t * 0.15
                    + (w.x + w.y) * dist)
                    .sin()
                    * 0.5
                    + 0.5;
                let fade = (-radius * (0.5 - shp * 0.3)).exp();
                self.soft_blend(s1 * fade * int, s2 * fade * int, s3 * fade * 0.7 * int)
            }
            Effect::Relief => {
                let w = self.warp(p * 0.5, t * 0.4);
                let wp = p + w * (0.4 + dist * 0.6);
                let scale = 0.6 + cpx * 0.8;
                let h = nf(wp * scale + t * 0.08);
                let eps = 0.06;
                let hx = nf((wp + v2(eps, 0.0)) * scale + t * 0.08) - h;
                let hy = nf((wp + v2(0.0, eps)) * scale + t * 0.08) - h;
                let n = Rgb::new(-hx * 6.0, -hy * 6.0, 1.0).normalized();
                let light_dir = Rgb::new(0.55, 0.65, 0.8).normalized();
                let light = n.dot(light_dir).max(0.0);
                let spec = light.powf(6.0 + shp * 26.0);
                let diffuse = light * 0.6 + 0.35;
                let fres = (1.0 - n.b.max(0.0)).powi(2);
                let w1 = (diffuse + spec * 0.5) * int;
                let w2 = (h * 0.5 + 0.5 + spec * 0.3 + fres * 0.3) * int;
                let w3 = (spec * 1.4 + fres * 0.5) * int;
                self.soft_blend(w1, w2, w3)
            }
            Effect::Ridges => {
                let w = self.warp(p * 0.4, t * 0.3);
                let angle = 0.2 + shp * 1.3;
                let (ca, sa) = (angle.cos(), angle.sin());
                let rp = v2(p.x * ca - p.y * sa, p.x * sa + p.y * ca);
                let band = (rp.y * (3.0 + cpx * 5.0) + w.x * (1.0 + dist * 2.5) + t * 0.35).sin();
                let ridge = pow0(1.0 - band.abs(), 5.0 + shp * 10.0);
                let band2 =
                    (rp.y * (2.0 + cpx * 3.0) + w.y * (0.8 + dist * 2.0) - t * 0.22 + 1.4).sin();
                let ridge2 = pow0(1.0 - band2.abs(), 3.0 + shp * 8.0);
                let bg = nf(p * 0.45 + t * 0.05) * 0.5 + 0.5;
                let w1 = (ridge * 1.4 + bg * 0.25) * int;
                let w2 = (ridge2 + bg * 0.45) * int;
                let w3 = (ridge * 0.5 + ridge2 * 0.5) * int * 0.8;
                self.soft_blend(w1, w2, w3)
            }
            Effect::ChromiumFlow => {
                let w = self.warp(p * 0.7, t * 0.5);
                let w2 = self.warp(p * 0.4 + w * 0.3, t * 0.3);
                let wp = p + w * (0.4 + dist * 0.6);
                let n1 = sn(wp * (1.4 + cpx * 1.6) + t * 0.14);
                let n2 = sn((wp + w2 * (dist * 0.4)) * (2.0 + cpx * 2.0) + v2(3.0, 7.0) - t * 0.1);
                let ridge1 = pow0(1.0 - n1.abs(), 5.0 + shp * 12.0);
                let ridge2 = pow0(1.0 - n2.abs(), 4.0 + shp * 10.0);
                let base = (n1 + n2) * 0.25 + 0.5;
                let w1 = (base * 0.6 + ridge1 * 1.2) * int;
                let w2c = ((1.0 - base) * 0.6 + ridge2) * int;
                let w3 = (ridge1 * 0.8 + ridge2 * 0.6) * int;
                self.soft_blend(w1, w2c, w3)
            }
            Effect::Streaks => {
                let angle = 0.1 + shp * 1.4;
                let (ca, sa) = (angle.cos(), angle.sin());
                let rp = v2(p.x * ca - p.y * sa, p.x * sa + p.y * ca);
                let stretch = v2(rp.x * (5.0 + cpx * 4.0), rp.y * (0.35 + cpx * 0.3));
                let sw = self.warp(stretch * 0.3, t * 0.3) * dist;
                let n1 = sn(stretch + sw + t * 0.08);
                let n2 = sn(stretch * 1.4 + v2(2.0, 5.0) + sw - t * 0.06);
                let streak = pow0(1.0 - n1.abs(), 6.0 + shp * 12.0);
                let streak2 = pow0(1.0 - n2.abs(), 4.0 + shp * 8.0);
                let bg = nf(p * 0.4 + t * 0.04) * 0.4 + 0.4;
                let w1 = (streak * 1.4 + bg * 0.3) * int;
                let w2 = (streak2 * 0.9 + bg * 0.5) * int;
                let w3 = (streak * 0.7 + streak2 * 0.4) * int * 0.8;
                self.soft_blend(w1, w2, w3)
            }
            Effect::SevenInks => {
                let w1 = self.warp(p * 0.55, t * 0.4);
                let w2 = self.warp(p * 0.7 + w1 * 0.4, t * 0.3);
                let wp = p + (w1 + w2) * (0.4 + dist * 0.7);
                let scale = 0.65 + cpx * 0.7;
                let offs = [
                    (v2(0.0, 0.0), 0.10),
                    (v2(3.7, 5.2), -0.07),
                    (v2(7.1, 2.3), 0.06),
                    (v2(1.8, 8.4), -0.08),
                    (v2(4.9, 1.1), 0.05),
                    (v2(6.3, 7.8), -0.09),
                    (v2(2.4, 4.6), 0.04),
                ];
                let pw = 2.5 + shp * 5.0;
                let intens = 0.5 + int * 0.9;
                let mut total = 0.001;
                let mut out = Rgb::BLACK;
                for (n, (off, rate)) in offs.into_iter().enumerate() {
                    let v = nf(wp * scale + off + t * rate);
                    let a = v.clamp(0.0, 1.0).powf(pw) * pr.alphas[n] * intens;
                    total += a;
                    out = out + pr.colors[n] * a;
                }
                out * (1.0 / total)
            }
            Effect::GradientSweep => {
                let d = (uv.x + (1.0 - uv.y)) * 0.5;
                let w = 0.9 / pr.scale.max(0.25);
                let cyc = t * 0.08;
                let pa = mix(-w, 1.0 + w, self.sweep_ease(fract(cyc)));
                let pb = mix(-w, 1.0 + w, self.sweep_ease(fract(cyc + 0.5)));
                let band = (1.0 - (d - pa).abs() / w)
                    .clamp(0.0, 1.0)
                    .max((1.0 - (d - pb).abs() / w).clamp(0.0, 1.0));
                let mut v = band * int;
                let cell = v2((uv.x * self.grid.0).floor(), (uv.y * self.grid.1).floor());
                let clk = t * 1.6;
                let step0 = clk.floor().rem_euclid(1024.0);
                let step1 = (step0 + 1.0).rem_euclid(1024.0);
                let fz = smoothstep(0.0, 1.0, fract(clk));
                let seed = cell.dot(v2(127.1, 311.7));
                let r1 = fract((seed + step0 * 17.23).sin() * 43_758.547);
                let r2 = fract((seed + step1 * 17.23).sin() * 43_758.547);
                let rnd = mix(r1, r2, fz);
                v += (rnd - 0.5) * pr.flicker * 0.9 * (0.15 + band * 0.85);
                self.palette(v.clamp(0.0, 1.0))
            }
        }
    }

    /// imgfx_effectColor: the effect at `uv`, with img-fx's five-tap blur when the preset blurs.
    pub(crate) fn effect_color(&self, uv: (f32, f32), aspect: f32, t: f32) -> Rgb {
        let uv = v2(uv.0, uv.1);
        if self.p.blur < 0.01 {
            return self.compute(uv, aspect, t);
        }
        let r = self.p.blur * 0.02;
        let mut col = self.compute(uv, aspect, t) * 0.4;
        for off in [v2(r, 0.0), v2(-r, 0.0), v2(0.0, r), v2(0.0, -r)] {
            col = col + self.compute(uv + off, aspect, t) * 0.15;
        }
        col
    }

    /// imgfx_cellHighlight: the highlight wave's weight at a cell centred at `center`.
    pub(crate) fn cell_highlight(&self, center: (f32, f32), aspect: f32, t: f32) -> f32 {
        let p = self.p;
        if p.highlight <= 0.01 && p.hl_scale <= 0.01 {
            return 0.0;
        }
        let mut c = (v2(center.0, center.1) - 0.5) * p.scale;
        c.x *= aspect;
        let mut lw = (c.x * 3.0 + t * 1.5).sin() * 0.5 + 0.5;
        lw *= (c.y * 2.5 - t * 1.1).sin() * 0.5 + 0.5;
        lw += (snoise(c * 2.0 + t * 0.6) * 0.5 + 0.5) * 0.3;
        let f = lw.clamp(0.0, 1.0);
        f * f
    }
}

/// The noise at a point, for the tests.
#[cfg(test)]
pub(crate) fn snoise_at(x: f32, y: f32) -> f32 {
    snoise(v2(x, y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generating::presets::{chromium_flow, Polarity};

    #[test]
    fn the_noise_is_bounded_and_repeatable() {
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        for i in 0..400 {
            let (x, y) = (i as f32 * 0.137 - 20.0, i as f32 * 0.291 - 40.0);
            let n = snoise_at(x, y);
            assert_eq!(n, snoise_at(x, y));
            lo = lo.min(n);
            hi = hi.max(n);
        }
        assert!(
            lo > -1.05 && hi < 1.05,
            "simplex noise stays in -1..1: {lo}..{hi}"
        );
        assert!(hi - lo > 1.0, "and spans it: {lo}..{hi}");
    }

    #[test]
    fn every_effect_draws_finite_colours_that_move() {
        for effect in Effect::ALL {
            let p = chromium_flow(Polarity::Dark).with_effect(effect);
            let ctx = Ctx {
                p: &p,
                grid: (22.0, 14.0),
            };
            let mut moved = false;
            for i in 0..12 {
                let uv = ((i as f32 * 0.37).fract(), (i as f32 * 0.61).fract());
                let a = ctx.effect_color(uv, 1.4, 3.0);
                let b = ctx.effect_color(uv, 1.4, 9.5);
                for c in [a, b] {
                    for v in [c.r, c.g, c.b] {
                        assert!(
                            v.is_finite() && (-0.01..=1.5).contains(&v),
                            "{}: a colour channel out of range: {v}",
                            effect.name()
                        );
                    }
                }
                moved |= a != b;
            }
            assert!(moved, "{} moves with time", effect.name());
            assert_eq!(Effect::from_index(effect.index()), Some(effect));
        }
    }
}

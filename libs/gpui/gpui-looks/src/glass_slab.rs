//! The glass slab: a card (or any lifted box) as a slab of clear glass with a rainbow edge and small glints, and a band
//! of light that sweeps down it once when it appears. No refraction: a 2.5D material. The slab's outline is inflated
//! into a bevel (a quarter-round profile, in rings) and every ring is lit through [`crate::relief`]'s matcap lighting
//! ([`relief::cell`], Opal's angle-dependent sheen, so a turn moves the colors round the edge); the face stays clear
//! (a faint frost, its reflection held under [`FACE_CAP`] so the page under it keeps [`TEXT_FLOOR`]); a thin bright edge
//! runs round it in Opal's spectrum; hashed sparkle glints flare as the view angle passes their facets.
//!
//! Plain numbers in the host's units, a pure function of the box's size, the tilt, the sweep's progress and the spec's
//! seed: the host maps the marks' corners into its frame (an affine for a flat card, its own projection for a lifted
//! one) and fills them. No toolkit, no allocation the host keeps, no clock: [`LightSweep`] answers where the band is and
//! when it stops asking for frames. Our own design.

use crate::relief::{self, Light, Material};

/// WCAG's AA floor for body text: the page under the slab's face keeps at least this contrast.
pub const TEXT_FLOOR: f32 = 4.5;
/// The most the face (frost, reflection and the sweep's band together) covers the page, as an alpha.
pub const FACE_CAP: f32 = 0.31;
/// How long the band takes to cross the slab, seconds.
pub const SWEEP_SECS: f64 = 0.85;

/// How the slab is turned against the light: `yaw` round the vertical, `pitch` round the horizontal, radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facing {
    pub yaw: f32,
    pub pitch: f32,
}

impl Facing {
    pub const FLAT: Facing = Facing {
        yaw: 0.0,
        pitch: 0.0,
    };
}

/// The slab's make.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassSpec {
    /// The bevel's width, host units, how many lit rings draw it and how many pieces a ring has along a side.
    pub bevel: f32,
    pub rings: usize,
    pub segments: usize,
    /// The thin bright edge's width, host units.
    pub edge: f32,
    /// The face's frost (an alpha), the most its reflection adds and its diagonal streak's alpha.
    pub body: f32,
    pub reflect: f32,
    pub streak: f32,
    /// The sweep's band at its brightest on the face (the bevel takes up to twice it).
    pub band: f32,
    /// How strong Opal's sheen is on the bevel.
    pub sheen: f32,
    /// How many glint sites, and the seed that places them.
    pub glints: usize,
    pub seed: u32,
}

impl GlassSpec {
    /// A callout card's slab.
    pub const CARD: GlassSpec = GlassSpec {
        bevel: 5.0,
        rings: 4,
        segments: 5,
        edge: 0.6,
        body: 0.05,
        reflect: 0.08,
        streak: 0.07,
        band: 0.14,
        sheen: 1.0,
        glints: 40,
        seed: 0x51ab_0015,
    };
}

/// A filled quad of the slab, host units, in its color (sRGB, not premultiplied) and alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facet {
    pub quad: [(f32, f32); 4],
    pub rgba: [f32; 4],
}

/// A sparkle: where it flares, how big its arms are (host units), how strong it is now (0 to 1) and its color (sRGB).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sparkle {
    pub at: (f32, f32),
    pub size: f32,
    pub strength: f32,
    pub rgb: [f32; 3],
}

/// Everything a slab draws, back to front: the face, the bevel's rings, the face's streak (slanted: fill it as a
/// polygon), the sweep's band, the edge, the glints.
#[derive(Clone, Debug, PartialEq)]
pub struct Glazing {
    pub face: Facet,
    pub bevel: Vec<Facet>,
    pub streak: Vec<Facet>,
    pub band: Vec<Facet>,
    pub edge: Vec<Facet>,
    pub glints: Vec<Sparkle>,
}

/// The band of light that crosses a slab once, from its top to its foot, starting at `start` (seconds on the host's
/// clock).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightSweep {
    pub start: f64,
}

impl LightSweep {
    /// How far down the band is (0 to 1) while it runs; None before and after.
    pub fn progress(&self, now: f64) -> Option<f32> {
        // the same bounds as `needs_frame` (a division can land a hair under 1 at the end), and kept under 1 in f32
        (now >= self.start && now < self.start + SWEEP_SECS)
            .then(|| (((now - self.start) / SWEEP_SECS) as f32).min(1.0 - f32::EPSILON / 2.0))
    }

    /// Whether the sweep still wants frames (waiting to start or running); never again once it has crossed.
    pub fn needs_frame(&self, now: f64) -> bool {
        now < self.start + SWEEP_SECS
    }
}

/// The light a tilt puts on the slab.
pub fn light(tilt: Facing) -> Light {
    let base = Light::default();
    Light {
        azimuth: base.azimuth + 1.8 * tilt.yaw,
        elevation: (base.elevation + 0.6 * tilt.pitch).clamp(0.3, 1.45),
    }
}

/// The glass's own material: no body color, a tight highlight, a strong rim and Opal's sheen.
pub const GLASS: Material = Material {
    ambient: 0.0,
    wrap: 0.2,
    spec: 0.9,
    shine: 60.0,
    rim: 0.35,
    opal: 1.0,
};

/// The frost's tint, sRGB: a cool clear.
pub(crate) const FROST: [f32; 3] = [0.86, 0.93, 1.0];
/// The band's light, sRGB.
pub(crate) const BAND: [f32; 3] = [0.92, 0.97, 1.0];
/// How far the view leans across the slab: a normal is bent by the point's offset from the middle over this many
/// half-diagonals, so the hue walks along each side as it would under a near eye.
pub(crate) const EYE: f32 = 2.2;
/// A glint's facet answers the light within this angle (radians) of its own normal.
const GLINT_SPREAD: f32 = 0.14;
/// The faintest glint drawn.
const GLINT_MIN: f32 = 0.03;

/// A 32-bit integer hash to [0, 1): splitmix's finalizer over the seed, the site and the draw.
fn hash(seed: u32, i: u32, k: u32) -> f32 {
    let mut x = seed ^ i.wrapping_mul(0x9e37_79b9) ^ k.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// Reflected light (linear) as a color (sRGB, brightest channel 1) and the alpha it covers with.
pub(crate) fn glow(lin: [f32; 3]) -> ([f32; 3], f32) {
    let s = lin.map(relief::to_srgb);
    let a = s[0].max(s[1]).max(s[2]).min(1.0);
    if a <= 1e-4 {
        return ([1.0; 3], 0.0);
    }
    (s.map(|v| (v / a).min(1.0)), a)
}

/// `top` (color, alpha) over `under` (color, alpha): the pair one fill would paint.
pub(crate) fn over(top: ([f32; 3], f32), under: ([f32; 3], f32)) -> ([f32; 3], f32) {
    let (ct, at) = top;
    let (cu, au) = under;
    let a = at + au * (1.0 - at);
    if a <= 1e-6 {
        return ([1.0; 3], 0.0);
    }
    let c = [0, 1, 2].map(|k| (ct[k] * at + cu[k] * au * (1.0 - at)) / a);
    (c, a)
}

/// The light a normal (x, y) on the slab sends back at `light`: Opal's sheen and the highlight, linear.
fn lit(nx: f32, ny: f32, light: Light, spec: &GlassSpec) -> [f32; 3] {
    let c = relief::cell(&GLASS, light, nx, ny);
    [0, 1, 2].map(|k| c.sheen[k] * spec.sheen + c.spec)
}

/// The band's strength at `y` (a share of the height, 0 top to 1 foot) at progress `p`.
pub(crate) fn band_at(y: f32, p: f32) -> f32 {
    let e = p * p * (3.0 - 2.0 * p);
    let centre = -0.25 + 1.5 * e;
    let envelope = (std::f32::consts::PI * p).sin().max(0.0);
    let d = (y - centre) / 0.16;
    envelope * (-d * d).exp()
}

/// What the band may add over the face: the cap less the face's fill and its streak.
pub(crate) fn band_room(face: f32, spec: &GlassSpec) -> f32 {
    (FACE_CAP - face - spec.streak).max(0.0).min(spec.band)
}

/// The face's own fill at `tilt` (frost and its reflection, under the cap less the band).
pub(crate) fn face_fill(tilt: Facing, spec: &GlassSpec) -> ([f32; 3], f32) {
    // the face takes the highlight only: Opal's color belongs to the bevel and the edge
    let white = relief::cell(&GLASS, light(tilt), 0.0, 0.0).spec;
    let (c, a) = glow([white; 3]);
    let reflect = (c, a.min(spec.reflect));
    over(reflect, (FROST, spec.body))
}

/// The slab's glints at `tilt` (only those lit), on a `w` x `h` box: hashed sites, most on the bevel, each a facet
/// that flares when the light's half vector passes its normal.
pub fn glints(w: f32, h: f32, tilt: Facing, spec: &GlassSpec) -> Vec<Sparkle> {
    let l = light(tilt).direction();
    let mut hv = [l[0], l[1], l[2] + 1.0];
    let n = (hv[0] * hv[0] + hv[1] * hv[1] + hv[2] * hv[2]).sqrt();
    hv.iter_mut().for_each(|v| *v /= n);
    let b = spec.bevel.min(w * 0.5).min(h * 0.5);
    let mut out = Vec::new();
    for i in 0..spec.glints as u32 {
        let r = |k: u32| hash(spec.seed, i, k);
        let at = if r(0) < 0.7 {
            let (along, inset) = (r(2), r(3) * b);
            match (r(1) * 4.0) as u32 {
                0 => (along * w, inset),
                1 => (w - inset, along * h),
                2 => (along * w, h - inset),
                _ => (inset, along * h),
            }
        } else {
            (
                b + r(2) * (w - 2.0 * b).max(0.0),
                b + r(3) * (h - 2.0 * b).max(0.0),
            )
        };
        let (az, polar) = (r(4) * std::f32::consts::TAU, r(5) * 0.66);
        let facet = [az.cos() * polar.sin(), az.sin() * polar.sin(), polar.cos()];
        let d = (facet[0] * hv[0] + facet[1] * hv[1] + facet[2] * hv[2])
            .clamp(-1.0, 1.0)
            .acos();
        let strength = (-(d / GLINT_SPREAD).powi(2)).exp();
        if strength < GLINT_MIN {
            continue;
        }
        let tint = relief::opal_at(r(6)).map(relief::to_srgb);
        out.push(Sparkle {
            at,
            size: (3.0 + 4.0 * r(7)) * (0.6 + 0.4 * strength),
            strength,
            rgb: tint.map(|t| 0.7 + 0.3 * t),
        });
    }
    out
}

/// The slab's marks on a `w` x `h` box at `tilt`, with the band at `sweep` (its progress, None when not running).
pub fn marks(w: f32, h: f32, tilt: Facing, sweep: Option<f32>, spec: &GlassSpec) -> Glazing {
    let light = light(tilt);
    let b = spec.bevel.min(w * 0.5).min(h * 0.5);
    let (cx, cy) = (w * 0.5, h * 0.5);
    let half_diag = (cx * cx + cy * cy).sqrt().max(1e-3);
    let lean = |x: f32, y: f32| ((x - cx) / (half_diag * EYE), (y - cy) / (half_diag * EYE));
    let (fc, fa) = face_fill(tilt, spec);
    let face = Facet {
        quad: [(b, b), (w - b, b), (w - b, h - b), (b, h - b)],
        rgba: [fc[0], fc[1], fc[2], fa],
    };
    // the four sides as (outward normal, a point at `along` and `inset` on the side)
    type Side = ((f32, f32), fn(f32, f32, f32, f32) -> (f32, f32));
    let sides: [Side; 4] = [
        ((0.0, -1.0), |w, _, a, d| (d + (w - 2.0 * d) * a, d)),
        ((1.0, 0.0), |w, h, a, d| (w - d, d + (h - 2.0 * d) * a)),
        ((0.0, 1.0), |w, h, a, d| (w - d - (w - 2.0 * d) * a, h - d)),
        ((-1.0, 0.0), |_, h, a, d| (d, h - d - (h - 2.0 * d) * a)),
    ];
    let segs = spec.segments.max(1);
    let rings = spec.rings.max(1);
    let p = sweep.unwrap_or(-1.0);
    let mut bevel = Vec::with_capacity(4 * rings * segs);
    for (o, at) in sides {
        for k in 0..rings {
            let (d0, d1) = (
                b * k as f32 / rings as f32,
                b * (k + 1) as f32 / rings as f32,
            );
            // a quarter round: the slope's sine falls from 1 at the rim to 0 at the face
            let u = 1.0 - (k as f32 + 0.5) / rings as f32;
            for s in 0..segs {
                let (a0, a1) = (s as f32 / segs as f32, (s + 1) as f32 / segs as f32);
                let quad = [
                    at(w, h, a0, d0),
                    at(w, h, a1, d0),
                    at(w, h, a1, d1),
                    at(w, h, a0, d1),
                ];
                let mx = quad.iter().map(|q| q.0).sum::<f32>() * 0.25;
                let my = quad.iter().map(|q| q.1).sum::<f32>() * 0.25;
                let (lx, ly) = lean(mx, my);
                let mut light_lin = lit(o.0 * u + lx, o.1 * u + ly, light, spec);
                if sweep.is_some() {
                    let band = 2.0 * spec.band * band_at(my / h, p);
                    light_lin = light_lin.map(|v| v + relief::to_linear(band));
                }
                // the rim carries most of the light, the rings toward the face less
                let (gc, ga) = glow(light_lin);
                let (c, a) = over(
                    (gc, (ga * (0.45 + 0.5 * u)).min(0.85)),
                    (FROST, spec.body * 2.0),
                );
                bevel.push(Facet {
                    quad,
                    rgba: [c[0], c[1], c[2], a],
                });
            }
        }
    }
    // the face's reflection: a soft diagonal streak (wide and faint, narrow and brighter), slid by the turn
    let (fw, fh) = ((w - 2.0 * b).max(0.0), (h - 2.0 * b).max(0.0));
    let skew = fh * 0.6;
    let wide = fw * 0.22;
    let x0 = b + skew + (fw - skew - wide).max(0.0) * (0.5 + 0.45 * (1.3 * tilt.yaw + 0.4).sin());
    let streak = [(wide, 0.5), (fw * 0.06, 0.5)]
        .into_iter()
        .map(|(sw, share)| {
            let xa = x0 + (wide - sw) * 0.5;
            Facet {
                quad: [
                    (xa, b),
                    (xa + sw, b),
                    (xa + sw - skew, h - b),
                    (xa - skew, h - b),
                ],
                rgba: [1.0, 1.0, 1.0, spec.streak * share],
            }
        })
        .collect();
    let mut band = Vec::new();
    if let Some(p) = sweep {
        let room = band_room(fa, spec);
        let strips = 14;
        for i in 0..strips {
            let (y0, y1) = (i as f32 / strips as f32, (i + 1) as f32 / strips as f32);
            let a = room * band_at((y0 + y1) * 0.5, p);
            if a < 0.004 {
                continue;
            }
            band.push(Facet {
                quad: [(0.0, y0 * h), (w, y0 * h), (w, y1 * h), (0.0, y1 * h)],
                rgba: [BAND[0], BAND[1], BAND[2], a],
            });
        }
    }
    // the thin bright edge: Opal's spectrum round the rim, brightest where the rim faces the light
    let ld = light.direction();
    let lxy = (ld[0], ld[1]);
    let ll = lxy.0.hypot(lxy.1).max(1e-3);
    let turn = light.azimuth / std::f32::consts::TAU;
    let e = spec.edge.min(b);
    let edge_segs = segs * 2;
    let mut edge = Vec::with_capacity(4 * edge_segs);
    let perimeter = 2.0 * (w + h);
    let mut walked = 0.0;
    for (o, at) in sides {
        let side_len = if o.0 == 0.0 { w } else { h };
        for s in 0..edge_segs {
            let (a0, a1) = (
                s as f32 / edge_segs as f32,
                (s + 1) as f32 / edge_segs as f32,
            );
            let quad = [
                at(w, h, a0, 0.0),
                at(w, h, a1, 0.0),
                at(w, h, a1, e),
                at(w, h, a0, e),
            ];
            let along = (walked + side_len * (a0 + a1) * 0.5) / perimeter;
            let facing = ((o.0 * lxy.0 + o.1 * lxy.1) / ll).max(0.0);
            let hue = relief::opal_at(0.8 * along - turn + 0.15 * tilt.pitch).map(relief::to_srgb);
            let mix = 0.2 + 0.6 * facing;
            let c = hue.map(|v| v + (1.0 - v) * mix);
            edge.push(Facet {
                quad,
                rgba: [c[0], c[1], c[2], 0.2 + 0.8 * facing * facing],
            });
        }
        walked += side_len;
    }
    Glazing {
        face,
        bevel,
        streak,
        band,
        edge,
        glints: glints(w, h, tilt, spec),
    }
}

/// What a color on the page (sRGB) reads as through the slab's face at `tilt`, with the band at `sweep` at its
/// brightest.
pub fn face_over(under: [f32; 3], tilt: Facing, sweep: Option<f32>, spec: &GlassSpec) -> [f32; 3] {
    let (fc, fa) = face_fill(tilt, spec);
    let mut out = [0, 1, 2].map(|k| fc[k] * fa + under[k] * (1.0 - fa));
    // under the streak, where its two strips overlap
    for _ in 0..2 {
        let a = spec.streak * 0.5;
        out = out.map(|v| a + v * (1.0 - a));
    }
    if let Some(p) = sweep {
        let room = band_room(fa, spec);
        // the band's brightest strip at this moment
        let peak = (0..=64)
            .map(|i| band_at(i as f32 / 64.0, p))
            .fold(0.0f32, f32::max);
        let a = room * peak;
        out = [0, 1, 2].map(|k| BAND[k] * a + out[k] * (1.0 - a));
    }
    out
}

/// WCAG's contrast ratio between two sRGB colors (1 to 21).
pub fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let lum = |c: [f32; 3]| {
        let l = c.map(relief::to_linear);
        0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]
    };
    let (la, lb) = (lum(a), lum(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[cfg(test)]
#[path = "glass_slab_tests.rs"]
mod tests;

//! The glass slab as one quad: [`crate::glass_slab`]'s material (the clear face, the bevel lit by [`crate::relief`]'s
//! arithmetic, the thin spectrum edge, the glints, the band of light that crosses once) evaluated per pixel over a
//! rounded box's signed distance. Its corners are true arcs, the bevel's normal comes from the distance and turns at a
//! constant rate from the rim to the face (no rings), and the whole slab is one draw however many glints it wears.
//!
//! - [`GlassQuad`]: a slab, where its four corners land in the window (a flat card's box, or any perspective a host
//!   projects them through: the shader undoes it), its tilt, its sweep and its opacity;
//! - [`GlassUniforms`]: what the shader reads, and [`GlassUniforms::pixel`], the CPU twin of its fragment;
//! - [`MSL`]: the shader (Metal). The painter that draws it in GPUI's own pass is the components layer's
//!   (`vulpine_gpui_components::glass`), so this crate takes no renderer dependency.
//!
//! `glass_slab`'s marks stay as the oracle (its face, edge and band are this module's, away from the corners it draws
//! square) and as the fallback where no painter runs. No refraction and no blur of the page behind. Pure: no clock, no
//! toolkit. Our own design.

use crate::glass_slab::{
    self, band_at, band_room, face_fill, Facing, GlassSpec, Sparkle, BAND, EYE, FROST, GLASS,
};
use crate::relief;

/// The shader (Metal): `glass_vertex` + `glass_fragment`, one quad over [`GlassQuad::bounds`].
pub const MSL: &str = include_str!("msl/glass.metal");
/// The most glints a slab draws (they travel in one inline buffer).
pub const MAX_GLINTS: usize = 64;

/// The rainbow a slab wears by default.
pub const RAINBOW: f32 = 1.4;
/// How much of the bevel's highlight takes the rainbow's color (the rest stays white).
const TINT: f32 = 0.7;
/// The share of the bevel, from the face up, over which it fades into the face.
const FOOT: f32 = 0.35;
/// How far the bevel's hue runs from the rim to the face, turns of the spectrum.
const SPREAD: f32 = 0.55;
/// How far the edge's hue runs round the outline, turns (`glass_slab`'s); the first corner closes the rest.
const ROUND_HUE: f32 = 0.8;

/// A slab of glass to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassQuad {
    /// The slab's box, its own units.
    pub size: (f32, f32),
    /// Where its corners land, window px: top left, top right, bottom right, bottom left.
    pub corners: [(f32, f32); 4],
    /// The corners' radius asked for, the slab's units ([`GlassQuad::radius`] is the one drawn).
    pub round: f32,
    pub tilt: Facing,
    /// The band's progress, None when not running.
    pub sweep: Option<f32>,
    /// How much of the slab shows, 0 to 1.
    pub opacity: f32,
    /// How strong the rainbow in the bevel is ([`RAINBOW`]: a clear one; 0: the highlight alone).
    pub rainbow: f32,
    pub spec: GlassSpec,
}

/// One glint as the shader reads it: its place, its arms' length and strength; its color.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PackedGlint {
    pub at: [f32; 4],
    pub rgb: [f32; 4],
}

/// The shader's uniforms (MSL `GlassParams`), in its order: every field is a `float4`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlassUniforms {
    /// The rows that take a device pixel (from the painted box's corner, 1) to the slab's (x, y, w); then 0.
    pub to_x: [f32; 4],
    pub to_y: [f32; 4],
    pub to_w: [f32; 4],
    /// The slab's size, its corners' radius, the bevel's width.
    pub shape: [f32; 4],
    /// The painted box's corner in the target (device px), the opacity, the rounded clip groups (a count).
    pub place: [f32; 4],
    /// The edge line's width, the glints (a count), the rainbow, the hue's shift with the light and the pitch.
    pub rim: [f32; 4],
    /// The face's color and alpha.
    pub face: [f32; 4],
    /// The frost under the bevel's light.
    pub frost: [f32; 4],
    /// The light's direction, and the glass's wrap.
    pub light: [f32; 4],
    /// Half way between the light and the eye, and the highlight's tightness.
    pub half_way: [f32; 4],
    /// The highlight, the material's rim, Opal's sheen, how far the view leans (over the half diagonal).
    pub glass: [f32; 4],
    /// The band's middle (a share of the height), its strength now, its alpha on the face, its light on the bevel.
    pub sweep: [f32; 4],
    pub band: [f32; 4],
    /// The streak: its left end at the top, its width, its slant, its alpha.
    pub streak: [f32; 4],
}

impl GlassQuad {
    /// A flat card: `size` units at `origin` (window px), `k` px a unit.
    pub fn flat(size: (f32, f32), origin: (f32, f32), k: f32, round: f32) -> GlassQuad {
        let (x, y) = origin;
        let (w, h) = (size.0 * k, size.1 * k);
        GlassQuad {
            size,
            corners: [(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
            round,
            tilt: Facing::FLAT,
            sweep: None,
            opacity: 1.0,
            rainbow: RAINBOW,
            spec: GlassSpec::CARD,
        }
    }

    /// The radius drawn: at least the bevel's width, so every bevel pixel has one nearest point on the outline and the
    /// normal never folds; at most half the box.
    pub fn radius(&self) -> f32 {
        let half = (self.size.0.min(self.size.1) * 0.5).max(0.0);
        self.round.max(self.bevel()).min(half)
    }

    /// The bevel drawn: the spec's, at most half the box.
    fn bevel(&self) -> f32 {
        let half = (self.size.0.min(self.size.1) * 0.5).max(0.0);
        self.spec.bevel.min(half)
    }

    /// The box to paint (left, top, right, bottom), window px on whole device pixels: the corners' bounds and a pixel
    /// for the soft edge.
    pub fn bounds(&self, scale: f32) -> (f32, f32, f32, f32) {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in self.corners {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let out = |v: f32, up: f32| ((v * scale * up).ceil() + 1.0) * up / scale;
        (out(x0, -1.0), out(y0, -1.0), out(x1, 1.0), out(y1, 1.0))
    }

    /// The uniforms at `scale` device px a px, positions counted from [`GlassQuad::bounds`]' own corner; None when the
    /// corners span nothing.
    pub fn uniforms(&self, scale: f32) -> Option<GlassUniforms> {
        let (w, h) = self.size;
        let finite = self
            .corners
            .iter()
            .all(|(x, y)| x.is_finite() && y.is_finite());
        if !finite || !(scale > 0.0 && w > 0.0 && h > 0.0) {
            return None;
        }
        let (x0, y0, _, _) = self.bounds(scale);
        let at = self.corners.map(|(x, y)| {
            [
                f64::from(x - x0) * f64::from(scale),
                f64::from(y - y0) * f64::from(scale),
            ]
        });
        let [to_x, to_y, to_w] = unproject(at, [f64::from(w), f64::from(h)])?;
        let spec = &self.spec;
        let light = glass_slab::light(self.tilt);
        let l = light.direction();
        let up = (l[0] * l[0] + l[1] * l[1] + (l[2] + 1.0) * (l[2] + 1.0)).sqrt();
        let (fc, fa) = face_fill(self.tilt, spec);
        let b = self.bevel();
        let half_diag = (w * w + h * h).sqrt() * 0.5;
        let sweep = self.sweep.map_or([0.0; 4], |p| {
            // `glass_slab`'s band as a Gaussian: its middle, and its strength there now
            let e = p * p * (3.0 - 2.0 * p);
            let centre = -0.25 + 1.5 * e;
            [
                centre,
                band_at(centre, p),
                band_room(fa, spec),
                2.0 * spec.band,
            ]
        });
        // the streak where `glass_slab` puts it, the narrow strip centered in the wide one
        let (fw, fh) = ((w - 2.0 * b).max(0.0), (h - 2.0 * b).max(0.0));
        let (skew, wide) = (fh * 0.6, fw * 0.22);
        let x = b
            + skew
            + (fw - skew - wide).max(0.0) * (0.5 + 0.45 * (1.3 * self.tilt.yaw + 0.4).sin());
        let turn = light.azimuth / std::f32::consts::TAU;
        Some(GlassUniforms {
            to_x,
            to_y,
            to_w,
            shape: [w, h, self.radius(), b],
            place: [0.0, 0.0, self.opacity.clamp(0.0, 1.0), 0.0],
            rim: [
                spec.edge.min(b),
                0.0,
                self.rainbow * spec.sheen,
                0.15 * self.tilt.pitch - turn,
            ],
            face: [fc[0], fc[1], fc[2], fa],
            frost: [FROST[0], FROST[1], FROST[2], spec.body * 2.0],
            light: [l[0], l[1], l[2], GLASS.wrap],
            half_way: [l[0] / up, l[1] / up, (l[2] + 1.0) / up, GLASS.shine],
            glass: [
                GLASS.spec,
                GLASS.rim,
                GLASS.opal,
                1.0 / (half_diag * EYE).max(1e-3),
            ],
            sweep,
            band: [BAND[0], BAND[1], BAND[2], 0.0],
            streak: [x, wide, skew, spec.streak * 0.5],
        })
    }

    /// The glints lit now, for the shader (the first [`MAX_GLINTS`]).
    pub fn glints(&self) -> Vec<PackedGlint> {
        glass_slab::glints(self.size.0, self.size.1, self.tilt, &self.spec)
            .iter()
            .take(MAX_GLINTS)
            .map(PackedGlint::from)
            .collect()
    }
}

/// The rows of the matrix that takes a point seen in the window back to the slab: `seen` are where its corners land
/// (top left, top right, bottom right, bottom left), `size` its box. None when they span nothing. (Heckbert's
/// square-to-quad map and its adjugate, scaled so the third row is 1 at the slab's middle.)
fn unproject(seen: [[f64; 2]; 4], size: [f64; 2]) -> Option<[[f32; 4]; 3]> {
    let [p0, p1, p2, p3] = seen;
    let (dx1, dy1) = (p1[0] - p2[0], p1[1] - p2[1]);
    let (dx2, dy2) = (p3[0] - p2[0], p3[1] - p2[1]);
    let sx = p0[0] - p1[0] + p2[0] - p3[0];
    let sy = p0[1] - p1[1] + p2[1] - p3[1];
    let det = dx1 * dy2 - dx2 * dy1;
    if det.abs() < 1e-3 {
        return None;
    }
    let g = (sx * dy2 - dx2 * sy) / det;
    let h = (dx1 * sy - sx * dy1) / det;
    let (a, b, c) = (p1[0] - p0[0] + g * p1[0], p3[0] - p0[0] + h * p3[0], p0[0]);
    let (d, e, f) = (p1[1] - p0[1] + g * p1[1], p3[1] - p0[1] + h * p3[1], p0[1]);
    let u = [e - f * h, c * h - b, b * f - c * e];
    let v = [f * g - d, a - c * g, c * d - a * f];
    let w = [d * h - e * g, b * g - a * h, a * e - b * d];
    // the middle of the slab, seen
    let z = 0.5 * g + 0.5 * h + 1.0;
    let mid = [
        (0.5 * a + 0.5 * b + c) / z,
        (0.5 * d + 0.5 * e + f) / z,
        1.0,
    ];
    let k: f64 = (0..3).map(|i| w[i] * mid[i]).sum();
    if !k.is_finite() || k.abs() < 1e-9 {
        return None;
    }
    let row = |r: [f64; 3], s: f64| {
        let q = r.map(|v| (v * s / k) as f32);
        [q[0], q[1], q[2], 0.0]
    };
    Some([row(u, size[0]), row(v, size[1]), row(w, 1.0)])
}

impl From<&Sparkle> for PackedGlint {
    fn from(g: &Sparkle) -> PackedGlint {
        PackedGlint {
            at: [g.at.0, g.at.1, g.size, g.strength],
            rgb: [g.rgb[0], g.rgb[1], g.rgb[2], 0.0],
        }
    }
}

/// `top` (straight color, alpha) over the premultiplied `under`.
fn lay(under: [f32; 4], top: [f32; 4]) -> [f32; 4] {
    let a = top[3];
    let mut out = under.map(|v| v * (1.0 - a));
    for k in 0..3 {
        out[k] += top[k] * a;
    }
    out[3] += a;
    out
}

/// 0 up to `a`, 1 from `b`, smooth between.
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// What a pixel knows of the outline: its distance (under 0 inside), the outward normal there and the place on the
/// outline nearest it.
#[derive(Clone, Copy, Debug)]
struct Outline {
    dist: f32,
    normal: (f32, f32),
    /// Turns of the spectrum round the outline, 0 at the top left.
    hue: f32,
}

impl GlassUniforms {
    /// The rounded box's distance at a point of the slab, its normal and the hue there.
    fn outline(&self, p: (f32, f32)) -> Outline {
        let [w, h, r, _] = self.shape;
        let (dx, dy) = (p.0 - w * 0.5, p.1 - h * 0.5);
        let (sx, sy) = (
            if dx < 0.0 { -1.0 } else { 1.0 },
            if dy < 0.0 { -1.0 } else { 1.0 },
        );
        let (qx, qy) = (dx.abs() - (w * 0.5 - r), dy.abs() - (h * 0.5 - r));
        let (dist, nx, ny) = if qx > 0.0 && qy > 0.0 {
            let l = (qx * qx + qy * qy).sqrt().max(1e-6);
            (l - r, sx * qx / l, sy * qy / l)
        } else if qx > qy {
            (qx - r, sx, 0.0)
        } else {
            (qy - r, 0.0, sy)
        };
        // the way round, clockwise from the top left corner as `glass_slab` walks its square; an arc spans the 2 r its
        // square corner did
        let round = 2.0 * (w + h);
        let quarter = nx.abs().atan2(ny.abs()) * std::f32::consts::FRAC_2_PI;
        let along = if qx > 0.0 && qy > 0.0 {
            // from the arc's side on the top or the foot (0) to its side on the left or the right (1)
            match (sx > 0.0, sy > 0.0) {
                (true, false) => w - r + 2.0 * r * quarter,
                (true, true) => w + h + r - 2.0 * r * quarter,
                (false, true) => 2.0 * w + h - r + 2.0 * r * quarter,
                (false, false) => round + r - 2.0 * r * quarter,
            }
        } else if qx > qy {
            if sx > 0.0 {
                w + p.1
            } else {
                2.0 * w + h + (h - p.1)
            }
        } else if sy < 0.0 {
            p.0
        } else {
            w + h + (w - p.0)
        };
        // the first corner's arc closes what the walk leaves of the last turn, so no seam shows
        let share = along / round;
        let hue = if qx > 0.0 && qy > 0.0 && sx < 0.0 && sy < 0.0 {
            ROUND_HUE * share + (1.0 - ROUND_HUE) * (1.0 - quarter)
        } else {
            ROUND_HUE * share
        };
        Outline {
            dist,
            normal: (nx, ny),
            hue,
        }
    }

    /// The face's fill: its color and alpha.
    pub fn face(&self) -> [f32; 4] {
        self.face
    }

    /// The edge line's color and alpha at a point of the slab (its units).
    pub fn edge(&self, p: (f32, f32)) -> [f32; 4] {
        self.edge_on(&self.outline(p))
    }

    fn edge_on(&self, o: &Outline) -> [f32; 4] {
        let [lx, ly, _, _] = self.light;
        let l = (lx * lx + ly * ly).sqrt().max(1e-3);
        let facing = ((o.normal.0 * lx + o.normal.1 * ly) / l).max(0.0);
        let c = relief::opal_at(o.hue + self.rim[3]).map(relief::to_srgb);
        let mix = 0.2 + 0.6 * facing;
        let c = c.map(|v| v + (1.0 - v) * mix);
        [c[0], c[1], c[2], 0.2 + 0.8 * facing * facing]
    }

    /// The band's strength at height `y` (1 at its middle, at its brightest).
    fn passing(&self, y: f32) -> f32 {
        let d = (y / self.shape[1] - self.sweep[0]) / 0.16;
        self.sweep[1] * (-d * d).exp()
    }

    /// The sweep's band at a point of the slab: its color and alpha.
    pub fn band(&self, p: (f32, f32)) -> [f32; 4] {
        let [r, g, b, _] = self.band;
        [r, g, b, self.sweep[2] * self.passing(p.1)]
    }

    /// The bevel's light at `u` (1 at the rim, 0 at the face), premultiplied over the frost.
    fn bevel_at(&self, p: (f32, f32), o: &Outline, u: f32) -> [f32; 4] {
        let [w, h, _, _] = self.shape;
        // the normal turns at a constant rate from flat on the face to level at the rim
        let slope = (u * std::f32::consts::FRAC_PI_2).sin();
        // the view's lean, gone at the rim: past the disc a normal would be clamped, and the clamp's start would crease
        let lean = self.glass[3] * (1.0 - slope);
        let (nx, ny) = relief::on_disc(
            o.normal.0 * slope + (p.0 - w * 0.5) * lean,
            o.normal.1 * slope + (p.1 - h * 0.5) * lean,
        );
        let (gloss, _, grazing) = relief::gloss(&GLASS, self.toward(), self.half(), nx, ny);
        // Opal's sheen in `relief`'s own measure, its hue walked round the outline (an angle would seam on the left)
        let fresnel = 0.12 + 0.88 * grazing;
        let sheen = relief::opal_at(o.hue + self.rim[3] + SPREAD * (1.0 - u));
        let band = relief::to_linear(self.sweep[3] * self.passing(p.1));
        let pure = sheen[0].max(sheen[1]).max(sheen[2]).max(1e-4);
        let lit = sheen.map(|v| {
            let shine = gloss * (1.0 - TINT + TINT * v / pure);
            v * fresnel * self.glass[2] * self.rim[2] + shine + band
        });
        // brighter than white keeps its hue: every channel comes down together
        let over = lit[0].max(lit[1]).max(lit[2]).max(1.0);
        let lit = lit.map(|v| relief::to_srgb(v / over));
        let bright = lit[0].max(lit[1]).max(lit[2]);
        // no more than 0.85 of what is under it, less toward the face
        let cover = (bright * (0.45 + 0.5 * u)).min(0.85);
        let k = if bright > 1e-4 { cover / bright } else { 0.0 };
        let frost = lay([0.0; 4], self.frost);
        let mut out = frost.map(|v| v * (1.0 - cover));
        for i in 0..3 {
            out[i] += lit[i] * k;
        }
        out[3] += cover;
        out
    }

    fn toward(&self) -> [f32; 3] {
        [self.light[0], self.light[1], self.light[2]]
    }

    fn half(&self) -> [f32; 3] {
        [self.half_way[0], self.half_way[1], self.half_way[2]]
    }

    /// The uniforms for one draw: the painted box's corner in the target (device px), the element's own opacity, and how
    /// many glints and rounded clip groups are bound beside them.
    pub fn placed(mut self, corner: [f32; 2], opacity: f32, glints: usize, clips: usize) -> Self {
        self.place[0] = corner[0];
        self.place[1] = corner[1];
        self.place[2] *= opacity.clamp(0.0, 1.0);
        self.place[3] = clips as f32;
        self.rim[1] = glints as f32;
        self
    }

    /// The slab's point under a device pixel's place, counted from the painted box's corner.
    pub fn point(&self, at: (f32, f32)) -> Option<(f32, f32)> {
        let row = |r: &[f32; 4]| r[0] * at.0 + r[1] * at.1 + r[2];
        let w = row(&self.to_w);
        (w > 1e-6).then(|| (row(&self.to_x) / w, row(&self.to_y) / w))
    }

    /// The fragment at `at` (device px from the painted box's corner; a pixel's middle is at a half): premultiplied.
    pub fn pixel(&self, glints: &[PackedGlint], at: (f32, f32)) -> [f32; 4] {
        let Some(p) = self.point(at) else {
            return [0.0; 4];
        };
        let o = self.outline(p);
        // the slab's units a device pixel spans, along x and along the normal (the map's own slope)
        let w = self.to_w[0] * at.0 + self.to_w[1] * at.1 + self.to_w[2];
        let slope = |i: usize| {
            (
                (self.to_x[i] - p.0 * self.to_w[i]) / w,
                (self.to_y[i] - p.1 * self.to_w[i]) / w,
            )
        };
        let (gx, gy) = (slope(0), slope(1));
        let across = |n: (f32, f32)| {
            let (a, b) = (n.0 * gx.0 + n.1 * gx.1, n.0 * gy.0 + n.1 * gy.1);
            (a * a + b * b).sqrt().max(1e-6)
        };
        let unit = across(o.normal);
        let cover = (0.5 - o.dist / unit).clamp(0.0, 1.0);
        if cover <= 0.0 {
            return [0.0; 4];
        }
        let inset = (-o.dist).max(0.0);
        let bevel = self.shape[3];
        let u = 1.0 - (inset / bevel.max(1e-3)).min(1.0);
        // the face and its streak, under the bevel, which fades in from its foot
        let rise = smooth(0.0, FOOT, u);
        let mut out = [0.0; 4];
        if rise < 1.0 {
            out = lay(out, self.face);
            let ux = across((1.0, 0.0));
            let [x0, wide, skew, alpha] = self.streak;
            let down = (p.1 - bevel) / (self.shape[1] - 2.0 * bevel).max(1e-3);
            let x = p.0 - x0 + skew * down;
            for half in [wide * 0.5, wide * 0.5 * STREAK_CORE] {
                let d = half - (x - wide * 0.5).abs();
                let a = alpha * (d / ux + 0.5).clamp(0.0, 1.0);
                out = lay(out, [1.0, 1.0, 1.0, a]);
            }
        }
        if rise > 0.0 {
            let lit = self.bevel_at(p, &o, u);
            for k in 0..4 {
                out[k] += (lit[k] - out[k]) * rise;
            }
        }
        if self.sweep[1] > 0.0 {
            out = lay(out, self.band(p));
        }
        let line = (0.5 + (self.rim[0] - inset) / unit).clamp(0.0, 1.0);
        if line > 0.0 {
            let mut e = self.edge_on(&o);
            e[3] *= line;
            out = lay(out, e);
        }
        for g in glints {
            out = lay(out, glint_at(g, p, unit));
        }
        out.map(|v| v * cover * self.place[2])
    }
}

/// The streak's bright core, a share of its width (`glass_slab`'s 0.06 of the face in its 0.22).
const STREAK_CORE: f32 = 0.06 / 0.22;

/// A glint at a point of the slab, `unit` slab units a pixel: two tapering arms and a white heart.
fn glint_at(g: &PackedGlint, p: (f32, f32), unit: f32) -> [f32; 4] {
    let [x, y, size, strength] = g.at;
    let (dx, dy) = ((p.0 - x).abs(), (p.1 - y).abs());
    if dx > size || dy > size {
        return [0.0; 4];
    }
    let thin = (0.55 * unit).max(0.3);
    let arm = |along: f32, off: f32| {
        let t = 1.0 - along / size;
        t * t * (-(off * off) / (thin * thin)).exp()
    };
    let heart_size = (0.9 * unit).max(0.75);
    let heart = (-(dx * dx + dy * dy) / (heart_size * heart_size)).exp();
    let a = strength * (0.9 * arm(dx, dy).max(arm(dy, dx))).max(heart);
    let c = [0, 1, 2].map(|k| g.rgb[k] + (1.0 - g.rgb[k]) * heart);
    [c[0], c[1], c[2], a]
}

#[cfg(test)]
#[path = "glass_quad_tests.rs"]
mod tests;

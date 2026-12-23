//! One element's metal beyond its material: what the shader covers ([`Coverage`]: a rim or a fill, a text's glyphs, a
//! badge), metal-fx's inner shadow, the cursor light ([`Light`]), the reflection a nearby metal element throws on a
//! label's letterforms ([`Reflect`], with an occluder), and the uniforms ([`Params`]). Pure, the twin of
//! `metal_fragment`'s second half in [`super::MSL`].

use super::{hotspot, rounded_box, Ring};

/// What the shader covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Coverage {
    /// The box's rim (`Ring::width` px wide), or the whole box at width 0.
    #[default]
    Rim,
    /// A text's glyphs, from a coverage mask the painter binds (metal-fx's MetalText).
    Text,
    /// metal-fx's "New" badge: a white pill, the material over it, a clean white core under the label.
    Badge,
}

impl Coverage {
    pub fn index(self) -> f32 {
        match self {
            Coverage::Rim => 0.0,
            Coverage::Text => 1.0,
            Coverage::Badge => 2.0,
        }
    }
}

/// metal-fx's cursor light: a soft light on the metal where the pointer is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// px in the box.
    pub at: [f32; 2],
    pub sigma: f32,
    pub amount: f32,
}

impl Light {
    /// The light's gain at `p`.
    pub fn gain(&self, p: [f32; 2]) -> f32 {
        let d2 = (p[0] - self.at[0]).powi(2) + (p[1] - self.at[1]).powi(2);
        let s = self.sigma.max(0.5);
        self.amount.max(0.0) * (-d2 / (2.0 * s * s)).exp()
    }
}

/// metal-fx's text reflection: a label beside a metal element catches its material on the letterforms, as strongly as
/// the element is near, and not where an occluder stands between them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reflect {
    /// The metal element's box, `[x0, y0, x1, y1]` px in this label's box.
    pub source: [f32; 4],
    /// A box between them that blocks the reflection, the same space.
    pub occluder: Option<[f32; 4]>,
    /// How far the reflection reaches, px (a gaussian of the distance to the source).
    pub sigma: f32,
    pub strength: f32,
}

impl Reflect {
    /// The reflection's weight at `p`.
    pub fn weight(&self, p: [f32; 2]) -> f32 {
        let s = self.source;
        let dx = (s[0] - p[0]).max(p[0] - s[2]).max(0.0);
        let dy = (s[1] - p[1]).max(p[1] - s[3]).max(0.0);
        let sigma = self.sigma.max(1.0);
        let w = self.strength.max(0.0) * (-(dx * dx + dy * dy) / (2.0 * sigma * sigma)).exp();
        let centre = [0.5 * (s[0] + s[2]), 0.5 * (s[1] + s[3])];
        match self.occluder {
            Some(o) if segment_hits(p, centre, o) => 0.0,
            _ => w,
        }
    }
}

/// Whether the segment from `a` to `b` passes through the box `r` (`[x0, y0, x1, y1]`): the slab test.
pub fn segment_hits(a: [f32; 2], b: [f32; 2], r: [f32; 4]) -> bool {
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for axis in 0..2 {
        let d = b[axis] - a[axis];
        let (lo, hi) = (r[axis], r[axis + 2]);
        if d.abs() < 1e-6 {
            if a[axis] < lo || a[axis] > hi {
                return false;
            }
        } else {
            let (mut u0, mut u1) = ((lo - a[axis]) / d, (hi - a[axis]) / d);
            if u0 > u1 {
                std::mem::swap(&mut u0, &mut u1);
            }
            t0 = t0.max(u0);
            t1 = t1.min(u1);
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

/// The inner shadow, the light and the reflection over a pixel's material (`out`, premultiplied), `p` the pixel and
/// `q` the point the dent moved it from: the shader's order.
pub(crate) fn finish(ring: &Ring, p: [f32; 2], q: [f32; 2], _scale: f32, out: &mut [f32; 4]) {
    if ring.mode == Coverage::Rim && ring.width > 0.0 && ring.inner > 0.0 {
        let w = ring.width;
        let inner = rounded_box(
            [q[0] - w, q[1] - w],
            [
                (ring.size[0] - 2.0 * w).max(0.0),
                (ring.size[1] - 2.0 * w).max(0.0),
            ],
            (ring.corner() - w).max(0.0),
        );
        if inner < 0.0 {
            let a = ring.inner * 0.45 * (inner / 2.5).exp();
            out[3] += a * (1.0 - out[3]);
        }
    }
    if let Some(light) = ring.light {
        let g = light.gain(p) * 0.8;
        for c in 0..3 {
            out[c] += out[3] * g;
        }
    }
    if let Some(r) = ring.reflect.filter(|_| ring.mode != Coverage::Text) {
        let w = r.weight(p);
        for v in out.iter_mut() {
            *v *= w;
        }
    }
}

/// The shader's uniforms (MSL `MetalParams`), in the order and alignment the shader declares.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Params {
    /// The element's box (not the padded one), device px in the target.
    pub origin: [f32; 2],
    /// The box, px.
    pub size: [f32; 2],
    pub scale: f32,
    /// The target's opacity times the look's and the ring's strength.
    pub opacity: f32,
    pub clips: u32,
    pub radius: f32,
    /// The rim's width, the material time, 0, 0.
    pub ring: [f32; 4],
    /// The sheet's origin and scale.
    pub sheet: [f32; 4],
    pub tint: [f32; 4],
    pub back: [f32; 4],
    /// repetition, softness, shift red, shift blue.
    pub look0: [f32; 4],
    /// distortion, contour, angle, 0.
    pub look1: [f32; 4],
    /// The dent's contact (x, y) and directional push (x, y).
    pub dent0: [f32; 4],
    /// The liquid push's gain, 2σ² of the directional and the liquid blobs, 1 when a dent is bound.
    pub dent1: [f32; 4],
    /// The glow's point (x, y), its opacity, 1 when a glow is bound.
    pub glow0: [f32; 4],
    /// The glow's tint, 0.
    pub glow1: [f32; 4],
    /// The glow's two lobes: σ tight, σ wide, gain tight, gain wide.
    pub glow2: [f32; 4],
    /// The mode, the material, the inner shadow, 0.
    pub mode: [f32; 4],
    /// The cursor light: x, y, σ, amount (0: off).
    pub light: [f32; 4],
    /// The reflection's source box.
    pub src: [f32; 4],
    /// The reflection's occluder box.
    pub occ: [f32; 4],
    /// The reflection: σ, strength, 1 when bound, 1 when occluded by `occ`.
    pub refl: [f32; 4],
    /// A text's mask: its size in px and the box's offset into it, px.
    pub mask: [f32; 4],
    /// A text's own ink (straight RGBA; alpha 0: none).
    pub ink: [f32; 4],
}

impl Params {
    /// The uniforms for `ring` with its box at `origin` (device px), at `scale`, with the target's `opacity`, inside
    /// `clips` rounded clip groups.
    pub fn new(ring: &Ring, origin: [f32; 2], scale: f32, opacity: f32, clips: u32) -> Params {
        let l = &ring.look;
        let (dent0, dent1) = match ring.dent {
            Some(f) => (
                [f.center[0], f.center[1], f.push[0], f.push[1]],
                [f.liquid, f.s2b, f.s2l, 1.0],
            ),
            None => ([0.0; 4], [0.0, 1.0, 1.0, 0.0]),
        };
        let (glow0, glow1) = match ring.glow {
            Some(g) => (
                [g.point[0], g.point[1], g.opacity, 1.0],
                [g.tint[0], g.tint[1], g.tint[2], 0.0],
            ),
            None => ([0.0; 4], [0.0; 4]),
        };
        let light = ring
            .light
            .map_or([0.0; 4], |li| [li.at[0], li.at[1], li.sigma, li.amount]);
        let (src, occ, refl) = match ring.reflect {
            Some(r) => (
                r.source,
                r.occluder.unwrap_or([0.0; 4]),
                [
                    r.sigma,
                    r.strength,
                    1.0,
                    if r.occluder.is_some() { 1.0 } else { 0.0 },
                ],
            ),
            None => ([0.0; 4], [0.0; 4], [1.0, 0.0, 0.0, 0.0]),
        };
        let sig = hotspot::sigmas(ring.size);
        Params {
            origin,
            size: ring.size,
            scale: if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            },
            opacity: (super::finite(opacity) * l.opacity * ring.strength).clamp(0.0, 1.0),
            clips,
            radius: ring.corner(),
            ring: [ring.width, ring.time, ring.substrate(), 0.0],
            sheet: [
                ring.sheet.origin[0],
                ring.sheet.origin[1],
                ring.sheet.scale[0],
                ring.sheet.scale[1],
            ],
            tint: l.tint,
            back: l.back,
            look0: [l.repetition, l.softness, l.shift_red, l.shift_blue],
            look1: [l.distortion, l.contour, l.angle, 0.0],
            dent0,
            dent1,
            glow0,
            glow1,
            glow2: [sig[0], sig[1], hotspot::GAINS[0], hotspot::GAINS[1]],
            mode: [ring.mode.index(), l.material.index(), ring.inner, 0.0],
            light,
            src,
            occ,
            refl,
            mask: [1.0, 1.0, 0.0, 0.0],
            ink: ring.ink.unwrap_or([0.0; 4]),
        }
    }

    /// A text's mask: `size` px, the box's top left at `offset` px into it.
    pub fn with_mask(mut self, size: [f32; 2], offset: [f32; 2]) -> Params {
        self.mask = [size[0].max(1.0), size[1].max(1.0), offset[0], offset[1]];
        self
    }
}

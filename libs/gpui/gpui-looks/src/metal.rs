//! Liquid metal: an animated liquid-metal material for small elements (a badge, a pill, a button's rim), with a dent
//! that leans toward the pointer and a hotspot glow that rests on the ring's brightest point. After metal-fx (MIT,
//! Copyright (c) 2026 Jakub Antalik), whose material is Paper Shaders' `liquidMetal` (Apache-2.0, Copyright (c) Paper
//! Design, Inc.); both notices are in this crate's `LICENSE-metal-fx`.
//!
//! - [`MetalLook`]: the material's settings, with metal-fx's three presets ([`Alloy`]: chromatic, silver, gold) for
//!   a dark or a light ground, and [`MetalLook::tinted`], the palette hook (any colour as the colour-burn tint);
//! - [`MetalLook::sample`]: the material at a point of the sheet, the CPU twin of `metal_material` in [`MSL`] (the same
//!   simplex noise, stripe field, per-channel dispersion and colour burn, without the banding dither);
//! - [`Sheet`]: which window of metal-fx's one 140 x 40 sheet an element of a given size shows (every element samples
//!   the same sheet, as the web copies one canvas onto each instance);
//! - [`Ring`]: one element's frame (its box, its rim's width, the material's time, the dent's field and the glow), and
//!   [`Ring::pixel`], the twin of the shader's whole fragment; [`Params`]: its uniforms;
//! - [`dent`]: the pointer's dent (metal-fx's bend: a directional dent chasing a spring and a liquid push thinning
//!   the rim under the pointer), and [`dent::membrane`], the pointer seam;
//! - [`hotspot`]: the glow's tracker (the brightest of sixteen points round the rim, a dwell, a fade out and in).
//!
//! The shader is [`MSL`] (Metal, compiled from source on GPUI's own device by the components layer's painter,
//! `vulpine_gpui_components::metal`), so this crate takes no renderer dependency. Pure: no clock of its own (the caller passes
//! the material's time), nothing asks for a frame. No vulpine type.
//!
//! Two departures from the GLSL, both metal-fx's own (MetalFxShaders.metal): no derivative intrinsics (the stripes'
//! anti-aliasing width is a finite difference over one texel of the web's 192 px sheet), and the element's own shape
//! is the mask. One of this port's: no banding dither (an 8-bit window at badge size shows no bands, and the twin then
//! matches the GPU without a hash).

use vulpine_gpui_motion::easing::smoothstep;

pub mod dent;
pub mod frame;
pub mod hotspot;
pub mod mercury;

pub use frame::{Coverage, Light, Reflect};

/// The material's shader (Metal): `metal_vertex` + `metal_fragment`, one quad over an element's padded bounds.
pub const MSL: &str = include_str!("msl/metal.metal");

/// One texel of the web's sheet (96 px at a device scale of 2): the stripes' anti-aliasing step.
pub const TEXEL: f32 = 1.0 / 192.0;
/// The sheet every element crops (metal-fx's `MetalSheetMapping`), px.
pub const SHEET: [f32; 2] = [140.0, 40.0];

/// metal-fx's presets: one silver material that differs only in its colour-burn tint and dispersion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Alloy {
    /// A cool blue burn with the red and blue stripes split wide (metal-fx's default).
    #[default]
    Chromatic,
    /// Paper's material nearly untouched.
    Silver,
    /// A warm burn, a little slower.
    Gold,
    /// The metal family's liquid chrome (Mercury's material, [`mercury`]): cool platinum lobes, dark creases and a
    /// thin-film fringe, in place of metal-fx's stripes.
    Mercury,
}

impl Alloy {
    pub const ALL: [Alloy; 4] = [Alloy::Chromatic, Alloy::Silver, Alloy::Gold, Alloy::Mercury];

    pub fn id(self) -> &'static str {
        match self {
            Alloy::Chromatic => "chromatic",
            Alloy::Silver => "silver",
            Alloy::Gold => "gold",
            Alloy::Mercury => "mercury",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Alloy::Chromatic => "Chromatic",
            Alloy::Silver => "Silver",
            Alloy::Gold => "Gold",
            Alloy::Mercury => "Mercury",
        }
    }

    pub fn parse(id: &str) -> Option<Alloy> {
        Alloy::ALL.into_iter().find(|p| p.id() == id)
    }
}

/// Which ground the material sits on (the presets differ a little between them).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Ground {
    #[default]
    Dark,
    Light,
}

/// Which material a look draws: metal-fx's liquid metal (Paper's stripes) or the metal family's liquid chrome.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Material {
    #[default]
    LiquidMetal,
    Mercury,
}

impl Material {
    /// The shader's material index.
    pub fn index(self) -> f32 {
        match self {
            Material::LiquidMetal => 0.0,
            Material::Mercury => 1.0,
        }
    }
}

/// The material's settings (Paper's `liquidMetal` uniforms, metal-fx's `PresetMode`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MetalLook {
    /// The material drawn (the rest of the settings are liquid metal's; Mercury reads the tint and the speed).
    pub material: Material,
    /// The colour-burn tint, straight RGB, and its amount (the alpha is a blend weight, not an opacity).
    pub tint: [f32; 4],
    /// Composited under the material at its own alpha (transparent for a rim).
    pub back: [f32; 4],
    /// The clock's multiplier.
    pub speed: f32,
    /// Stripe density (1..10).
    pub repetition: f32,
    /// Stripe edge blur (0..1).
    pub softness: f32,
    /// The red and blue channels' dispersion (-1..1).
    pub shift_red: f32,
    pub shift_blue: f32,
    /// Simplex-noise warp over the stripe field (0..1).
    pub distortion: f32,
    /// How closely the pattern follows the sheet's edge (0..1).
    pub contour: f32,
    /// The pattern's drift direction, degrees.
    pub angle: f32,
    /// The material's overall opacity (metal-fx's `shaderOpacity`).
    pub opacity: f32,
}

/// `#rrggbbaa` as straight floats.
const fn rgba(v: u32) -> [f32; 4] {
    [
        ((v >> 24) & 0xff) as f32 / 255.0,
        ((v >> 16) & 0xff) as f32 / 255.0,
        ((v >> 8) & 0xff) as f32 / 255.0,
        (v & 0xff) as f32 / 255.0,
    ]
}

impl MetalLook {
    /// Paper's `fullScreenPreset` without its opaque backdrop: metal-fx's `BASE`.
    pub const BASE: MetalLook = MetalLook {
        material: Material::LiquidMetal,
        tint: [1.0, 1.0, 1.0, 0.0],
        back: [0.0; 4],
        speed: 1.0,
        repetition: 1.5,
        softness: 0.05,
        shift_red: 0.3,
        shift_blue: 0.3,
        distortion: 0.1,
        contour: 0.4,
        angle: 90.0,
        opacity: 1.0,
    };

    /// metal-fx's preset for a ground (src/engine/presets.ts).
    pub fn preset(preset: Alloy, ground: Ground) -> MetalLook {
        let base = MetalLook::BASE;
        match (preset, ground) {
            (Alloy::Chromatic, Ground::Dark) => MetalLook {
                tint: rgba(0x88cc_ff2e),
                shift_red: 0.75,
                shift_blue: 0.75,
                repetition: 2.0,
                softness: 0.09,
                ..base
            },
            (Alloy::Chromatic, Ground::Light) => MetalLook {
                tint: rgba(0x66b0_ff99),
                shift_red: 0.6,
                shift_blue: 0.6,
                ..base
            },
            (Alloy::Silver, Ground::Dark) => MetalLook {
                tint: rgba(0xffff_ff66),
                opacity: 0.88,
                ..base
            },
            (Alloy::Silver, Ground::Light) => MetalLook {
                tint: rgba(0xffff_ff40),
                ..base
            },
            (Alloy::Gold, Ground::Dark) => MetalLook {
                tint: rgba(0xffcc_55cc),
                speed: 0.85,
                opacity: 0.92,
                ..base
            },
            (Alloy::Gold, Ground::Light) => MetalLook {
                tint: rgba(0xf7d4_88aa),
                ..base
            },
            (Alloy::Mercury, Ground::Dark) => MetalLook {
                material: Material::Mercury,
                tint: rgba(0xc6d6_ee00),
                speed: 0.6,
                ..base
            },
            (Alloy::Mercury, Ground::Light) => MetalLook {
                material: Material::Mercury,
                tint: rgba(0xb4c4_dc00),
                speed: 0.6,
                ..base
            },
        }
    }

    /// The palette hook: the same material burnt toward `rgb` (straight, 0..1) by `amount` (0..1). A palette such as
    /// an orb's ramp tints the metal through this, so the material never depends on that palette's crate.
    pub fn tinted(self, rgb: [f32; 3], amount: f32) -> MetalLook {
        MetalLook {
            tint: [rgb[0], rgb[1], rgb[2], amount.clamp(0.0, 1.0)],
            ..self
        }
    }

    /// The material at `uv` (0..1 over the sheet, y down) at material time `time` (seconds, the speed applied),
    /// premultiplied RGBA: the twin of `metal_material` in [`MSL`].
    pub fn sample(&self, uv: [f32; 2], time: f32) -> [f32; 4] {
        match self.material {
            Material::LiquidMetal => material(self, uv, time),
            Material::Mercury => mercury::sample(self, uv, time),
        }
    }

    /// The material's luminance at `uv` (Rec. 709 weights over its premultiplied colour), what the glow hunts by.
    pub fn luminance(&self, uv: [f32; 2], time: f32) -> f32 {
        let c = self.sample(uv, time);
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }
}

impl Default for MetalLook {
    fn default() -> MetalLook {
        MetalLook::preset(Alloy::default(), Ground::default())
    }
}

/// Which window of the sheet an element shows: `uv = origin + p * scale` for a point `p` px in its box. A box no
/// bigger than the sheet (times `shader_scale`) shows that much of it, centred; a bigger one stretches it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    pub origin: [f32; 2],
    pub scale: [f32; 2],
}

impl Sheet {
    /// metal-fx's `MetalSheetMapping(size:shaderScale:)`.
    pub fn new(size: [f32; 2], shader_scale: f32) -> Sheet {
        let (w, h) = (size[0].max(1.0), size[1].max(1.0));
        let k = if shader_scale.is_finite() && shader_scale > 0.0 {
            shader_scale
        } else {
            1.0
        };
        let fx = (w / (SHEET[0] * k)).min(1.0);
        let fy = (h / (SHEET[1] * k)).min(1.0);
        Sheet {
            origin: [0.5 - 0.5 * fx, 0.5 - 0.5 * fy],
            scale: [fx / w, fy / h],
        }
    }

    pub fn uv(&self, p: [f32; 2]) -> [f32; 2] {
        [
            self.origin[0] + p[0] * self.scale[0],
            self.origin[1] + p[1] * self.scale[1],
        ]
    }
}

/// One element's metal for one frame: everything [`Ring::pixel`] and the shader read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    /// The element's box, px.
    pub size: [f32; 2],
    /// Its corner radius, px (clamped to half the shorter side: a pill).
    pub radius: f32,
    /// The metal rim's width, px; 0 fills the whole shape.
    pub width: f32,
    pub look: MetalLook,
    /// The material's clock, seconds (the look's speed applied by the caller: [`Ring::at`]).
    pub time: f32,
    pub sheet: Sheet,
    /// The pointer's dent this frame (none at rest).
    pub dent: Option<dent::Field>,
    /// The hotspot's glow this frame (none when off).
    pub glow: Option<hotspot::Glow>,
    /// A multiplier on the material's opacity (0..1).
    pub strength: f32,
    /// What the shader covers: a rim or fill (the box), a text's glyphs (a coverage mask) or a badge.
    pub mode: Coverage,
    /// metal-fx's inner shadow: a rim's soft shadow inside its inner edge, a text's shaded top edge (0..1).
    pub inner: f32,
    /// The cursor light (none when off).
    pub light: Option<Light>,
    /// A reflection: the material on these glyphs only as strongly as a metal element nearby lights them.
    pub reflect: Option<Reflect>,
    /// A text's own ink (straight RGBA) under the metal: a reflecting label is this ink where no metal lights it.
    pub ink: Option<[f32; 4]>,
}

impl Ring {
    /// Fraction of diffuse alloy beneath the reflection. On pill-sized rims a
    /// full black-to-white stripe can otherwise look like a gap in the outline.
    fn substrate(&self) -> f32 {
        if self.mode == Coverage::Rim && self.width > 0. {
            0.4 * compactness(self.size[1])
        } else {
            0.
        }
    }

    /// A rim `width` px wide round a box `size` px with corners of `radius`, at material time 0, no dent, no glow.
    pub fn new(size: [f32; 2], radius: f32, width: f32, look: MetalLook) -> Ring {
        Ring {
            size,
            radius,
            width: width.max(0.0),
            look,
            time: 0.0,
            sheet: Sheet::new(size, 1.0),
            dent: None,
            glow: None,
            strength: 1.0,
            mode: Coverage::Rim,
            inner: 0.0,
            light: None,
            reflect: None,
            ink: None,
        }
    }

    pub fn inked(mut self, ink: Option<[f32; 4]>) -> Ring {
        self.ink = ink;
        self
    }

    pub fn mode(mut self, mode: Coverage) -> Ring {
        self.mode = mode;
        self
    }

    pub fn inner(mut self, inner: f32) -> Ring {
        self.inner = inner.clamp(0.0, 1.0);
        self
    }

    pub fn lit(mut self, light: Option<Light>) -> Ring {
        self.light = light;
        self
    }

    pub fn reflecting(mut self, reflect: Option<Reflect>) -> Ring {
        self.reflect = reflect;
        self
    }

    /// The same ring at `seconds` on the element's clock (the look's speed applied).
    pub fn at(mut self, seconds: f64) -> Ring {
        self.time = (seconds * f64::from(self.look.speed)) as f32;
        self
    }

    pub fn dented(mut self, dent: Option<dent::Field>) -> Ring {
        self.dent = dent;
        self
    }

    pub fn glowing(mut self, glow: Option<hotspot::Glow>) -> Ring {
        self.glow = glow;
        self
    }

    /// The corner radius drawn (never past half the shorter side).
    pub fn corner(&self) -> f32 {
        self.radius
            .clamp(0.0, 0.5 * self.size[0].min(self.size[1]).max(0.0))
    }

    /// How far past the box the ring may draw, px: the dent's reach and the glow's wide lobe.
    pub fn pad(&self) -> f32 {
        let dent = self.dent.map_or(0.0, |f| f.reach);
        let glow = self
            .glow
            .map_or(0.0, |_| 3.0 * hotspot::sigmas(self.size)[1]);
        (dent.max(glow) + 1.0).ceil()
    }

    /// A badge's pixel (metal-fx's MetalBadge): the material at 80 % over a white pill, a clean white core under the
    /// label, the white inner glow toward the edge, then the light and the glow.
    fn badge(&self, p: [f32; 2], q: [f32; 2], scale: f32) -> [f32; 4] {
        let s = if scale > 0.0 { scale } else { 1.0 };
        let r = self.corner();
        let edge = rounded_box(q, self.size, r);
        let cover = (0.5 - edge * s).clamp(0.0, 1.0);
        if cover <= 0.0 {
            return [0.0; 4];
        }
        let m = self.look.sample(self.sheet.uv(q), self.time);
        let k = 0.8 * (self.look.opacity * self.strength).clamp(0.0, 1.0);
        let e = (((q[0] - 0.5 * self.size[0]) / (0.49 * self.size[0])).powi(2)
            + ((q[1] - 0.5 * self.size[1]) / (0.49 * self.size[1])).powi(2))
        .sqrt();
        let core = 0.94 * (1.0 - smoothstep(0.46, 1.46, e));
        let glow = 0.41 * (edge / 4.0).exp().min(1.0);
        let mut out = [0.0f32; 4];
        for c in 0..3 {
            let over = m[c] * k + (1.0 - m[3] * k);
            let cored = over + (1.0 - over) * core;
            out[c] = (cored + (1.0 - cored) * glow) * cover;
        }
        out[3] = cover;
        frame::finish(self, p, q, scale, &mut out);
        out
    }

    /// The text twin: the pixel at `p` over glyphs whose coverage `cov` reads (px in the box): the material inside
    /// the glyphs, their top edge shaded and their bottom edge lit by the inner shadow, then the light and the
    /// reflection.
    pub fn pixel_masked(
        &self,
        p: [f32; 2],
        _scale: f32,
        cov: &dyn Fn([f32; 2]) -> f32,
    ) -> [f32; 4] {
        let c = cov(p).clamp(0.0, 1.0);
        let mut out = [0.0f32; 4];
        if c > 0.0 {
            let m = self.look.sample(self.sheet.uv(p), self.time);
            let k = c * (self.look.opacity * self.strength).clamp(0.0, 1.0);
            out = m.map(|v| v * k);
            let above = cov([p[0], p[1] - 1.0]).clamp(0.0, 1.0);
            let below = cov([p[0], p[1] + 1.0]).clamp(0.0, 1.0);
            let shade = 1.0 - 0.8 * self.inner * (c - above).max(0.0);
            let lift = 0.25 * self.inner * (c - below).max(0.0);
            for ch in out.iter_mut().take(3) {
                *ch = *ch * shade + lift * k;
            }
        }
        if let Some(light) = self.light {
            let g = light.gain(p) * 0.8;
            for ch in 0..3 {
                out[ch] += out[3] * g;
            }
        }
        if let Some(r) = self.reflect {
            let w = r.weight(p);
            let ink = self.ink.unwrap_or([0.0; 4]);
            let base = [
                ink[0] * ink[3] * c,
                ink[1] * ink[3] * c,
                ink[2] * ink[3] * c,
                ink[3] * c,
            ];
            for ch in 0..4 {
                out[ch] = base[ch] + (out[ch] - base[ch]) * w;
            }
        }
        out
    }

    /// The material's premultiplied colour at `p` (px in the box) with the rim's coverage at a device `scale`, plus
    /// the glow added as light (alpha untouched): the twin of `metal_fragment`, before the rounded clips.
    pub fn pixel(&self, p: [f32; 2], scale: f32) -> [f32; 4] {
        let q = match self.dent {
            Some(f) => {
                let d = f.displacement(p);
                [p[0] - d[0], p[1] - d[1]]
            }
            None => p,
        };
        if self.mode == Coverage::Badge {
            return self.badge(p, q, scale);
        }
        let cover = self.cover(q, scale);
        let mut out = [0.0f32; 4];
        if cover > 0.0 {
            let m = self.look.sample(self.sheet.uv(q), self.time);
            let k = cover * (self.look.opacity * self.strength).clamp(0.0, 1.0);
            let diffuse = self.substrate();
            out = m.map(|c| c * k);
            for (v, tint) in out[..3].iter_mut().zip(self.look.tint) {
                *v = mix(*v, 0.55 * tint * m[3] * k, diffuse);
            }
        }
        frame::finish(self, p, q, scale, &mut out);
        if let Some(g) = self.glow {
            let add = g.at(p, self.size);
            for c in 0..3 {
                out[c] += add[c];
            }
        }
        out
    }

    /// The rim's coverage at `q` (px in the box): inside the outer rounded box, outside the inner one, one device
    /// pixel of anti-aliasing.
    pub fn cover(&self, q: [f32; 2], scale: f32) -> f32 {
        let s = if scale > 0.0 { scale } else { 1.0 };
        let r = self.corner();
        let outer = rounded_box(q, self.size, r);
        let mut c = (0.5 - outer * s).clamp(0.0, 1.0);
        if self.width > 0.0 {
            let w = self.width;
            let inner = rounded_box(
                [q[0] - w, q[1] - w],
                [
                    (self.size[0] - 2.0 * w).max(0.0),
                    (self.size[1] - 2.0 * w).max(0.0),
                ],
                (r - w).max(0.0),
            );
            c *= (0.5 + inner * s).clamp(0.0, 1.0);
        }
        c
    }
}

/// Small control optics take over gradually between 40 and 24 points.
pub fn compactness(height: f32) -> f32 {
    ((40. - height) / 16.).clamp(0., 1.)
}

/// The signed distance from `q` to a box at the origin `size` px with corners of `r` (negative inside).
pub fn rounded_box(q: [f32; 2], size: [f32; 2], r: f32) -> f32 {
    let half = [size[0] * 0.5, size[1] * 0.5];
    let d = [
        (q[0] - half[0]).abs() - (half[0] - r),
        (q[1] - half[1]).abs() - (half[1] - r),
    ];
    let outside = (d[0].max(0.0).powi(2) + d[1].max(0.0).powi(2)).sqrt();
    outside + d[0].max(d[1]).min(0.0) - r
}

pub use frame::Params;

pub(crate) fn finite(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

// ---- The material: Paper's liquidMetal as metal-fx's MSL port has it, line for line with metal_material. ----

const PI: f32 = std::f32::consts::PI;

fn fmod(x: f32, y: f32) -> f32 {
    x - y * (x / y).floor()
}

fn fract(x: f32) -> f32 {
    x - x.floor()
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a * (1.0 - t) + b * t
}

/// metal-fx's `mfx_ss`: a smoothstep that never divides by zero.
fn ss(e0: f32, e1: f32, x: f32) -> f32 {
    smoothstep(e0, e1.max(e0 + 1e-6), x)
}

fn permute(x: f32) -> f32 {
    fmod((x * 34.0 + 1.0) * x, 289.0)
}

/// 2D simplex noise (Ashima Arts / Ian McEwan's, as Paper uses it).
fn snoise(v: [f32; 2]) -> f32 {
    const C: [f32; 4] = [0.211_324_87, 0.366_025_42, -0.577_350_26, 0.024_390_243];
    let dv = (v[0] + v[1]) * C[1];
    let mut i = [(v[0] + dv).floor(), (v[1] + dv).floor()];
    let di = (i[0] + i[1]) * C[0];
    let x0 = [v[0] - i[0] + di, v[1] - i[1] + di];
    let i1 = if x0[0] > x0[1] {
        [1.0, 0.0]
    } else {
        [0.0, 1.0]
    };
    let x12 = [
        x0[0] + C[0] - i1[0],
        x0[1] + C[0] - i1[1],
        x0[0] + C[2],
        x0[1] + C[2],
    ];
    i = [fmod(i[0], 289.0), fmod(i[1], 289.0)];
    let p = [
        permute(permute(i[1]) + i[0]),
        permute(permute(i[1] + i1[1]) + i[0] + i1[0]),
        permute(permute(i[1] + 1.0) + i[0] + 1.0),
    ];
    let dots = [
        x0[0] * x0[0] + x0[1] * x0[1],
        x12[0] * x12[0] + x12[1] * x12[1],
        x12[2] * x12[2] + x12[3] * x12[3],
    ];
    let mut m = dots.map(|d| (0.5 - d).max(0.0));
    m = m.map(|v| {
        let v2 = v * v;
        v2 * v2
    });
    let x = p.map(|p| 2.0 * fract(p * C[3]) - 1.0);
    let h = x.map(|x| x.abs() - 0.5);
    let ox = x.map(|x| (x + 0.5).floor());
    let a0 = [x[0] - ox[0], x[1] - ox[1], x[2] - ox[2]];
    for k in 0..3 {
        m[k] *= 1.792_842_9 - 0.853_734_7 * (a0[k] * a0[k] + h[k] * h[k]);
    }
    let g = [
        a0[0] * x0[0] + h[0] * x0[1],
        a0[1] * x12[0] + h[1] * x12[1],
        a0[2] * x12[2] + h[2] * x12[3],
    ];
    130.0 * (m[0] * g[0] + m[1] * g[1] + m[2] * g[2])
}

/// One channel of the stripe field, with the colour-burn tint.
#[allow(clippy::too_many_arguments)]
fn color_changes(
    c1: f32,
    c2: f32,
    stripe: f32,
    w: [f32; 3],
    blur: f32,
    bump: f32,
    tint: f32,
    amount: f32,
) -> f32 {
    let blur = blur.max(1e-5);
    let mut ch = mix(c2, c1, ss(0.0, 2.0 * blur, stripe));
    let mut border = w[0];
    ch = mix(ch, c2, ss(border, border + 2.0 * blur, stripe));
    border = w[0] + 0.4 * (1.0 - bump) * w[1];
    ch = mix(ch, c1, ss(border, border + 2.0 * blur, stripe));
    border = w[0] + 0.5 * (1.0 - bump) * w[1];
    ch = mix(ch, c2, ss(border, border + 2.0 * blur, stripe));
    border = w[0] + w[1];
    ch = mix(ch, c1, ss(border, border + 2.0 * blur, stripe));
    let gradient_t = (stripe - w[0] - w[1]) / w[2];
    let gradient = mix(c1, c2, ss(0.0, 1.0, gradient_t));
    ch = mix(ch, gradient, ss(border, border + 0.5 * blur, stripe));
    mix(ch, 1.0 - ((1.0 - ch) / tint.max(0.0001)).min(1.0), amount)
}

#[derive(Clone, Copy)]
struct Field {
    direction: f32,
    bump: f32,
    edge: f32,
    diag_bl: f32,
    diag_tl: f32,
}

/// Everything that depends on uv, up to the stripe's fract.
fn field(
    uv: [f32; 2],
    t: f32,
    noise: f32,
    cw: f32,
    contour: f32,
    distortion: f32,
    angle: f32,
) -> Field {
    let uvc = [uv[0].clamp(0.0, 1.0), uv[1].clamp(0.0, 1.0)];
    let mask = [uvc[0].min(1.0 - uvc[0]), uvc[1].min(1.0 - uvc[1])];
    let mask_x = ss(0.0, 0.5, mask[0]).powf(0.25);
    let mask_y = ss(0.0, 0.5, mask[1]).powf(0.25);
    let mut edge = (1.0 - mask_x * mask_y).clamp(0.0, 1.0);
    const FW_E: f32 = 0.002;
    edge = mix(ss(0.9 - 2.0 * FW_E, 0.9, edge), edge, ss(0.0, 0.4, contour));
    edge *= 1.2;

    let a = (-angle + 70.0) * PI / 180.0;
    let (sin_a, cos_a) = a.sin_cos();
    let r = [uv[0] - 0.5, uv[1] - 0.5];
    let rotated = [
        r[0] * cos_a - r[1] * sin_a + 0.5,
        r[0] * sin_a + r[1] * cos_a + 0.5,
    ];
    let diag_bl = rotated[0] - rotated[1];
    let diag_tl = rotated[0] + rotated[1];

    let g = [uv[0] - 0.5, uv[1] - 0.5];
    let dist = (g[0] * g[0] + (g[1] + 0.2 * diag_bl).powi(2)).sqrt();
    // mfx_rotate: float2x2(c, s, -s, c) * uv, column-major: x' = c x - s y.
    let th = (0.25 - 0.2 * diag_bl) * PI;
    let (sin_t, cos_t) = th.sin_cos();
    let mut direction = cos_t * g[0] - sin_t * g[1];

    let uy = uvc[1].max(0.0);
    let mut bump = 1.0 - (1.8 * dist).powf(1.2);
    bump *= uy.powf(0.3);

    edge += (1.0 - edge) * distortion * noise;

    direction += diag_bl;
    let s_e = ss(0.0, 1.0, edge);
    direction -= 2.0 * noise * diag_bl * (s_e * (1.0 - s_e));
    let c51 = ss(0.5, 1.0, contour);
    direction *= mix(1.0, 1.0 - edge, c51);
    direction -= 1.7 * edge * c51;
    direction += 0.2 * contour.powi(4) * (1.0 - s_e);

    bump *= uy.powf(0.1).clamp(0.3, 1.0);
    direction *= 0.1 + (1.1 - edge) * bump;

    direction *= 0.4 + 0.6 * (1.0 - ss(0.5, 1.0, edge));
    direction += 0.18 * (ss(0.1, 0.2, uv[1]) * (1.0 - ss(0.2, 0.4, uv[1])));
    direction += 0.03 * (ss(0.1, 0.2, 1.0 - uv[1]) * (1.0 - ss(0.2, 0.4, 1.0 - uv[1])));

    direction *= 0.5 + 0.5 * uv[1] * uv[1];
    direction *= cw;
    direction -= t;

    Field {
        direction,
        bump,
        edge,
        diag_bl,
        diag_tl,
    }
}

/// The material at `uv`, premultiplied (`metal_material`).
fn material(l: &MetalLook, uv: [f32; 2], time: f32) -> [f32; 4] {
    let t = 0.3 * (time + 2.8);
    let cw = l.repetition * 2.0;
    let noise = snoise([uv[0] - t, uv[1] - t]);
    let f = field(uv, t, noise, cw, l.contour, l.distortion, l.angle);
    let fx = field(
        [uv[0] + TEXEL, uv[1]],
        t,
        noise,
        cw,
        l.contour,
        l.distortion,
        l.angle,
    );
    let fy = field(
        [uv[0], uv[1] + TEXEL],
        t,
        noise,
        cw,
        l.contour,
        l.distortion,
        l.angle,
    );
    let fw = (fx.direction - f.direction).abs() + (fy.direction - f.direction).abs();
    let (edge, bump, direction, diag_bl) = (f.edge, f.bump, f.direction, f.diag_bl);

    // The full-fill opacity: only the sheet's outermost sliver reaches .9.
    const FW_E: f32 = 0.002;
    let uvc = [uv[0].clamp(0.0, 1.0), uv[1].clamp(0.0, 1.0)];
    let mask = [uvc[0].min(1.0 - uvc[0]), uvc[1].min(1.0 - uvc[1])];
    let raw_edge =
        (1.0 - ss(0.0, 0.5, mask[0]).powf(0.25) * ss(0.0, 0.5, mask[1]).powf(0.25)).clamp(0.0, 1.0);
    let mut opacity = 1.0 - ss(0.9 - 2.0 * FW_E, 0.9, raw_edge);

    let color1 = [0.98, 0.98, 1.0];
    let color2 = [0.1, 0.1, 0.1 + 0.1 * ss(0.7, 1.3, f.diag_tl)];

    let thin1 = 0.12 / cw * (1.0 - 0.4 * bump);
    let thin2 = 0.07 / cw * (1.0 + 0.4 * bump);
    let wide = 1.0 - thin1 - thin2;
    let mut w = [cw * thin1, cw * thin2, wide];

    let dispersion = (1.0 - bump).clamp(0.0, 1.0);
    let mut d_r = dispersion;
    d_r += 0.03 * bump * noise;
    d_r += 5.0
        * (ss(-0.1, 0.2, uv[1]) * (1.0 - ss(0.1, 0.5, uv[1])))
        * (ss(0.4, 0.6, bump) * (1.0 - ss(0.4, 1.0, bump)));
    d_r -= diag_bl;
    let mut d_b = dispersion * 1.3;
    d_b += (ss(0.0, 0.4, uv[1]) * (1.0 - ss(0.1, 0.8, uv[1])))
        * (ss(0.4, 0.6, bump) * (1.0 - ss(0.4, 0.8, bump)));
    d_b -= 0.2 * edge;
    d_r *= l.shift_red / 20.0;
    d_b *= l.shift_blue / 20.0;

    let blur = l.softness / 15.0;
    w[1] -= 0.02 * ss(0.0, 1.0, edge + bump);

    let tint = l.tint;
    let r = color_changes(
        color1[0],
        color2[0],
        fract(direction + d_r),
        w,
        blur + fw,
        bump,
        tint[0],
        tint[3],
    );
    let g = color_changes(
        color1[1],
        color2[1],
        fract(direction),
        w,
        blur + fw,
        bump,
        tint[1],
        tint[3],
    );
    let b = color_changes(
        color1[2],
        color2[2],
        fract(direction - d_b),
        w,
        blur + fw,
        bump,
        tint[2],
        tint[3],
    );

    let back = l.back;
    let mut color = [r * opacity, g * opacity, b * opacity];
    for c in 0..3 {
        color[c] += back[c] * back[3] * (1.0 - opacity);
    }
    opacity += back[3] * (1.0 - opacity);
    [color[0], color[1], color[2], opacity]
}

/// The sheet's own opacity at `uv` (the full-fill mask alone): 0 on its outermost sliver, 1 inside.
pub fn sheet_opacity(uv: [f32; 2]) -> f32 {
    MetalLook {
        back: [0.0; 4],
        ..MetalLook::BASE
    }
    .sample(uv, 0.0)[3]
}

#[cfg(test)]
#[path = "metal_tests.rs"]
mod tests;

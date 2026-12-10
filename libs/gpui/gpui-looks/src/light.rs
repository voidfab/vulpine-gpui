//! Light on one element: a bloom, a phosphor persistence and a CRT raster drawn by the GPU over just one element's
//! bounds, in GPUI's own frame, while the element's crisp core (its glyphs, its cells) is painted by GPUI on top.
//!
//! The light is described, not captured: an element names its lit marks as [`Emitter`]s (bars, discs, arc bands) and
//! the GPU sums each one's Gaussian blur in closed form at every pixel, so no pass reads the frame back and no
//! renderer patch is needed:
//!
//! - a bar (any rotated box: a lit cell, a stroke, a glyph's stem) blurred by a Gaussian is the product of two
//!   blurred box profiles, `½(erf((t+h)/√2σ) − erf((t−h)/√2σ))` across and along, which is exact;
//! - an arc band's blur is the same profile across the band times one along its length (measured as arc length at
//!   its radius), which is exact for a straight band and close for a curved one;
//! - a disc's is its edge's erfc profile, capped by the Gaussian of equal energy so a small disc stays faint.
//!
//! Blur is linear, so a run split into pieces (a ramp in two colors, a row of cells) sums to the blur of the whole.
//! The kernel is two lobes ([`Bloom`]: a tight one that reads as the mark's halo and a wide one that reads as light
//! in the glass), a [`Scanlines`] darkens the glow along scanlines (never the core, which GPUI paints after), and a
//! [`Trail`] keeps what the marks lit a moment ago, decaying with the element's own clock (phosphor persistence).
//!
//! This module is the CPU half and runs on every target: the emitters, their packing into the shader's uniforms, the
//! kernel, a CPU twin of the shader's sum ([`Light::radiance`], the tests' reference) and glyph skeletons for a hero
//! figure's light ([`glyph`]). The shader is [`MSL`] (Metal, compiled from source on GPUI's own device); the painter
//! that draws it in GPUI's pass is the components layer's (`vulpine_gpui_components::light`, on the in-frame GPU painter every kit
//! window links), so this crate takes no renderer dependency. No vulpine type.
//!
//! The error function is Abramowitz and Stegun's 7.1.26 (|error| < 1.5e-7), the same polynomial on both sides.

use gpui::Rgba;

/// The emitters one light draws at most (the uniforms travel in a 4 KB `setFragmentBytes`).
pub const MAX_EMITTERS: usize = 48;
/// Floats per packed emitter (four `float4`).
pub const EMITTER_FLOATS: usize = 16;
/// How far past its marks a light reaches, in multiples of the wide lobe's σ (the kernel's tail past it is under
/// 1.2 % of its peak).
pub const REACH: f32 = 3.0;

/// One lit mark, in px from the light's box (the bounds it is painted over), with its color and its gain (1: a mark
/// at full light).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Emitter {
    /// A box from `a` to `b` along its axis, `half_width` px either side of it: a lit cell, a stroke, a stem.
    Bar {
        a: [f32; 2],
        b: [f32; 2],
        half_width: f32,
        color: Rgba,
        gain: f32,
    },
    /// A filled circle.
    Disc {
        center: [f32; 2],
        radius: f32,
        color: Rgba,
        gain: f32,
    },
    /// A band `half_width` px either side of a circle of `radius` round `center`, from angle `from` to `to` (radians,
    /// clockwise from 3 o'clock on a y-down screen, `to` > `from`), its color running from `colors[0]` to `colors[1]`.
    Arc {
        center: [f32; 2],
        radius: f32,
        half_width: f32,
        from: f32,
        to: f32,
        colors: [Rgba; 2],
        gain: f32,
    },
}

impl Emitter {
    /// An axis-aligned box (`x`, `y`, `w`, `h`), as a bar along its longer side.
    pub fn rect(x: f32, y: f32, w: f32, h: f32, color: Rgba) -> Emitter {
        let (w, h) = (w.max(0.0), h.max(0.0));
        if w >= h {
            Emitter::Bar {
                a: [x, y + h / 2.0],
                b: [x + w, y + h / 2.0],
                half_width: h / 2.0,
                color,
                gain: 1.0,
            }
        } else {
            Emitter::Bar {
                a: [x + w / 2.0, y],
                b: [x + w / 2.0, y + h],
                half_width: w / 2.0,
                color,
                gain: 1.0,
            }
        }
    }

    /// A stroke `width` px wide from `a` to `b`, square-ended.
    pub fn segment(a: [f32; 2], b: [f32; 2], width: f32, color: Rgba) -> Emitter {
        Emitter::Bar {
            a,
            b,
            half_width: width.max(0.0) / 2.0,
            color,
            gain: 1.0,
        }
    }

    pub fn disc(x: f32, y: f32, radius: f32, color: Rgba) -> Emitter {
        Emitter::Disc {
            center: [x, y],
            radius: radius.max(0.0),
            color,
            gain: 1.0,
        }
    }

    /// An arc band `width` px wide.
    pub fn arc(
        center: [f32; 2],
        radius: f32,
        width: f32,
        from: f32,
        to: f32,
        colors: [Rgba; 2],
    ) -> Emitter {
        let (from, to) = if to >= from { (from, to) } else { (to, from) };
        Emitter::Arc {
            center,
            radius: radius.max(0.0),
            half_width: width.max(0.0) / 2.0,
            from,
            to,
            colors,
            gain: 1.0,
        }
    }

    /// The same mark at `gain` (0: dark, 1: full light; more is brighter than its color).
    pub fn gain(mut self, g: f32) -> Emitter {
        let g = if g.is_finite() { g.max(0.0) } else { 0.0 };
        match &mut self {
            Emitter::Bar { gain, .. } | Emitter::Disc { gain, .. } | Emitter::Arc { gain, .. } => {
                *gain = g
            }
        }
        self
    }

    /// The same mark moved by (`dx`, `dy`).
    pub fn offset(mut self, dx: f32, dy: f32) -> Emitter {
        match &mut self {
            Emitter::Bar { a, b, .. } => {
                *a = [a[0] + dx, a[1] + dy];
                *b = [b[0] + dx, b[1] + dy];
            }
            Emitter::Disc { center, .. } | Emitter::Arc { center, .. } => {
                *center = [center[0] + dx, center[1] + dy];
            }
        }
        self
    }

    /// The mark's own box (`x0`, `y0`, `x1`, `y1`), before any blur.
    pub fn extent(&self) -> [f32; 4] {
        match *self {
            Emitter::Bar {
                a, b, half_width, ..
            } => {
                // A square-ended box: its four corners, `half_width` either side of the axis.
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = (dx * dx + dy * dy).sqrt();
                let (nx, ny) = if len > 1e-6 {
                    (-dy / len * half_width, dx / len * half_width)
                } else {
                    (0.0, half_width)
                };
                let xs = [a[0] + nx, a[0] - nx, b[0] + nx, b[0] - nx];
                let ys = [a[1] + ny, a[1] - ny, b[1] + ny, b[1] - ny];
                [
                    xs.iter().copied().fold(f32::INFINITY, f32::min),
                    ys.iter().copied().fold(f32::INFINITY, f32::min),
                    xs.iter().copied().fold(f32::NEG_INFINITY, f32::max),
                    ys.iter().copied().fold(f32::NEG_INFINITY, f32::max),
                ]
            }
            Emitter::Disc { center, radius, .. } => [
                center[0] - radius,
                center[1] - radius,
                center[0] + radius,
                center[1] + radius,
            ],
            Emitter::Arc {
                center,
                radius,
                half_width,
                ..
            } => {
                let r = radius + half_width;
                [center[0] - r, center[1] - r, center[0] + r, center[1] + r]
            }
        }
    }

    /// The sixteen floats the shader reads, positions at `scale` (device px per px): `(kind, x, y, p0)`,
    /// `(p1, p2, p3, 0)`, the first color with the gain in its alpha, the second color.
    pub fn pack(&self) -> [f32; EMITTER_FLOATS] {
        let rgb = |c: Rgba| [finite(c.r), finite(c.g), finite(c.b)];
        match *self {
            Emitter::Bar {
                a,
                b,
                half_width,
                color,
                gain,
            } => {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = (dx * dx + dy * dy).sqrt();
                let (ux, uy) = if len > 1e-6 {
                    (dx / len, dy / len)
                } else {
                    (1.0, 0.0)
                };
                let c = rgb(color);
                [
                    0.0,
                    (a[0] + b[0]) / 2.0,
                    (a[1] + b[1]) / 2.0,
                    ux,
                    uy,
                    len / 2.0,
                    half_width,
                    0.0,
                    c[0],
                    c[1],
                    c[2],
                    gain,
                    c[0],
                    c[1],
                    c[2],
                    0.0,
                ]
            }
            Emitter::Disc {
                center,
                radius,
                color,
                gain,
            } => {
                let c = rgb(color);
                [
                    1.0, center[0], center[1], radius, 0.0, 0.0, 0.0, 0.0, c[0], c[1], c[2], gain,
                    c[0], c[1], c[2], 0.0,
                ]
            }
            Emitter::Arc {
                center,
                radius,
                half_width,
                from,
                to,
                colors,
                gain,
            } => {
                let (c0, c1) = (rgb(colors[0]), rgb(colors[1]));
                [
                    2.0,
                    center[0],
                    center[1],
                    radius,
                    half_width,
                    (from + to) / 2.0,
                    (to - from) / 2.0,
                    0.0,
                    c0[0],
                    c0[1],
                    c0[2],
                    gain,
                    c1[0],
                    c1[1],
                    c1[2],
                    0.0,
                ]
            }
        }
    }
}

fn finite(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

/// The kernel: two Gaussian lobes, their σ in px and their gains.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bloom {
    /// The halo hugging the mark.
    pub tight: f32,
    pub tight_gain: f32,
    /// The light in the glass round it.
    pub wide: f32,
    pub wide_gain: f32,
}

impl Bloom {
    /// A lit cell's or a bar's light: a close halo and a faint spill.
    pub const CELL: Bloom = Bloom {
        tight: 1.2,
        tight_gain: 0.42,
        wide: 3.6,
        wide_gain: 0.22,
    };
    /// A hero figure's: the strokes' halo and a glow in the glass about a stroke's width out.
    pub const FIGURE: Bloom = Bloom {
        tight: 2.0,
        tight_gain: 0.30,
        wide: 6.5,
        wide_gain: 0.20,
    };
    /// A point source's (a core): a hot centre and a wide soft spill.
    pub const CORE: Bloom = Bloom {
        tight: 3.0,
        tight_gain: 0.85,
        wide: 11.0,
        wide_gain: 0.45,
    };

    /// The kernel with both gains times `k`.
    pub fn times(self, k: f32) -> Bloom {
        let k = if k.is_finite() { k.max(0.0) } else { 0.0 };
        Bloom {
            tight_gain: self.tight_gain * k,
            wide_gain: self.wide_gain * k,
            ..self
        }
    }

    /// How far past a mark this kernel reaches, px.
    pub fn reach(&self) -> f32 {
        REACH * self.tight.max(self.wide).max(0.0)
    }
}

/// Scanlines through the glow (a CRT's raster), on the window's own rows so every element's lines line up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scanlines {
    /// px from one dark line to the next.
    pub pitch: f32,
    /// How dark a line goes (0: none, 1: black).
    pub depth: f32,
}

impl Scanlines {
    /// The phosphor default: a 3 px raster, the glow 45 % darker on the line.
    pub const CRT: Scanlines = Scanlines {
        pitch: 3.0,
        depth: 0.45,
    };

    /// The raster's multiplier at window row `y` (px): 1 between lines, `1 - depth` on one.
    pub fn at(&self, y: f32) -> f32 {
        if !(self.pitch >= 1.0 && self.depth > 0.0) {
            return 1.0;
        }
        let wave = 0.5 + 0.5 * (std::f32::consts::TAU * y / self.pitch).cos();
        1.0 - self.depth.clamp(0.0, 1.0) * wave
    }
}

/// Phosphor persistence: what the marks lit, held and decaying (`exp(-dt / tau)`) on the element's own clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trail {
    /// The decay's time constant, seconds.
    pub tau: f32,
    /// The held light's share when composited.
    pub gain: f32,
    /// The blur the held marks are written with, px (small: the ghost keeps the mark's shape).
    pub sigma: f32,
}

impl Trail {
    /// A short-persistence phosphor (P31-like): a ghost that is gone in about a third of a second.
    pub const P31: Trail = Trail {
        tau: 0.09,
        gain: 0.55,
        sigma: 1.4,
    };
    /// A soft one for a figure that rolls: the old digits' glow lingers as the new ones come.
    pub const FIGURE: Trail = Trail {
        tau: 0.12,
        gain: 0.65,
        sigma: 3.0,
    };

    /// The held light's share after `dt` seconds.
    pub fn decay(&self, dt: f64) -> f32 {
        if !(dt.is_finite() && dt > 0.0) || self.tau <= 0.0 {
            return if dt == 0.0 { 1.0 } else { 0.0 };
        }
        (-dt / f64::from(self.tau)).exp() as f32
    }

    /// Past this gap (seconds) a trail starts afresh (the element was at rest, or its clock jumped).
    pub const GAP: f64 = 0.5;
}

/// One element's light: what one GPU paint draws over the element's bounds. Coordinates are px from the bounds'
/// top-left corner (the painter scales them to device px).
#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub emitters: Vec<Emitter>,
    pub bloom: Bloom,
    pub raster: Option<Scanlines>,
    /// `Some` while the element moves: its marks' history is kept and decays. `None` at rest (nothing held).
    pub trail: Option<Trail>,
    /// Which element's history this is (stable across frames; unique per window).
    pub key: u64,
    /// The element's clock, seconds (what the trail decays by).
    pub time: f64,
}

impl Light {
    /// `emitters` under `bloom`, no raster and no trail.
    pub fn new(emitters: Vec<Emitter>, bloom: Bloom) -> Light {
        Light {
            emitters,
            bloom,
            raster: None,
            trail: None,
            key: 0,
            time: 0.0,
        }
    }

    pub fn raster(mut self, raster: Scanlines) -> Light {
        self.raster = Some(raster);
        self
    }

    /// Keep a trail under `key`, at the element's clock `time` (seconds).
    pub fn trail(mut self, trail: Trail, key: u64, time: f64) -> Light {
        self.trail = Some(trail);
        self.key = key;
        self.time = time;
        self
    }

    /// Every emitter moved by (`dx`, `dy`): from a mark's box into the light's (padded) box.
    pub fn offset(mut self, dx: f32, dy: f32) -> Light {
        for e in &mut self.emitters {
            *e = e.offset(dx, dy);
        }
        self
    }

    /// How far the light spills past its marks, px: pad a mark's bounds by this to paint it.
    pub fn pad(&self) -> f32 {
        let trail = self.trail.map_or(0.0, |t| REACH * t.sigma);
        self.bloom.reach().max(trail).ceil()
    }

    /// The emitters the shader gets: the first [`MAX_EMITTERS`] with any light, packed.
    pub fn packed(&self) -> Vec<[f32; EMITTER_FLOATS]> {
        self.emitters
            .iter()
            .filter(|e| e.pack()[11] > 0.0)
            .take(MAX_EMITTERS)
            .map(Emitter::pack)
            .collect()
    }

    /// Whether this light draws anything.
    pub fn is_dark(&self) -> bool {
        self.packed().is_empty()
            || (self.bloom.tight_gain <= 0.0 && self.bloom.wide_gain <= 0.0 && self.trail.is_none())
    }

    /// The light the shader adds at (`x`, `y`) px in the light's box, before the raster, opacity and clip: the CPU
    /// twin of `light_glow` in [`MSL`] (the GPU sums the same terms with the same error function).
    pub fn radiance(&self, x: f32, y: f32) -> [f32; 3] {
        let mut out = [0.0f32; 3];
        for e in self.packed() {
            let (color, g) = glow_of(&e, x, y, &self.bloom);
            for c in 0..3 {
                out[c] += color[c] * g;
            }
        }
        out
    }

    /// A trail's emission at (`x`, `y`): the marks blurred by the trail's σ only (what the history is written with).
    pub fn emission(&self, x: f32, y: f32) -> [f32; 3] {
        let Some(trail) = self.trail else {
            return [0.0; 3];
        };
        let kernel = Bloom {
            tight: trail.sigma,
            tight_gain: 1.0,
            wide: trail.sigma,
            wide_gain: 0.0,
        };
        let mut out = [0.0f32; 3];
        for e in self.packed() {
            let (color, g) = glow_of(&e, x, y, &kernel);
            for c in 0..3 {
                out[c] += color[c] * g;
            }
        }
        out
    }
}

/// The shader's uniforms (MSL `LightParams`), in the order and alignment the shader declares.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Params {
    /// The light's box, device px in the target.
    pub origin: [f32; 2],
    /// The box's size, px.
    pub size: [f32; 2],
    pub scale: f32,
    pub opacity: f32,
    pub count: u32,
    pub clips: u32,
    /// σ tight, σ wide, gain tight, gain wide.
    pub lobes: [f32; 4],
    /// pitch, depth, 1 when a trail is bound, the trail's composite gain.
    pub raster: [f32; 4],
    /// The trail's σ, its decay this step, 0, 0.
    pub trail: [f32; 4],
}

impl Params {
    /// The uniforms for `light` drawn at `origin` (device px) over a box `size` px, at `scale`, with `opacity`, inside
    /// `clips` rounded clip groups; `decay` is the trail's share kept this step (1 when none).
    pub fn new(
        light: &Light,
        origin: [f32; 2],
        size: [f32; 2],
        scale: f32,
        opacity: f32,
        clips: u32,
        decay: f32,
    ) -> Params {
        let b = light.bloom;
        let raster = light.raster.unwrap_or(Scanlines {
            pitch: 0.0,
            depth: 0.0,
        });
        let (bound, trail_gain, trail_sigma) = light
            .trail
            .map_or((0.0, 0.0, 1.0), |t| (1.0, t.gain, t.sigma));
        Params {
            origin,
            size,
            scale: if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            },
            opacity: finite(opacity).clamp(0.0, 1.0),
            count: light.packed().len() as u32,
            clips,
            lobes: [
                b.tight.max(0.05),
                b.wide.max(0.05),
                b.tight_gain,
                b.wide_gain,
            ],
            raster: [raster.pitch, raster.depth, bound, trail_gain],
            trail: [trail_sigma.max(0.05), decay, 0.0, 0.0],
        }
    }
}

/// Abramowitz and Stegun 7.1.26, odd-extended (the shader's `light_erf`).
pub fn erf(x: f32) -> f32 {
    let s = x.signum();
    let a = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * a);
    let y = 1.0
        - (((((1.061_405_4 * t - 1.453_152_1) * t) + 1.421_413_8) * t - 0.284_496_74) * t
            + 0.254_829_6)
            * t
            * (-a * a).exp();
    s * y
}

/// A box `2h` wide at offset `t` blurred by σ: `½(erf((t+h)/√2σ) − erf((t−h)/√2σ))` (the shader's `light_band`).
pub fn band(t: f32, h: f32, sigma: f32) -> f32 {
    let k = std::f32::consts::FRAC_1_SQRT_2 / sigma.max(1e-3);
    0.5 * (erf((t + h) * k) - erf((t - h) * k))
}

/// One packed emitter's color and blur at (`x`, `y`) under one σ (the shader's `light_one`).
fn one(e: &[f32; EMITTER_FLOATS], x: f32, y: f32, sigma: f32) -> ([f32; 3], f32) {
    let c0 = [e[8], e[9], e[10]];
    let (px, py) = (x - e[1], y - e[2]);
    match e[0] as u32 {
        0 => {
            let (ux, uy) = (e[3], e[4]);
            let along = px * ux + py * uy;
            let across = -px * uy + py * ux;
            (c0, band(along, e[5], sigma) * band(across, e[6], sigma))
        }
        1 => {
            let r = e[3];
            let d = (px * px + py * py).sqrt();
            let s2 = sigma * sigma + r * r / 4.0;
            let blob = (r * r / (2.0 * s2)) * (-d * d / (2.0 * s2)).exp();
            let edge =
                0.5 * (1.0 - erf((d - r) * std::f32::consts::FRAC_1_SQRT_2 / sigma.max(1e-3)));
            (c0, blob.min(edge))
        }
        _ => {
            let (radius, half_width, mid, half) = (e[3], e[4], e[5], e[6]);
            let rho = (px * px + py * py).sqrt();
            let mut phi = py.atan2(px) - mid;
            phi -= std::f32::consts::TAU * (phi / std::f32::consts::TAU).round();
            let across = band(rho - radius, half_width, sigma);
            let along = band(radius * phi, radius * half, sigma);
            let t = if half > 1e-6 {
                ((phi + half) / (2.0 * half)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let c1 = [e[12], e[13], e[14]];
            let c = [
                c0[0] + (c1[0] - c0[0]) * t,
                c0[1] + (c1[1] - c0[1]) * t,
                c0[2] + (c1[2] - c0[2]) * t,
            ];
            (c, across * along)
        }
    }
}

/// Whether (`x`, `y`) is within `reach` px of the emitter's shape (the shader's `light_near`: past it the loop skips
/// the emitter, its blur there under 0.2 % of its peak).
fn near(e: &[f32; EMITTER_FLOATS], x: f32, y: f32, reach: f32) -> bool {
    let (px, py) = (x - e[1], y - e[2]);
    match e[0] as u32 {
        0 => {
            let (ux, uy) = (e[3], e[4]);
            (px * ux + py * uy).abs() <= e[5] + reach && (-px * uy + py * ux).abs() <= e[6] + reach
        }
        1 => (px * px + py * py).sqrt() <= e[3] + reach,
        _ => ((px * px + py * py).sqrt() - e[3]).abs() <= e[4] + reach,
    }
}

fn glow_of(e: &[f32; EMITTER_FLOATS], x: f32, y: f32, b: &Bloom) -> ([f32; 3], f32) {
    if !near(e, x, y, REACH * b.tight.max(b.wide).max(0.05)) {
        return ([0.0; 3], 0.0);
    }
    let gain = e[11];
    let (c, tight) = one(e, x, y, b.tight.max(0.05));
    let (_, wide) = one(e, x, y, b.wide.max(0.05));
    (c, gain * (b.tight_gain * tight + b.wide_gain * wide))
}

/// The shader (Metal): `light_vertex` and `light_glow` draw one element's light in GPUI's pass; `light_trail_vertex`
/// and `light_trail` write its history into a texture of its own before the frame.
pub const MSL: &str = include_str!("msl/light.metal");

/// Glyph skeletons: a figure's light shaped like its digits. A digit's strokes in a unit cell (x across the glyph's
/// ink box, y down it), the hero font's shapes at a blur's resolution: under a σ of a stroke's width or more the
/// light of these strokes and of the real glyph differ by less than the eye reads in a halo. A character without a
/// skeleton lights its ink box faintly.
pub mod glyph {
    use super::Emitter;
    use gpui::Rgba;

    /// A stroke from `a` to `b` in the unit cell.
    pub type Stroke = ([f32; 2], [f32; 2]);

    const L: f32 = 0.08;
    const R: f32 = 0.92;
    const T: f32 = 0.05;
    const M: f32 = 0.5;
    const B: f32 = 0.95;

    const TOP: Stroke = ([L, T], [R, T]);
    const UPPER_RIGHT: Stroke = ([R, T], [R, M]);
    const LOWER_RIGHT: Stroke = ([R, M], [R, B]);
    const BOTTOM: Stroke = ([L, B], [R, B]);
    const LOWER_LEFT: Stroke = ([L, M], [L, B]);
    const UPPER_LEFT: Stroke = ([L, T], [L, M]);
    const MIDDLE: Stroke = ([L, M], [R, M]);

    /// `ch`'s strokes, or `None` when it has none (its ink box lights instead).
    pub fn strokes(ch: char) -> Option<&'static [Stroke]> {
        Some(match ch {
            '0' => &[
                TOP,
                UPPER_RIGHT,
                LOWER_RIGHT,
                BOTTOM,
                LOWER_LEFT,
                UPPER_LEFT,
                ([0.62, 0.3], [0.38, 0.7]),
            ],
            '1' => &[
                ([M, T], [M, B]),
                ([0.18, B], [0.82, B]),
                ([M, T], [0.2, 0.22]),
            ],
            '2' => &[TOP, ([R, T], [R, 0.38]), ([R, 0.38], [L, B]), BOTTOM],
            '3' => &[TOP, UPPER_RIGHT, LOWER_RIGHT, BOTTOM, ([0.35, M], [R, M])],
            '4' => &[
                ([0.72, T], [L, 0.7]),
                ([L, 0.7], [R, 0.7]),
                ([0.72, T], [0.72, B]),
            ],
            '5' => &[TOP, UPPER_LEFT, MIDDLE, LOWER_RIGHT, BOTTOM],
            '6' => &[TOP, UPPER_LEFT, LOWER_LEFT, BOTTOM, LOWER_RIGHT, MIDDLE],
            '7' => &[TOP, ([R, T], [0.38, B])],
            '8' => &[
                TOP,
                UPPER_RIGHT,
                LOWER_RIGHT,
                BOTTOM,
                LOWER_LEFT,
                UPPER_LEFT,
                MIDDLE,
            ],
            '9' => &[TOP, UPPER_RIGHT, LOWER_RIGHT, BOTTOM, UPPER_LEFT, MIDDLE],
            '-' | '−' => &[([0.15, M], [0.85, M])],
            '+' => &[([0.15, M], [0.85, M]), ([M, 0.2], [M, 0.8])],
            '/' => &[([0.85, T], [0.15, B])],
            '%' => &[
                ([0.85, T], [0.15, B]),
                ([0.12, 0.12], [0.3, 0.12]),
                ([0.7, 0.88], [0.88, 0.88]),
            ],
            _ => return None,
        })
    }

    /// The light of `ch` drawn in the ink box `ink` (`x0`, `y0`, `x1`, `y1`, px) with strokes `stroke` px wide:
    /// its skeleton's bars, a dot for `.`, `,` and `:`, a faint box for anything else. Space draws nothing.
    pub fn emit(ch: char, ink: [f32; 4], stroke: f32, color: Rgba) -> Vec<Emitter> {
        let [x0, y0, x1, y1] = ink;
        let (w, h) = ((x1 - x0).max(0.0), (y1 - y0).max(0.0));
        if ch.is_whitespace() || w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        let at = |p: [f32; 2]| [x0 + p[0] * w, y0 + p[1] * h];
        if let Some(strokes) = strokes(ch) {
            return strokes
                .iter()
                .map(|(a, b)| Emitter::segment(at(*a), at(*b), stroke, color))
                .collect();
        }
        match ch {
            '.' | ',' | ':' | '·' => {
                // The ink box of a dot is the dot (a colon's spans both): a disc per dot.
                let r = w.min(h) / 2.0;
                if ch == ':' {
                    vec![
                        Emitter::disc(x0 + w / 2.0, y0 + r, r, color),
                        Emitter::disc(x0 + w / 2.0, y1 - r, r, color),
                    ]
                } else {
                    vec![Emitter::disc(x0 + w / 2.0, y0 + r, r, color)]
                }
            }
            _ => vec![Emitter::rect(x0, y0, w, h, color).gain(0.35)],
        }
    }
}

#[cfg(test)]
#[path = "light_tests.rs"]
mod tests;

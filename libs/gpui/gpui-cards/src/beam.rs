//! vulpine_gpui_cards::beam: a spec-driven light beam travelling a card's border, ported from Libraries.dev border-beam
//! (MIT, Copyright (c) 2026 Jakub Antalik; the notice is `LICENSE-border-beam` beside this crate): the rotate
//! family (`sm` and `md`), the travelling beam.
//!
//! - **One spec, many hosts.** [`BeamSpec`] is upstream's `beam-spec.json` decoded (`fixtures/beam-spec.json`, byte for
//!   byte): every palette, opacity, stop, blur and duration comes from it, as upstream's ports read it.
//! - **Three layers, one pass.** [`Beam::paint`] turns a card's size, its corner radius and a time into
//!   [`BeamLayers`]: the inner glow (the colour blobs in the card, faded 28 pt in from its edges, an inset shadow), the
//!   stroke (the blobs and a white conic highlight on the 1 pt border) and the bloom (a bright conic ring blurred 8 pt),
//!   each windowed by the travelling beam mask and run through the CSS filter chain as one matrix
//!   (`BeamShaders.metal`'s `beamRotateLayer`, `RotateBeamLayers.swift`). [`BeamLayers::shade`] is the CPU twin the
//!   tests and stills read; `beam.metal` draws the same on the GPU, built on the aura's shader and painter
//!   (`vulpine_gpui_looks::aura::MSL`'s SDF, source-over, erf and rounded clips; feature `beam`, [`gpu`]).
//! - **Travel.** [`Travel::Conic`] is upstream's: a conic window turning round the centre. [`Travel::ArcLength`] puts
//!   the window on the border's arc length ([`maths::border_path`]), so the beam keeps one speed along every side of a
//!   tall window and through its corners.
//! - **The bloom blurred in closed form.** Upstream blurs the bloom ring with a second pass (CSS `blur(8px)`); here the
//!   ring's cross-section is the erf of a box and its conic stops are averaged over nine Gaussian taps along the
//!   border, so nothing reads the frame back.
//! - **Palettes.** The spec's four (colorful, mono, ocean, sunset) and Opal ([`Spectrum::Opal`]): the spectrum
//!   (`vulpine_gpui_orb_styles::opal`, after Libraries.dev voice-ring, MIT) laid on colorful's blobs by where each sits
//!   round the card.
//! - **Rest.** [`drive::Circuit`] is the clock a host steps: the fade in and out (0.6 s and 0.5 s, CSS ease), laps, a
//!   slow stop into a still glow after its laps, Reduce Motion (a still glow, no travel). At rest it paints nothing
//!   and asks for nothing.
//!
//! No vulpine type; the inputs are plain numbers.

pub mod drive;
pub mod maths;
pub mod spec;

#[cfg(all(feature = "beam", target_os = "macos"))]
pub mod gpu;

pub use drive::Circuit;
pub use spec::{BeamSpec, SPEC_JSON};

use maths::matrix::{self, Matrix};
use maths::{erf, fract, src_over, stops_alpha, travel_fraction};
use spec::{parse_percent_pair, parse_pixel_pair, CssColor, GradientBlob};
use vulpine_gpui_motion::easing::smoothstep;

/// The beam's shader (`beam_layers`), compiled after `vulpine_gpui_looks::aura::MSL`, whose helpers it calls.
pub const MSL: &str = include_str!("beam/beam.metal");
/// The geometry as WGSL functions in the orb styles' prelude style (`beam_rounded_rect_sdf`, `beam_conic_fraction`,
/// `beam_border_path`, `beam_stops_alpha`), for a WGSL program that wants a border coordinate.
pub const WGSL: &str = include_str!("beam/beam.wgsl");

/// The family's sizes: `Sm` for a small control (a pill), `Md` for a card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Size {
    Sm,
    #[default]
    Md,
}

impl Size {
    pub fn key(self) -> &'static str {
        match self {
            Size::Sm => "sm",
            Size::Md => "md",
        }
    }
}

/// The ground the beam sits on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Lightness {
    #[default]
    Dark,
    Light,
}

impl Lightness {
    pub fn key(self) -> &'static str {
        match self {
            Lightness::Dark => "dark",
            Lightness::Light => "light",
        }
    }
}

/// The colours: the spec's four, and Opal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Spectrum {
    #[default]
    Colorful,
    Mono,
    Ocean,
    Sunset,
    /// The Opal spectrum on colorful's blobs.
    Opal,
}

impl Spectrum {
    pub const ALL: [Spectrum; 5] = [
        Spectrum::Opal,
        Spectrum::Colorful,
        Spectrum::Mono,
        Spectrum::Ocean,
        Spectrum::Sunset,
    ];

    /// The spec's palette the blobs come from.
    pub fn key(self) -> &'static str {
        match self {
            Spectrum::Colorful | Spectrum::Opal => "colorful",
            Spectrum::Mono => "mono",
            Spectrum::Ocean => "ocean",
            Spectrum::Sunset => "sunset",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Spectrum::Colorful => "Colorful",
            Spectrum::Mono => "Mono",
            Spectrum::Ocean => "Ocean",
            Spectrum::Sunset => "Sunset",
            Spectrum::Opal => "Opal",
        }
    }
}

/// How the beam window travels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Travel {
    /// Upstream's conic window round the centre.
    #[default]
    Conic,
    /// Along the border's arc length, one speed on every side.
    ArcLength,
}

/// A beam's dress (upstream's props, `borderRadius` given to [`Beam::paint`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beam {
    pub size: Size,
    pub lightness: Lightness,
    pub palette: Spectrum,
    pub travel: Travel,
    /// The layers' strength, 0..1.
    pub strength: f32,
    /// Seconds a lap (`None`: the spec's 1.96 s, or for [`Travel::ArcLength`] the reference card's speed).
    pub duration: Option<f32>,
    /// The hue drift's range, ± degrees (12 s ping-pong); none for mono or `static_colors`.
    pub hue_range: f32,
    pub static_colors: bool,
    /// Overrides of the theme's brightness and saturation.
    pub brightness: Option<f32>,
    pub saturation: Option<f32>,
}

impl Default for Beam {
    fn default() -> Beam {
        Beam {
            size: Size::Md,
            lightness: Lightness::Dark,
            palette: Spectrum::Colorful,
            travel: Travel::Conic,
            strength: 1.0,
            duration: None,
            hue_range: 30.0,
            static_colors: false,
            brightness: None,
            saturation: None,
        }
    }
}

/// The card upstream's snapshot harness draws (`SnapshotTests.swift`): 348 x 122 pt, radius 20. Its perimeter over
/// the spec's lap is the speed [`Travel::ArcLength`] keeps on any card.
pub const REFERENCE_CARD: ([f32; 2], f32) = ([348.0, 122.0], 20.0);

/// One radial-gradient blob, px in the card: (rx, ry, cx, cy) and straight (r, g, b, a). Its alpha falls linearly to 0
/// at the ellipse's edge (CSS `color -> transparent`, premultiplied).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blob {
    pub geo: [f32; 4],
    pub color: [f32; 4],
}

/// Which layer: the stroke ring (`::after`), the inner glow (`::before`), the bloom ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Stroke = 0,
    Inner = 1,
    Bloom = 2,
}

/// One layer of a frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub kind: Kind,
    /// Its opacity (clamped to 0..1 when drawn, as CSS clamps `opacity`).
    pub opacity: f32,
    /// The inner glow's edge fade, pt (0: none).
    pub edge_mask: f32,
    /// The inner glow's inset shadow (straight rgb, a) and its fade, pt.
    pub shadow: [f32; 4],
    pub shadow_blur: f32,
    /// The bloom's Gaussian sigma, pt (0: unblurred).
    pub blur: f32,
    /// The blobs, first on top.
    pub blobs: Vec<Blob>,
    /// The conic gradient over the blobs, `[position 0..1, alpha]`, white (or black on a light ground).
    pub bg: Vec<[f32; 2]>,
    pub bg_black: bool,
    /// The travelling window, `[position 0..1, alpha]` (empty: none).
    pub mask: Vec<[f32; 2]>,
    /// The CSS filter chain.
    pub matrix: Matrix,
}

impl Layer {
    /// Where the conic gradient is lit, as (from, to) of a turn: the stops' alpha is exactly 0 outside it. (0, 1) when
    /// it is lit at either end (it wraps) or there are no stops.
    pub fn lit_span(&self) -> (f32, f32) {
        let s = &self.bg;
        let (Some(first), Some(last)) = (
            s.iter().position(|[_, a]| *a > 0.0),
            s.iter().rposition(|[_, a]| *a > 0.0),
        ) else {
            return (0.0, 1.0);
        };
        if first == 0 || last + 1 == s.len() {
            return (0.0, 1.0);
        }
        (s[first - 1][0], s[last + 1][0])
    }
}

/// The smallest share of a pixel the blurred bloom keeps before it gives up on it (its taps cost the most; past
/// this the ring's tail adds under a quarter of an 8-bit step).
pub const BLOOM_FLOOR: f32 = 1.0 / 1024.0;

/// One frame of the beam over a card: its three layers, bottom to top (inner, stroke, bloom).
#[derive(Clone, Debug, PartialEq)]
pub struct BeamLayers {
    /// The card, pt.
    pub size: [f32; 2],
    pub radius: f32,
    pub border_width: f32,
    /// How far round the window has turned, 0..1.
    pub angle: f32,
    pub travel: Travel,
    pub layers: [Layer; 3],
}

/// The layer uniforms, in the order and alignment `beam.metal`'s `BeamLayer` declares.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuLayer {
    /// kind, opacity, edge mask, shadow blur
    pub a: [f32; 4],
    /// first blob, blob count, first bg stop, bg stop count
    pub b: [f32; 4],
    /// first mask stop, mask stop count, bg black, blur sigma
    pub c: [f32; 4],
    pub shadow: [f32; 4],
    /// The filter matrix's rows.
    pub m: [[f32; 4]; 3],
    /// Where the conic stops are lit, (from, to) of a turn (0, 1: everywhere), and two spare lanes: the blurred
    /// bloom skips its taps outside it.
    pub d: [f32; 4],
}

/// The frame's uniforms, in the order and alignment `beam.metal`'s `BeamParams` declares.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Params {
    /// The painted strip's origin, device px in the target.
    pub origin: [f32; 2],
    /// The strip's top left in the card's own coordinates, pt.
    pub offset: [f32; 2],
    /// The card, pt.
    pub size: [f32; 2],
    /// Device px per pt; the element's opacity.
    pub scale: f32,
    pub opacity: f32,
    /// Rounded clip groups; 1 for arc-length travel.
    pub clips: u32,
    pub arc: u32,
    pub radius: f32,
    pub border: f32,
    pub angle: f32,
    pub _pad: [f32; 3],
    pub layers: [GpuLayer; 3],
}

/// A frame's buffers for the GPU: the layer uniforms, every blob, every stop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Packed {
    pub layers: [GpuLayer; 3],
    pub blobs: Vec<Blob>,
    pub stops: Vec<[f32; 2]>,
}

impl Beam {
    pub fn spec(&self) -> &'static BeamSpec {
        BeamSpec::bundled()
    }

    /// Seconds a lap round a card `size` with corners `radius`.
    pub fn lap_seconds(&self, size: [f32; 2], radius: f32) -> f32 {
        let lap = self
            .duration
            .unwrap_or(self.spec().defaults.duration.rotate)
            .max(0.05);
        match self.travel {
            Travel::Conic => lap,
            Travel::ArcLength if self.duration.is_some() => lap,
            Travel::ArcLength => {
                let (card, r) = REFERENCE_CARD;
                let reference = maths::perimeter([card[0] / 2.0, card[1] / 2.0], r);
                let half = [size[0] / 2.0, size[1] / 2.0];
                let p = maths::perimeter(half, painted_radius(radius, size));
                (lap * p / reference).max(0.05)
            }
        }
    }

    /// The window's turn at `t` seconds (a lap of [`Beam::lap_seconds`] round the reference card for arc length).
    pub fn angle_at(&self, t: f32, size: [f32; 2], radius: f32) -> f32 {
        fract(t / self.lap_seconds(size, radius))
    }

    /// Whether the colours drift (all but mono, unless held static).
    pub fn drifts(&self) -> bool {
        !(self.static_colors || self.palette == Spectrum::Mono)
    }

    /// The hue drift at `t` seconds: ±range, a cosine ping-pong over the spec's 12 s.
    pub fn hue_at(&self, t: f32) -> f32 {
        if !self.drifts() {
            return 0.0;
        }
        let period = self.spec().defaults.rotate_hue_shift_period.max(0.1);
        -self.hue_range + 2.0 * self.hue_range * maths::ping_pong(t / period)
    }

    /// The beam over a card `rect` (its size, pt) with corners `radius`, at `t` seconds, at full strength.
    pub fn paint(&self, rect: [f32; 2], radius: f32, t: f32) -> BeamLayers {
        self.frame(
            rect,
            radius,
            self.angle_at(t, rect, radius),
            self.hue_at(t),
            1.0,
        )
    }

    /// The beam at a given turn (`angle`, 0..1), hue drift (degrees) and fade (0..1).
    pub fn frame(
        &self,
        size: [f32; 2],
        radius: f32,
        angle: f32,
        hue: f32,
        fade: f32,
    ) -> BeamLayers {
        let spec = self.spec();
        let size_key = self.size.key();
        let theme = &spec.size_theme_presets[size_key][self.lightness.key()];
        let config = spec.size_presets[size_key];
        let radius = painted_radius(radius, size);
        let mono = if self.palette == Spectrum::Mono {
            spec.defaults.mono_opacity_multiplier
        } else {
            1.0
        };
        let brightness = self
            .brightness
            .or(theme.brightness)
            .unwrap_or(spec.defaults.brightness_fallback);
        let saturation = self.saturation.unwrap_or(theme.saturation);
        // upstream: with static colours the stroke and inner layers have no filter at all; the bloom keeps its
        // brightness and saturation, never a hue turn
        let filter = if self.drifts() {
            matrix::composed(hue, brightness, saturation)
        } else {
            matrix::IDENTITY
        };
        let bloom_matrix = matrix::composed(0.0, brightness, saturation);
        let base = fade.clamp(0.0, 1.0) * self.strength.clamp(0.0, 1.0) * mono;
        let rotate = &spec.rotate;
        let percent = |stops: &[[f32; 2]]| -> Vec<[f32; 2]> {
            stops.iter().map(|[p, a]| [p / 100.0, *a]).collect()
        };
        let (stroke_blobs, inner_blobs) = match self.size {
            Size::Sm => {
                let small = &spec.palettes.small[self.palette.key()];
                (
                    self.blobs(&small.border, size, 1.0, None),
                    self.blobs(&small.inner, size, 1.0, None),
                )
            }
            Size::Md => {
                let border = &spec.palettes.border[self.palette.key()].border;
                let d = rotate.inner_gradient_derivation;
                let alpha = if self.palette == Spectrum::Mono {
                    d.mono_alpha
                } else {
                    d.alpha
                };
                (
                    self.blobs(border, size, 1.0, None),
                    self.blobs(border, size, d.size_scale, Some(alpha)),
                )
            }
        };
        let shadow = CssColor::css(&theme.inner_shadow).unwrap_or(CssColor::CLEAR);
        let dark = self.lightness == Lightness::Dark;
        let inner = Layer {
            kind: Kind::Inner,
            opacity: base * theme.inner_opacity,
            edge_mask: match self.size {
                Size::Md => rotate.inner_edge_mask_px,
                Size::Sm => 0.0,
            },
            shadow: [shadow.r, shadow.g, shadow.b, shadow.a],
            shadow_blur: match self.size {
                Size::Md => rotate.inner_shadow_blur.md,
                Size::Sm => rotate.inner_shadow_blur.sm,
            },
            blur: 0.0,
            blobs: inner_blobs,
            bg: Vec::new(),
            bg_black: false,
            mask: percent(match self.size {
                Size::Md => &rotate.beam_mask_stops,
                Size::Sm => &rotate.small_mask_stops,
            }),
            matrix: filter,
        };
        let stroke = Layer {
            kind: Kind::Stroke,
            opacity: base * theme.stroke_opacity,
            edge_mask: 0.0,
            shadow: [0.0; 4],
            shadow_blur: 0.0,
            blur: 0.0,
            blobs: stroke_blobs,
            bg: percent(&rotate.white_gradient_stops[self.lightness.key()]),
            bg_black: !dark,
            mask: percent(&rotate.beam_mask_stops),
            matrix: filter,
        };
        let bloom = Layer {
            kind: Kind::Bloom,
            opacity: base * theme.bloom_opacity,
            edge_mask: 0.0,
            shadow: [0.0; 4],
            shadow_blur: 0.0,
            blur: rotate.bloom_blur_px,
            blobs: Vec::new(),
            bg: percent(&rotate.bloom_gradient_stops[self.lightness.key()]),
            bg_black: !dark,
            mask: Vec::new(),
            matrix: bloom_matrix,
        };
        BeamLayers {
            size,
            radius,
            border_width: config.border_width,
            angle: fract(angle),
            travel: self.travel,
            layers: [inner, stroke, bloom],
        }
    }

    /// The spec's blobs in px over a card `size`, radii scaled (and rounded, as the web derivation does) and alpha
    /// overridden; Opal recolours each by where its centre sits round the card.
    fn blobs(
        &self,
        list: &[GradientBlob],
        size: [f32; 2],
        scale: f32,
        alpha: Option<f32>,
    ) -> Vec<Blob> {
        list.iter()
            .filter_map(|blob| {
                let color = CssColor::css(&blob.color)?;
                let [px, py] = parse_percent_pair(&blob.pos);
                let [rx, ry] = parse_pixel_pair(&blob.size);
                let (rx, ry) = if scale == 1.0 {
                    (rx, ry)
                } else {
                    ((rx * scale).round(), (ry * scale).round())
                };
                let (cx, cy) = (px * size[0], py * size[1]);
                let rgb = if self.palette == Spectrum::Opal {
                    opal_at(maths::conic_fraction(
                        [cx, cy],
                        [size[0] / 2.0, size[1] / 2.0],
                    ))
                } else {
                    color.rgb()
                };
                Some(Blob {
                    geo: [rx, ry, cx, cy],
                    color: [rgb[0], rgb[1], rgb[2], alpha.unwrap_or(color.a)],
                })
            })
            .collect()
    }
}

/// Opal's colour at `at` round the ring (its shipped warm ramp, on an 8-bit surface).
pub fn opal_at(at: f32) -> [f32; 3] {
    use vulpine_gpui_orb_styles::opal::{spectrum, Ramp};
    let ramp = Ramp::of(Ramp::DEFAULT, false);
    spectrum(&ramp, at, 0.0, 1.0, false).map(|c| c.clamp(0.0, 1.0))
}

/// The radius drawn, clamped to half the card's shorter side.
pub fn painted_radius(radius: f32, size: [f32; 2]) -> f32 {
    radius.min(size[0] / 2.0).min(size[1] / 2.0).max(0.0)
}

/// Upstream's anti-aliasing width, pt.
const AA: f32 = 1.0;
/// The bloom's taps along the border: offsets in sigmas and their Gaussian weights.
pub const BLOOM_TAPS: [(f32, f32); 9] = [
    (-3.0, 0.011_108_997),
    (-2.25, 0.079_559_43),
    (-1.5, 0.324_652_47),
    (-0.75, 0.754_839_6),
    (0.0, 1.0),
    (0.75, 0.754_839_6),
    (1.5, 0.324_652_47),
    (2.25, 0.079_559_43),
    (3.0, 0.011_108_997),
];

impl BeamLayers {
    /// Nothing to paint: every layer at 0.
    pub fn is_dark(&self) -> bool {
        self.layers.iter().all(|l| l.opacity <= 0.0)
    }

    /// How far past the card the bloom spills, pt (three sigmas).
    pub fn pad(&self) -> f32 {
        self.layers
            .iter()
            .map(|l| 3.0 * l.blur)
            .fold(0.0, f32::max)
            .ceil()
    }

    /// How far in from the border anything paints, pt (`None`: the whole card, a layer with no edge fade).
    pub fn reach_in(&self) -> Option<f32> {
        let mut reach = self.border_width + AA;
        for l in &self.layers {
            match l.kind {
                Kind::Inner => {
                    if l.opacity > 0.0 {
                        if l.edge_mask <= 0.0 {
                            return None;
                        }
                        reach = reach.max(l.edge_mask).max(l.shadow_blur + 1.0);
                    }
                }
                Kind::Stroke => {}
                Kind::Bloom => reach = reach.max(3.0 * l.blur + self.border_width),
            }
        }
        Some(reach.ceil())
    }

    /// The strips the beam paints, `[x, y, w, h]` pt in the card's coordinates (the bloom's spill included): a ring of
    /// four, or the whole padded card when the ring would cover it.
    pub fn strips(&self) -> Vec<[f32; 4]> {
        let pad = self.pad();
        let [w, h] = self.size;
        let whole = [-pad, -pad, w + 2.0 * pad, h + 2.0 * pad];
        let Some(reach) = self.reach_in() else {
            return vec![whole];
        };
        if 2.0 * reach >= w.min(h) {
            return vec![whole];
        }
        let band = pad + reach;
        vec![
            [-pad, -pad, w + 2.0 * pad, band],
            [-pad, h - reach, w + 2.0 * pad, band],
            [-pad, reach, band, h - 2.0 * reach],
            [w - reach, reach, band, h - 2.0 * reach],
        ]
    }

    /// The layer uniforms and the blob and stop buffers `beam.metal` reads.
    pub fn packed(&self) -> Packed {
        let mut out = Packed::default();
        for (i, l) in self.layers.iter().enumerate() {
            let first_blob = out.blobs.len() as f32;
            out.blobs.extend_from_slice(&l.blobs);
            let first_bg = out.stops.len() as f32;
            out.stops.extend_from_slice(&l.bg);
            let first_mask = out.stops.len() as f32;
            out.stops.extend_from_slice(&l.mask);
            let m = l.matrix;
            out.layers[i] = GpuLayer {
                a: [l.kind as u32 as f32, l.opacity, l.edge_mask, l.shadow_blur],
                b: [
                    first_blob,
                    l.blobs.len() as f32,
                    first_bg,
                    l.bg.len() as f32,
                ],
                c: [
                    first_mask,
                    l.mask.len() as f32,
                    if l.bg_black { 1.0 } else { 0.0 },
                    l.blur,
                ],
                shadow: l.shadow,
                m: [
                    [m[0], m[1], m[2], 0.0],
                    [m[3], m[4], m[5], 0.0],
                    [m[6], m[7], m[8], 0.0],
                ],
                d: {
                    let (from, to) = l.lit_span();
                    [from, to, 0.0, 0.0]
                },
            };
        }
        out
    }

    /// The uniforms for one strip (`offset`, pt in the card) drawn at `origin` (device px) at `scale`, with the
    /// element's `opacity` inside `clips` rounded clip groups.
    pub fn params(
        &self,
        packed: &Packed,
        origin: [f32; 2],
        offset: [f32; 2],
        scale: f32,
        opacity: f32,
        clips: u32,
    ) -> Params {
        Params {
            origin,
            offset,
            size: self.size,
            scale,
            opacity,
            clips,
            arc: u32::from(self.travel == Travel::ArcLength),
            radius: self.radius,
            border: self.border_width,
            angle: self.angle,
            _pad: [0.0; 3],
            layers: packed.layers,
        }
    }

    /// The CPU twin of `beam_layers`: the premultiplied colour at `q` (pt, the card's top left at 0).
    pub fn shade(&self, q: [f32; 2]) -> [f32; 4] {
        let t0 = travel_fraction(q, self.size, self.radius, self.travel == Travel::ArcLength);
        let mut out = [0.0; 4];
        for layer in &self.layers {
            let c = self.layer_shade(layer, q, t0);
            out = src_over(c, out);
        }
        out
    }

    /// One layer at `q` (`beamRotateLayer`, the bloom's blur in closed form).
    fn layer_shade(&self, l: &Layer, q: [f32; 2], t0: f32) -> [f32; 4] {
        if l.opacity <= 0.0 {
            return [0.0; 4];
        }
        let [w, h] = self.size;
        let center = [w * 0.5, h * 0.5];
        let rel = [q[0] - center[0], q[1] - center[1]];
        let r = self.radius;
        let bw = self.border_width;
        let outer = maths::rounded_rect_sdf(rel, center, r);
        let outer_cov = 1.0 - smoothstep(-AA, 0.0, outer);
        let geom = match l.kind {
            Kind::Inner => outer_cov,
            Kind::Bloom if l.blur > 0.0 => {
                // the 1 pt ring under a Gaussian across it: the box's erf
                let u = -outer;
                let k = std::f32::consts::FRAC_1_SQRT_2 / l.blur;
                0.5 * (erf((bw - u) * k) + erf(u * k))
            }
            _ => {
                let inner_r = (r - bw).max(0.0);
                let inner_sdf =
                    maths::rounded_rect_sdf(rel, [center[0] - bw, center[1] - bw], inner_r);
                let inner_cov = 1.0 - smoothstep(-AA, 0.0, inner_sdf);
                outer_cov - inner_cov
            }
        };
        if geom <= 1e-4 || (l.kind == Kind::Bloom && geom * l.opacity.min(1.0) < BLOOM_FLOOR) {
            return [0.0; 4];
        }
        let mut mask = 1.0;
        if !l.mask.is_empty() {
            mask = stops_alpha(&l.mask, fract(t0 - self.angle));
        }
        if l.kind == Kind::Inner && l.edge_mask > 0.0 {
            let e = l.edge_mask;
            let ev = (1.0 - q[1] / e).max(1.0 - (h - q[1]) / e);
            let eh = (1.0 - q[0] / e).max(1.0 - (w - q[0]) / e);
            mask *= (ev.max(0.0) + eh.max(0.0)).clamp(0.0, 1.0);
        }
        if mask <= 0.001 {
            return [0.0; 4];
        }
        let mut acc = [0.0; 4];
        for b in l.blobs.iter().rev() {
            let [rx, ry, cx, cy] = b.geo;
            let d = (((q[0] - cx) / rx.max(0.001)).powi(2) + ((q[1] - cy) / ry.max(0.001)).powi(2))
                .sqrt();
            let a = b.color[3] * (1.0 - d).clamp(0.0, 1.0);
            if a > 0.0 {
                acc = src_over([b.color[0] * a, b.color[1] * a, b.color[2] * a, a], acc);
            }
        }
        if !l.bg.is_empty() {
            let t = fract(t0 - self.angle);
            let a = if l.kind == Kind::Bloom && l.blur > 0.0 {
                // the conic stops averaged along the border under the same Gaussian
                let span = if self.travel == Travel::ArcLength {
                    maths::perimeter(center, r)
                } else {
                    std::f32::consts::TAU * (rel[0] * rel[0] + rel[1] * rel[1]).sqrt().max(1.0)
                };
                let step = l.blur / span.max(1.0);
                let (from, to) = l.lit_span();
                let reach = 3.0 * step;
                if (from > 0.0 || to < 1.0) && (t + reach <= from || t - reach >= to) {
                    // every tap lands where the stops are dark
                    return [0.0; 4];
                }
                let (mut sum, mut weight) = (0.0, 0.0);
                for (o, wt) in BLOOM_TAPS {
                    sum += wt * stops_alpha(&l.bg, fract(t + o * step));
                    weight += wt;
                }
                sum / weight
            } else {
                stops_alpha(&l.bg, t)
            };
            let v = if l.bg_black { 0.0 } else { 1.0 };
            acc = src_over([v * a, v * a, v * a, a], acc);
        }
        if l.kind == Kind::Inner && l.shadow[3] > 0.0 && l.shadow_blur > 0.0 {
            let depth = -outer;
            let fall = (1.0 - depth / (l.shadow_blur + 1.0)).clamp(0.0, 1.0);
            let a = l.shadow[3] * fall * fall;
            acc = src_over([l.shadow[0] * a, l.shadow[1] * a, l.shadow[2] * a, a], acc);
        }
        if acc[3] <= 1e-4 {
            return [0.0; 4];
        }
        let straight = [acc[0] / acc[3], acc[1] / acc[3], acc[2] / acc[3]];
        let rgb = matrix::apply(&l.matrix, straight);
        let a = acc[3] * geom * mask * l.opacity.clamp(0.0, 1.0);
        [rgb[0] * a, rgb[1] * a, rgb[2] * a, a]
    }

    /// The card and its spill as premultiplied RGBA8 (`scale` device px per pt, `pad` pt round it): a still.
    pub fn render(&self, scale: f32, pad: f32) -> (u32, u32, Vec<u8>) {
        let [w, h] = self.size;
        let (pw, ph) = (
            ((w + 2.0 * pad) * scale).round() as u32,
            ((h + 2.0 * pad) * scale).round() as u32,
        );
        let mut out = Vec::with_capacity((pw * ph * 4) as usize);
        for y in 0..ph {
            for x in 0..pw {
                let q = [
                    (x as f32 + 0.5) / scale - pad,
                    (y as f32 + 0.5) / scale - pad,
                ];
                let c = self.shade(q);
                out.extend(c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
            }
        }
        (pw, ph, out)
    }
}

#[cfg(test)]
#[path = "beam_tests.rs"]
mod tests;

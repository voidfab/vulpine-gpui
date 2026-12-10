//! The look's dress: voice-glow's palettes, its host presets' geometry, its theme presets, the band's colours and the
//! CSS filter matrix (`VoiceGlowStyle.swift`, `VoiceGlowTypes.swift`, `VoiceMoodPalette.swift`; MIT License, Copyright
//! (c) 2026 Jakub Antalik; the notice is in `LICENSE-voice-glow` beside this crate).

use std::f32::consts::PI;

use crate::color::{decode, encode, linear_srgb_to_oklab, oklab_to_linear_srgb, Oklab};

/// The eight palettes voice-glow ships.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Colorway {
    #[default]
    Colorful,
    Mono,
    Ocean,
    Sunset,
    Forest,
    Candy,
    Ice,
    Gold,
}

impl Colorway {
    pub const ALL: [Colorway; 8] = [
        Colorway::Colorful,
        Colorway::Mono,
        Colorway::Ocean,
        Colorway::Sunset,
        Colorway::Forest,
        Colorway::Candy,
        Colorway::Ice,
        Colorway::Gold,
    ];

    /// The name a picker shows.
    pub fn name(self) -> &'static str {
        match self {
            Colorway::Colorful => "colorful",
            Colorway::Mono => "mono",
            Colorway::Ocean => "ocean",
            Colorway::Sunset => "sunset",
            Colorway::Forest => "forest",
            Colorway::Candy => "candy",
            Colorway::Ice => "ice",
            Colorway::Gold => "gold",
        }
    }

    /// A palette by its name.
    pub fn parse(name: &str) -> Option<Colorway> {
        Colorway::ALL.into_iter().find(|p| p.name() == name)
    }

    /// The seven lobe colours, sRGB 0..255, for a dark or a light ground.
    #[rustfmt::skip]
    pub fn colors(self, dark: bool) -> [[f32; 3]; 7] {
        let (d, l): ([[f32; 3]; 7], [[f32; 3]; 7]) = match self {
            Colorway::Colorful => (
                [[255., 70., 120.], [60., 190., 255.], [175., 70., 255.], [60., 220., 130.], [255., 150., 40.], [90., 100., 255.], [40., 200., 190.]],
                [[255., 201., 21.], [126., 196., 255.], [180., 40., 230.], [235., 100., 160.], [255., 176., 122.], [154., 160., 255.], [127., 217., 238.]],
            ),
            Colorway::Mono => (
                [[215., 215., 215.], [180., 180., 180.], [190., 190., 190.], [160., 160., 160.], [170., 170., 170.], [150., 150., 150.], [155., 155., 155.]],
                [[60., 60., 60.], [90., 90., 90.], [85., 85., 85.], [110., 110., 110.], [105., 105., 105.], [125., 125., 125.], [120., 120., 120.]],
            ),
            Colorway::Ocean => (
                [[80., 140., 255.], [40., 200., 230.], [120., 90., 255.], [30., 170., 210.], [160., 80., 240.], [60., 110., 255.], [40., 190., 180.]],
                [[40., 100., 240.], [20., 160., 200.], [90., 60., 230.], [20., 130., 180.], [130., 50., 220.], [40., 80., 230.], [20., 150., 150.]],
            ),
            Colorway::Sunset => (
                [[255., 110., 60.], [255., 180., 40.], [255., 60., 90.], [255., 210., 80.], [240., 70., 140.], [255., 140., 50.], [230., 50., 110.]],
                [[235., 80., 30.], [230., 150., 10.], [230., 30., 70.], [225., 175., 30.], [215., 40., 110.], [235., 110., 20.], [205., 30., 90.]],
            ),
            Colorway::Forest => (
                [[70., 220., 120.], [40., 200., 180.], [140., 230., 80.], [30., 170., 140.], [190., 235., 70.], [50., 190., 110.], [30., 150., 120.]],
                [[30., 170., 80.], [20., 150., 130.], [90., 180., 30.], [20., 130., 100.], [130., 180., 20.], [30., 150., 80.], [20., 120., 90.]],
            ),
            Colorway::Candy => (
                [[255., 90., 170.], [255., 120., 220.], [210., 80., 255.], [255., 150., 190.], [180., 110., 255.], [255., 70., 140.], [230., 100., 240.]],
                [[235., 40., 140.], [230., 70., 190.], [180., 40., 230.], [235., 100., 160.], [150., 70., 230.], [230., 30., 110.], [200., 60., 210.]],
            ),
            Colorway::Ice => (
                [[150., 230., 255.], [90., 200., 255.], [190., 240., 255.], [120., 190., 255.], [160., 220., 250.], [80., 170., 255.], [200., 235., 255.]],
                [[30., 160., 220.], [20., 130., 210.], [60., 180., 230.], [40., 120., 220.], [50., 160., 220.], [20., 110., 220.], [70., 170., 230.]],
            ),
            Colorway::Gold => (
                [[255., 200., 70.], [255., 170., 40.], [255., 220., 110.], [240., 150., 30.], [255., 235., 140.], [230., 160., 40.], [250., 210., 90.]],
                [[200., 140., 10.], [190., 120., 0.], [210., 160., 30.], [180., 110., 0.], [205., 170., 40.], [175., 115., 5.], [195., 150., 20.]],
            ),
        };
        if dark { d } else { l }
    }
}

/// The host preset: the glow's geometry for the box it rises in (voice-glow's `type`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A chat input, a card or a panel's foot, about 350 pt wide.
    #[default]
    Standard,
    /// A small recording pill, about 150 x 44: pulled in, a shallower bend.
    Pill,
    /// The bottom of a phone screen: a wider range, a taller rise.
    Mobile,
}

/// The geometry and response knobs a [`Kind`] retunes (voice-glow's `VoiceGeometry`), with `scale` multiplied into
/// every point dimension.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub scale: f32,
    pub glow_size: f32,
    pub stroke_opacity: f32,
    pub inner_opacity: f32,
    pub bloom_opacity: f32,
    pub reach: f32,
    pub spread: f32,
    pub bend: f32,
    pub band_strength: f32,
    pub band_width: f32,
    pub band_position: f32,
    pub band_curve: f32,
    pub band_spread: f32,
    pub band_skew: f32,
    pub band_offset: f32,
    pub band_tail: f32,
    pub band_tail_position: f32,
    pub band_tail_curve: f32,
    pub band_tail_overflow: f32,
    pub band_aberration: f32,
    pub glow_width: f32,
    pub glow_height: f32,
    pub lobe_spacing: f32,
    pub range_width: f32,
    pub range_height: f32,
    pub softness: f32,
    pub core_size: f32,
    pub stroke_scale: f32,
    pub inner_scale: f32,
    pub inner_height: f32,
    pub bloom_scale: f32,
    pub bloom_height: f32,
    pub brightness: Option<f32>,
    pub saturation: Option<f32>,
    pub strength: Option<f32>,
}

impl Geometry {
    const BASE: Geometry = Geometry {
        scale: 1.0,
        glow_size: 1.0,
        stroke_opacity: 1.0,
        inner_opacity: 1.0,
        bloom_opacity: 1.0,
        reach: 1.2,
        spread: 1.05,
        bend: 60.0,
        band_strength: 1.55,
        band_width: 2.15,
        band_position: 0.35,
        band_curve: 1.75,
        band_spread: 0.87,
        band_skew: 0.12,
        band_offset: -27.0,
        band_tail: 0.59,
        band_tail_position: 0.67,
        band_tail_curve: 2.4,
        band_tail_overflow: 15.0,
        band_aberration: 0.89,
        glow_width: 0.65,
        glow_height: 1.25,
        lobe_spacing: 0.85,
        range_width: 0.75,
        range_height: 1.0,
        softness: 1.07,
        core_size: 1.0,
        stroke_scale: 1.0,
        inner_scale: 1.0,
        inner_height: 1.0,
        bloom_scale: 1.0,
        bloom_height: 1.0,
        brightness: None,
        saturation: None,
        strength: None,
    };

    /// A kind's geometry on a dark or light ground (voice-glow's `resolve`), `scale` multiplied in.
    pub fn of(kind: Kind, dark: bool) -> Geometry {
        let mut g = Geometry::BASE;
        match kind {
            Kind::Standard => {
                if dark {
                    g.brightness = Some(1.15);
                } else {
                    g.reach = 1.8;
                    g.spread = 0.8;
                    g.band_strength = 1.7;
                }
            }
            Kind::Pill => {
                g.scale = 0.45;
                g.glow_size = 0.95;
                g.stroke_opacity = 1.2;
                g.inner_opacity = 0.85;
                g.reach = 1.35;
                g.spread = 1.1;
                g.bend = 23.0;
                g.band_strength = if dark { 1.55 } else { 2.0 };
                g.band_width = 1.85;
                g.band_curve = 1.95;
                g.band_spread = 0.38;
                g.band_offset = -16.0;
                g.band_tail = 0.0;
                g.glow_height = 0.95;
                g.lobe_spacing = 0.45;
                g.range_width = 0.8;
                g.range_height = 0.7;
                g.softness = 0.88;
                g.core_size = 0.25;
                g.stroke_scale = 1.25;
                g.inner_scale = 0.95;
                g.bloom_scale = 1.05;
                g.bloom_height = 2.25;
                if dark {
                    g.brightness = Some(1.35);
                    g.saturation = Some(1.5);
                }
            }
            Kind::Mobile => {
                g.scale = 1.25;
                g.spread = 0.45;
                g.reach = 3.0;
                g.bend = 70.0;
                g.band_width = 2.4;
                g.band_curve = 1.55;
                g.band_spread = 0.9;
                g.band_offset = -50.0;
                g.band_tail = 0.62;
                g.band_tail_position = 0.42;
                g.band_tail_curve = 2.7;
                g.band_tail_overflow = 22.0;
                g.band_strength = if dark { 1.8 } else { 1.7 };
                g.glow_width = 1.15;
                g.glow_height = 2.1;
                g.lobe_spacing = 1.35;
                g.range_width = 1.25;
                g.range_height = 1.2;
                g.softness = 1.1;
                g.strength = Some(1.0);
                if dark {
                    g.brightness = Some(1.2);
                    g.saturation = Some(1.5);
                }
            }
        }
        let sc = g.scale.max(0.05);
        g.scale = sc;
        g.bend *= sc;
        g.band_width *= sc;
        g.band_offset *= sc;
        g.band_tail_overflow *= sc;
        g.glow_width *= sc;
        g.glow_height *= sc;
        g.lobe_spacing *= sc;
        g.range_width *= sc;
        g.range_height *= sc;
        g.core_size *= sc;
        g.glow_size *= sc;
        g
    }
}

/// A theme's opacities and colour tuning (voice-glow's `themePresets`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    pub stroke_opacity: f32,
    pub inner_opacity: f32,
    pub bloom_opacity: f32,
    /// The inner light's inset shadow: sRGB 0..255 and its alpha.
    pub inner_shadow: ([f32; 3], f32),
    pub saturation: f32,
    pub brightness: f32,
    pub hue_base: f32,
    pub strength: f32,
}

impl Tuning {
    pub fn of(dark: bool) -> Tuning {
        if dark {
            Tuning {
                stroke_opacity: 1.16,
                inner_opacity: 0.47,
                bloom_opacity: 0.89,
                inner_shadow: ([255.0; 3], 0.1),
                saturation: 1.2,
                brightness: 1.1,
                hue_base: 0.0,
                strength: 1.0,
            }
        } else {
            Tuning {
                stroke_opacity: 1.2,
                inner_opacity: 0.85,
                bloom_opacity: 0.5,
                inner_shadow: ([0.0; 3], 0.08),
                saturation: 1.6,
                brightness: 0.95,
                hue_base: 5.0,
                strength: 0.8,
            }
        }
    }
}

/// The band's white core and its chromatic fringes, sRGB 0..255: core, above, mid, below.
#[rustfmt::skip]
pub fn band_colors(dark: bool) -> [[f32; 3]; 4] {
    if dark {
        [[255., 255., 255.], [255., 70., 80.], [90., 255., 150.], [80., 140., 255.]]
    } else {
        [[197., 139., 255.], [255., 122., 182.], [126., 196., 255.], [45., 255., 171.]]
    }
}

/// `hue-rotate(deg) brightness(b) saturate(s)` as one 3 x 3 matrix (the W3C Filter Effects matrices the browser
/// runs; the chain is linear, so it is applied to each colour once instead of to each pixel).
pub fn filter_matrix(hue_degrees: f32, brightness: f32, saturation: f32) -> [f32; 9] {
    let rad = hue_degrees * PI / 180.0;
    let (s, c) = rad.sin_cos();
    let hue = [
        0.213 + c * 0.787 - s * 0.213,
        0.715 - c * 0.715 - s * 0.715,
        0.072 - c * 0.072 + s * 0.928,
        0.213 - c * 0.213 + s * 0.143,
        0.715 + c * 0.285 + s * 0.140,
        0.072 - c * 0.072 - s * 0.283,
        0.213 - c * 0.213 - s * 0.787,
        0.715 - c * 0.715 + s * 0.715,
        0.072 + c * 0.928 + s * 0.072,
    ]
    .map(|v| v * brightness);
    let k = saturation;
    let sat = [
        0.213 + 0.787 * k,
        0.715 - 0.715 * k,
        0.072 - 0.072 * k,
        0.213 - 0.213 * k,
        0.715 + 0.285 * k,
        0.072 - 0.072 * k,
        0.213 - 0.213 * k,
        0.715 - 0.715 * k,
        0.072 + 0.928 * k,
    ];
    let mut out = [0.0; 9];
    for row in 0..3 {
        for col in 0..3 {
            out[row * 3 + col] = (0..3).map(|k| sat[row * 3 + k] * hue[k * 3 + col]).sum();
        }
    }
    out
}

/// The matrix applied to an sRGB 0..255 colour: 0..1, clamped as the browser clamps after the chain.
pub fn apply(m: &[f32; 9], c: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|v| v / 255.0);
    [
        (m[0] * r + m[1] * g + m[2] * b).clamp(0.0, 1.0),
        (m[3] * r + m[4] * g + m[5] * b).clamp(0.0, 1.0),
        (m[6] * r + m[7] * g + m[8] * b).clamp(0.0, 1.0),
    ]
}

/// Two sRGB 0..255 colours mixed in OKLab at `t` (0 the first), so the in-betweens stay clean.
pub fn mix_oklab(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let lab = |c: [f32; 3]| linear_srgb_to_oklab(c.map(|v| decode(v / 255.0)));
    let (x, y) = (lab(a), lab(b));
    let m = Oklab {
        l: x.l + (y.l - x.l) * t,
        a: x.a + (y.a - x.a) * t,
        b: x.b + (y.b - x.b) * t,
    };
    oklab_to_linear_srgb(m).map(|v| encode(v.clamp(0.0, 1.0)) * 255.0)
}

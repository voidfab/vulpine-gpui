//! Opal: the Aura's spectrum and light painter on their own, a palette any look or layer can call.
//! Ported from Libraries.dev's packages/voice-ring (light.ts's painter and smoothSpectrum, aura.ts's SPECTRUM; MIT,
//! Copyright (c) 2026 Jakub Antalik; the notice is `LICENSE-voice-ring`). No orb in it: a caller brings a ramp and a
//! distance and gets colour and light back.
//!
//! - [`WGSL`]: the shader half, assembled before a caller's own text (Aura does: `concat!(include_str!(...opal.wgsl),
//!   ...)`): `opal_ramp(kind, accent) -> OpalRamp`, `opal_spectrum(ramp, at, hue_deg, chroma, wide) -> vec3f`,
//!   `opal_glow(dist, size, line, soft, halo, bloom, lit) -> f32`, `opal_line(dist, half_width, px) -> f32`,
//!   `opal_hot(r) -> f32`, `opal_light(color, glow, core, outer, inner, spot) -> vec4f` (premultiplied, additive), and the
//!   fringe colours `OPAL_FRINGE_OUT` and `OPAL_FRINGE_IN`.
//! - The CPU half: [`Ramp`] and its three ramps ([`Ramp::today`], [`Ramp::warm`], [`Ramp::crown`]; [`Ramp::DEFAULT`] the
//!   one Opal ships), [`spectrum`] (the same curve, for a CPU painter, a legend or a test) and [`glow`].
//! - Wide colour: the vulpine orange is display-p3 (1, 0.4, 0.06) and #ff5a00 on an 8-bit surface; [`accent`] gives the
//!   one a surface can show, and `wide` keeps the spectrum inside Display P3 (extended sRGB values for a float target)
//!   instead of clipping it to sRGB. [`crate::OrbFace::set_wide_gamut`] pins both for a style.

/// The WGSL half (see the module docs).
pub const WGSL: &str = include_str!("opal.wgsl");

/// The param a style declares to be told it draws on a wide-gamut surface (pinned 1 there, 0 elsewhere).
pub const WIDE: &str = "wide";
/// The param a style declares for an Opal coat a host turns on (the ASCII face's `opal`):
/// [`crate::OrbFace::set_opal_coat`] pins it 1 or 0.
pub const COAT: &str = "opal";
/// The colour key a style gives the accent stop, the vulpine orange (pinned to its P3 twin on a wide-gamut surface).
pub const ACCENT: &str = "vulpine";

/// The vulpine orange in Display P3.
pub const ACCENT_P3: [f32; 3] = [1.0, 0.4, 0.06];
/// The vulpine orange on an 8-bit surface.
pub const ACCENT_SRGB: &str = "#ff5a00";

/// aura.ts's SPECTRUM, clockwise from the crown: gold, coral, pink, violet, blue, azure, lilac, rose.
pub const GOLD: &str = "#ff965a";
pub const TAIL: [(f32, &str); 7] = [
    (0.12, "#ff6e78"),
    (0.24, "#ff50aa"),
    (0.4, "#be50ff"),
    (0.58, "#5a5cff"),
    (0.74, "#3c84ff"),
    (0.84, "#aa5aff"),
    (0.93, "#f068a5"),
];
/// The chromatic fringes, outside and inside (light.ts).
pub const FRINGE_OUT: [u8; 3] = [120, 232, 214];
pub const FRINGE_IN: [u8; 3] = [64, 72, 255];

fn hex(s: &str) -> [f32; 3] {
    crate::hex_rgb(s).unwrap_or([1.0; 3])
}

fn decode(c: f32) -> f32 {
    let a = c.abs();
    if a <= 0.04045 {
        c / 12.92
    } else {
        c.signum() * ((a + 0.055) / 1.055).powf(2.4)
    }
}

fn encode(c: f32) -> f32 {
    let a = c.abs();
    if a <= 0.003_130_8 {
        12.92 * c
    } else {
        c.signum() * (1.055 * a.powf(1.0 / 2.4) - 0.055)
    }
}

/// The vulpine orange a surface can show: its Display P3 twin as extended sRGB on a wide one, #ff5a00 elsewhere.
pub fn accent(wide: bool) -> [f32; 3] {
    if !wide {
        return hex(ACCENT_SRGB);
    }
    let p = ACCENT_P3.map(decode);
    let lin = [
        1.224_940_1 * p[0] - 0.224_940_4 * p[1],
        -0.042_056_9 * p[0] + 1.042_057_1 * p[1],
        -0.019_637_6 * p[0] - 0.078_636_1 * p[1] + 1.098_273_5 * p[2],
    ];
    lin.map(encode)
}

/// A ramp: up to nine stops round a ring, each its place (0..1, rising) and its colour (display values).
#[derive(Clone, Debug, PartialEq)]
pub struct Ramp {
    pub stops: Vec<(f32, [f32; 3])>,
}

impl Ramp {
    /// The kind Opal ships (`opal_ramp`'s number, Aura's `ramp` default): warm, the vulpine orange beside the coral
    /// with the gold crown kept (asked; the report gives the choice).
    pub const DEFAULT: u8 = 1;

    /// `opal_ramp(kind, accent)`'s ramp: 0 today's, 1 warm, 2 crown.
    pub fn of(kind: u8, wide: bool) -> Ramp {
        match kind {
            0 => Ramp::today(),
            1 => Ramp::warm(wide),
            _ => Ramp::crown(wide),
        }
    }

    /// Upstream's spectrum as the first films showed it: the gold at the crown.
    pub fn today() -> Ramp {
        Ramp::with_head(&[(0.0, hex(GOLD))])
    }

    /// The vulpine orange as a stop at the warm end, between the gold and the coral.
    pub fn warm(wide: bool) -> Ramp {
        Ramp::with_head(&[(0.0, hex(GOLD)), (0.06, accent(wide))])
    }

    /// The vulpine orange as the crown, in the gold's place.
    pub fn crown(wide: bool) -> Ramp {
        Ramp::with_head(&[(0.0, accent(wide))])
    }

    fn with_head(head: &[(f32, [f32; 3])]) -> Ramp {
        let mut stops = head.to_vec();
        stops.extend(TAIL.iter().map(|(at, c)| (*at, hex(c))));
        Ramp { stops }
    }
}

fn to_lab(c: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(decode);
    let l = (0.412_221_47 * r + 0.536_332_54 * g + 0.051_445_99 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn from_lab(c: [f32; 3], wide: bool) -> [f32; 3] {
    let l = (c[0] + 0.396_337_78 * c[1] + 0.215_803_76 * c[2]).powi(3);
    let m = (c[0] - 0.105_561_346 * c[1] - 0.063_854_17 * c[2]).powi(3);
    let s = (c[0] - 0.089_484_18 * c[1] - 1.291_485_5 * c[2]).powi(3);
    let lin = [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ];
    let k = if wide {
        let p3 = [
            (0.822_462_1 * lin[0] + 0.177_538 * lin[1]).clamp(0.0, 1.0),
            (0.033_194_1 * lin[0] + 0.966_805_8 * lin[1]).clamp(0.0, 1.0),
            (0.017_082_7 * lin[0] + 0.072_397_4 * lin[1] + 0.910_519_9 * lin[2]).clamp(0.0, 1.0),
        ];
        [
            1.224_940_1 * p3[0] - 0.224_940_4 * p3[1],
            -0.042_056_9 * p3[0] + 1.042_057_1 * p3[1],
            -0.019_637_6 * p3[0] - 0.078_636_1 * p3[1] + 1.098_273_5 * p3[2],
        ]
    } else {
        lin.map(|v| v.clamp(0.0, 1.0))
    };
    k.map(encode)
}

/// The ramp's colour at `at` round the ring (it wraps), its hues turned by `hue_deg` and its colourfulness scaled by
/// `chroma`: `opal_spectrum`'s twin.
pub fn spectrum(ramp: &Ramp, at: f32, hue_deg: f32, chroma: f32, wide: bool) -> [f32; 3] {
    let n = ramp.stops.len() as i32;
    let wrap = |i: i32| ((i % n) + n) % n;
    let pos = |i: i32| ramp.stops[wrap(i) as usize].0 + (i as f32 / n as f32).floor();
    let lab = |i: i32| to_lab(ramp.stops[wrap(i) as usize].1);
    let o = at - at.floor();
    let i = (1..n).rfind(|j| pos(*j) <= o).unwrap_or(0);
    let h = pos(i + 1) - pos(i);
    let t = (o - pos(i)) / h;
    let (a, b) = (lab(i), lab(i + 1));
    let (prev, next) = (lab(i - 1), lab(i + 2));
    let (da, db) = (pos(i + 1) - pos(i - 1), pos(i + 2) - pos(i));
    let (t2, t3) = (t * t, t * t * t);
    let v: [f32; 3] = std::array::from_fn(|c| {
        let ma = (b[c] - prev[c]) / da;
        let mb = (next[c] - a[c]) / db;
        (2.0 * t3 - 3.0 * t2 + 1.0) * a[c]
            + (t3 - 2.0 * t2 + t) * h * ma
            + (-2.0 * t3 + 3.0 * t2) * b[c]
            + (t3 - t2) * h * mb
    });
    let (s, c) = (hue_deg.to_radians().sin(), hue_deg.to_radians().cos());
    let ab = [
        (v[1] * c - v[2] * s) * chroma,
        (v[1] * s + v[2] * c) * chroma,
    ];
    from_lab([v[0], ab[0], ab[1]], wide)
}

fn soft_box(d: f32, w: f32, soft: f32) -> f32 {
    let k = 1.2025 / (soft * std::f32::consts::SQRT_2);
    0.5 * ((k * (w - d)).tanh() + (k * (w + d)).tanh())
}

/// `opal_glow`'s twin: the glow of one stroke at distance `dist` (the halo's four bands in units of `size`, the
/// bloom's three in units of `line`, softened by `soft`).
pub fn glow(dist: f32, size: f32, line: f32, soft: f32, halo: f32, bloom: f32, lit: f32) -> f32 {
    halo * (0.045 * soft_box(dist, 0.35 * size, soft)
        + 0.075 * soft_box(dist, 0.21 * size, soft)
        + 0.11 * soft_box(dist, 0.12 * size, soft)
        + 0.16 * soft_box(dist, 0.06 * size, soft))
        + bloom
            * lit
            * (0.05 * soft_box(dist, 8.0 * line, soft)
                + 0.11 * soft_box(dist, 4.0 * line, soft)
                + 0.2 * soft_box(dist, 2.0 * line, soft))
}

#[cfg(test)]
#[path = "opal_tests.rs"]
mod tests;

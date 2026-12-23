//! Palette looks (the palette / LUT / colormap style family): a picture snapped to a period palette, posterized in RGB
//! or OkLCh, mapped through a perceptual colormap by its lightness, or drawn as a duotone ink, each baked into a
//! [`Lut`] the surface3d palette pass samples. Pure and library-shaped: no window, no device, nothing of vulpine's.
//!
//! - **Palettes** ([`PeriodPalette`]): xterm's ANSI 16 and its 256-color table, the IBM CGA 16, the Game Boy's four
//!   greens, Nord's sixteen (a base16 scheme) and a four-color fox. The colors are published values (facts, not
//!   code); each names its source ([`PeriodPalette::provenance`]). A source color snaps to its nearest entry in OKLab.
//! - **Colormaps** ([`Colormap`]): viridis, magma and inferno (ten published stops of matplotlib's CC0 tables, as
//!   viridisLite gives them, interpolated in OKLab between the stops), turbo (Google's Apache-2.0 polynomial fit),
//!   two cosine palettes (`a + b·cos(2π(c·t + d))`, Inigo Quilez's formula with his published coefficients) and a
//!   two-stop amber LED. A source color takes the map's color at its OKLab lightness, smooth or in a few steps.
//! - **Duotone** ([`Grade::Duotone`]): a ground and an ink, the source's lightness the mix between them in OKLab
//!   (the phosphor and neon inks); [`p3_edge`] pushes an sRGB ink out to Display P3's edge at the same lightness
//!   and hue (the P3 twin, extended sRGB: vivid on a wide-gamut surface, clipped on an 8-bit one).
//! - **Baking** ([`Grade::bake`]): every look is a function of the source color, so each becomes a lookup table
//!   ([`crate::lut`]); [`Grade::sampling`] says whether its edges stay hard and [`Grade::dither_step`] how far an
//!   ordered pre-dither may move a source so it mixes between the look's neighbouring outputs.

mod file;
pub use file::{Base16, PaletteFile, PaletteFileError};
// One accent colour to a whole light and dark palette at four contrast levels (HCT).
pub mod seed;

use crate::color::{self, Oklab, Oklch};
use crate::lut::{Lut, Sampling};

/// sRGB bytes as 0..1.
const fn hex(rgb: u32) -> [f32; 3] {
    [
        ((rgb >> 16) & 0xff) as f32 / 255.0,
        ((rgb >> 8) & 0xff) as f32 / 255.0,
        (rgb & 0xff) as f32 / 255.0,
    ]
}

/// An sRGB-encoded (possibly extended) color in OKLab.
pub fn lab(rgb: [f32; 3]) -> Oklab {
    color::linear_srgb_to_oklab(rgb.map(color::decode))
}

/// An OKLab color as sRGB-encoded channels, unclipped (extended past 0..1 when it is outside sRGB).
pub fn encoded(c: Oklab) -> [f32; 3] {
    color::oklab_to_linear_srgb(c).map(color::encode)
}

fn distance2(a: Oklab, b: Oklab) -> f32 {
    (a.l - b.l).powi(2) + (a.a - b.a).powi(2) + (a.b - b.b).powi(2)
}

fn mix(a: Oklab, b: Oklab, t: f32) -> Oklab {
    Oklab {
        l: a.l + (b.l - a.l) * t,
        a: a.a + (b.a - a.a) * t,
        b: a.b + (b.b - a.b) * t,
    }
}

/// xterm's default ANSI colors (its `XTerm` app-defaults), 0 to 15.
const ANSI16: [u32; 16] = [
    0x000000, 0xcd0000, 0x00cd00, 0xcdcd00, 0x0000ee, 0xcd00cd, 0x00cdcd, 0xe5e5e5, 0x7f7f7f,
    0xff0000, 0x00ff00, 0xffff00, 0x5c5cff, 0xff00ff, 0x00ffff, 0xffffff,
];

/// The IBM CGA's sixteen (RGBI, with the brown fix at 6).
const CGA: [u32; 16] = [
    0x000000, 0x0000aa, 0x00aa00, 0x00aaaa, 0xaa0000, 0xaa00aa, 0xaa5500, 0xaaaaaa, 0x555555,
    0x5555ff, 0x55ff55, 0x55ffff, 0xff5555, 0xff55ff, 0xffff55, 0xffffff,
];

/// The Game Boy (DMG) screen's four greens, darkest first, as emulators commonly give them.
const GAME_BOY: [u32; 4] = [0x0f380f, 0x306230, 0x8bac0f, 0x9bbc0f];

/// Nord's sixteen (nord0 to nord15, arcticicestudio/nord, MIT): polar night, snow storm, frost, aurora.
const NORD: [u32; 16] = [
    0x2e3440, 0x3b4252, 0x434c5e, 0x4c566a, 0xd8dee9, 0xe5e9f0, 0xeceff4, 0x8fbcbb, 0x88c0d0,
    0x81a1c1, 0x5e81ac, 0xbf616a, 0xd08770, 0xebcb8b, 0xa3be8c, 0xb48ead,
];

/// Four colors of the fox: the terminal ground, a dark ember, the fox orange and its cream.
const FOX: [u32; 4] = [0x05070d, 0x6b1f12, 0xff8a3d, 0xf2ecdc];

/// xterm's 6x6x6 cube levels (indices 16 to 231).
const CUBE_LEVELS: [u32; 6] = [0x00, 0x5f, 0x87, 0xaf, 0xd7, 0xff];

/// A period palette a picture snaps to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PeriodPalette {
    /// xterm's sixteen ANSI colors.
    #[default]
    Ansi16,
    /// xterm's 256: the sixteen, the 6x6x6 cube and 24 grays.
    Xterm256,
    /// The IBM CGA's sixteen.
    Cga,
    /// The Game Boy's four greens.
    GameBoy,
    /// Nord, a base16 scheme's sixteen.
    Nord,
    /// Four colors of the fox.
    Fox,
}

impl PeriodPalette {
    pub const ALL: [PeriodPalette; 6] = [
        PeriodPalette::Ansi16,
        PeriodPalette::Xterm256,
        PeriodPalette::Cga,
        PeriodPalette::GameBoy,
        PeriodPalette::Nord,
        PeriodPalette::Fox,
    ];

    /// The palette in words (a caption).
    pub fn word(self) -> &'static str {
        match self {
            PeriodPalette::Ansi16 => "ANSI 16",
            PeriodPalette::Xterm256 => "xterm 256",
            PeriodPalette::Cga => "CGA 16",
            PeriodPalette::GameBoy => "Game Boy 4",
            PeriodPalette::Nord => "Nord (base16)",
            PeriodPalette::Fox => "Fox 4",
        }
    }

    /// The palette as a flag's word.
    pub fn id(self) -> &'static str {
        match self {
            PeriodPalette::Ansi16 => "ansi16",
            PeriodPalette::Xterm256 => "xterm256",
            PeriodPalette::Cga => "cga",
            PeriodPalette::GameBoy => "gameboy",
            PeriodPalette::Nord => "nord",
            PeriodPalette::Fox => "fox",
        }
    }

    pub fn parse(word: &str) -> Option<PeriodPalette> {
        PeriodPalette::ALL.into_iter().find(|p| p.id() == word)
    }

    /// Where the colors come from.
    pub fn provenance(self) -> &'static str {
        match self {
            PeriodPalette::Ansi16 => "xterm's XTerm app-defaults (colors 0-15)",
            PeriodPalette::Xterm256 => {
                "xterm's 256colres.h: the 6x6x6 cube (0, 95, 135, 175, 215, 255) and grays 8 + 10n"
            }
            PeriodPalette::Cga => "IBM CGA RGBI with the brown fix",
            PeriodPalette::GameBoy => "the DMG green screen as emulators give it",
            PeriodPalette::Nord => "arcticicestudio/nord nord0-nord15 (MIT)",
            PeriodPalette::Fox => "vulpine's ground, ember, fox orange and cream",
        }
    }

    /// The colors, sRGB-encoded.
    pub fn colors(self) -> Vec<[f32; 3]> {
        let of = |table: &[u32]| table.iter().map(|c| hex(*c)).collect();
        match self {
            PeriodPalette::Ansi16 => of(&ANSI16),
            PeriodPalette::Cga => of(&CGA),
            PeriodPalette::GameBoy => of(&GAME_BOY),
            PeriodPalette::Nord => of(&NORD),
            PeriodPalette::Fox => of(&FOX),
            PeriodPalette::Xterm256 => {
                let mut all: Vec<[f32; 3]> = of(&ANSI16);
                for r in CUBE_LEVELS {
                    for g in CUBE_LEVELS {
                        for b in CUBE_LEVELS {
                            all.push(hex((r << 16) | (g << 8) | b));
                        }
                    }
                }
                for i in 0..24u32 {
                    let v = 8 + 10 * i;
                    all.push(hex((v << 16) | (v << 8) | v));
                }
                all
            }
        }
    }

    /// The entry nearest `rgb` in OKLab, sRGB-encoded.
    pub fn snap(self, rgb: [f32; 3]) -> [f32; 3] {
        let colors = self.colors();
        let labs: Vec<Oklab> = colors.iter().map(|c| lab(*c)).collect();
        colors[nearest(lab(rgb), &labs)]
    }
}

/// The entry of `palette` nearest `c` (the first on a tie); 0 for an empty palette.
pub fn nearest(c: Oklab, palette: &[Oklab]) -> usize {
    let mut best = (0, f32::INFINITY);
    for (i, p) in palette.iter().enumerate() {
        let d = distance2(c, *p);
        if d < best.1 {
            best = (i, d);
        }
    }
    best.0
}

/// viridisLite's ten stops of matplotlib's viridis, magma and inferno (CC0 data, van der Walt and Smith).
const VIRIDIS: [u32; 10] = [
    0x440154, 0x482878, 0x3e4a89, 0x31688e, 0x26828e, 0x1f9e89, 0x35b779, 0x6dcd59, 0xb4de2c,
    0xfde725,
];
const MAGMA: [u32; 10] = [
    0x000004, 0x180f3e, 0x451077, 0x721f81, 0x9f2f7f, 0xcd4071, 0xf1605d, 0xfd9567, 0xfec98d,
    0xfcfdbf,
];
const INFERNO: [u32; 10] = [
    0x000004, 0x1b0c42, 0x4b0c6b, 0x781c6d, 0xa52c60, 0xcf4446, 0xed6925, 0xfb9a06, 0xf7d03c,
    0xfcffa4,
];

/// Turbo's polynomial fit (Anton Mikhailov, Google, 2019, Apache-2.0): red, green and blue's coefficients for
/// 1, t, t², t³, t⁴, t⁵.
const TURBO: [[f32; 6]; 3] = [
    [
        0.135_721_38,
        4.615_392_6,
        -42.660_323,
        132.131_08,
        -152.942_4,
        59.286_38,
    ],
    [
        0.091_402_61,
        2.194_188_4,
        4.842_966_6,
        -14.185_033,
        4.277_299,
        2.829_566,
    ],
    [
        0.106_673_3,
        12.641_946,
        -60.582_05,
        110.362_77,
        -89.903_11,
        27.348_25,
    ],
];

/// A cosine palette's a, b, c and d (Inigo Quilez, "palettes", 1999 / 2015).
type Cosine = [[f32; 3]; 4];
const RAINBOW: Cosine = [
    [0.5, 0.5, 0.5],
    [0.5, 0.5, 0.5],
    [1.0, 1.0, 1.0],
    [0.0, 0.33, 0.67],
];
const EMBER: Cosine = [
    [0.5, 0.5, 0.5],
    [0.5, 0.5, 0.5],
    [1.0, 0.7, 0.4],
    [0.0, 0.15, 0.20],
];

/// An amber LED: off-black to lit amber (#0A0600 to #FFB000, mdoc's amber phosphor).
const AMBER: [u32; 2] = [0x0a0600, 0xffb000];

/// A colormap: a color for every lightness 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Colormap {
    #[default]
    Viridis,
    Magma,
    Inferno,
    Turbo,
    /// The cosine rainbow (d = 0, 0.33, 0.67).
    Rainbow,
    /// A warm cosine palette (c = 1, 0.7, 0.4; d = 0, 0.15, 0.2).
    Ember,
    /// Two stops: an off LED to a lit amber one.
    AmberLed,
}

impl Colormap {
    pub const ALL: [Colormap; 7] = [
        Colormap::Viridis,
        Colormap::Magma,
        Colormap::Inferno,
        Colormap::Turbo,
        Colormap::Rainbow,
        Colormap::Ember,
        Colormap::AmberLed,
    ];

    /// The map in words (a caption).
    pub fn word(self) -> &'static str {
        match self {
            Colormap::Viridis => "viridis",
            Colormap::Magma => "magma",
            Colormap::Inferno => "inferno",
            Colormap::Turbo => "turbo",
            Colormap::Rainbow => "cosine rainbow",
            Colormap::Ember => "cosine ember",
            Colormap::AmberLed => "amber LED",
        }
    }

    /// The map as a flag's word.
    pub fn id(self) -> &'static str {
        match self {
            Colormap::Viridis => "viridis",
            Colormap::Magma => "magma",
            Colormap::Inferno => "inferno",
            Colormap::Turbo => "turbo",
            Colormap::Rainbow => "rainbow",
            Colormap::Ember => "ember",
            Colormap::AmberLed => "amber",
        }
    }

    pub fn parse(word: &str) -> Option<Colormap> {
        Colormap::ALL.into_iter().find(|m| m.id() == word)
    }

    /// Where the map comes from.
    pub fn provenance(self) -> &'static str {
        match self {
            Colormap::Viridis | Colormap::Magma | Colormap::Inferno => {
                "matplotlib's table (CC0), viridisLite's ten stops, OKLab between them"
            }
            Colormap::Turbo => "Google's turbo polynomial fit (Apache-2.0)",
            Colormap::Rainbow | Colormap::Ember => "Inigo Quilez's cosine palette formula",
            Colormap::AmberLed => "two stops, #0A0600 to #FFB000",
        }
    }

    /// The map's color at `t` (clamped to 0..1), sRGB-encoded.
    pub fn at(self, t: f32) -> [f32; 3] {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        match self {
            Colormap::Viridis => stops(&VIRIDIS, t),
            Colormap::Magma => stops(&MAGMA, t),
            Colormap::Inferno => stops(&INFERNO, t),
            Colormap::AmberLed => stops(&AMBER, t),
            Colormap::Turbo => TURBO.map(|k| {
                let mut v = 0.0;
                for (i, coefficient) in k.iter().enumerate() {
                    v += coefficient * t.powi(i as i32);
                }
                v.clamp(0.0, 1.0)
            }),
            Colormap::Rainbow => cosine(&RAINBOW, t),
            Colormap::Ember => cosine(&EMBER, t),
        }
    }
}

/// `t` along evenly spaced stops, mixed in OKLab between the two around it.
fn stops(table: &[u32], t: f32) -> [f32; 3] {
    let last = table.len() - 1;
    let x = t * last as f32;
    let i = (x.floor() as usize).min(last.saturating_sub(1));
    let (a, b) = (lab(hex(table[i])), lab(hex(table[(i + 1).min(last)])));
    encoded(mix(a, b, x - i as f32)).map(|v| v.clamp(0.0, 1.0))
}

fn cosine(p: &Cosine, t: f32) -> [f32; 3] {
    [0, 1, 2].map(|c| {
        let v = p[0][c] + p[1][c] * (std::f32::consts::TAU * (p[2][c] * t + p[3][c])).cos();
        v.clamp(0.0, 1.0)
    })
}

/// The same lightness and hue as `rgb` with the chroma pushed out to Display P3's edge (extended sRGB): an sRGB
/// ink's P3 twin. A gray stays gray.
pub fn p3_edge(rgb: [f32; 3]) -> [f32; 3] {
    let lch = lab(rgb).to_oklch();
    if lch.c < 1e-3 {
        return rgb;
    }
    let inside = |c: f32| color::in_p3(Oklch { c, ..lch }.to_oklab());
    let (mut lo, mut hi) = (lch.c.min(0.5), 0.5f32);
    if !inside(lo) {
        return encoded(color::map_to_p3(lch.to_oklab()));
    }
    while hi - lo > 1e-4 {
        let mid = (lo + hi) / 2.0;
        if inside(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    encoded(Oklch { c: lo, ..lch }.to_oklab())
}

/// Where a posterize counts its levels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Space {
    /// Each sRGB-encoded channel in `levels` steps (`levels^3` colors).
    #[default]
    Rgb,
    /// OkLCh: lightness and chroma in `levels` steps each, the hue kept.
    Oklch,
}

/// The chroma an OkLCh posterize spans (a vivid sRGB color's, about).
const CHROMA_SPAN: f32 = 0.32;

/// One look: a function of the source color, baked into a lookup table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grade {
    /// The source as it is.
    Identity,
    /// Each channel (RGB) or lightness and chroma (OkLCh) in `levels` steps (2..=16).
    Posterize { space: Space, levels: u8 },
    /// The nearest color of a palette, in OKLab.
    Snap(PeriodPalette),
    /// The map's color at the source's lightness; `steps` 0 is smooth, 2..=32 is that many flat bands.
    Colormap { map: Colormap, steps: u8 },
    /// The source's lightness as the mix from `ground` to `ink` in OKLab (sRGB-encoded, `ink` may be extended).
    Duotone { ground: [f32; 3], ink: [f32; 3] },
}

fn level_count(levels: u8) -> f32 {
    f32::from(levels.clamp(2, 16)) - 1.0
}

impl Grade {
    /// The look's color for the sRGB-encoded source `rgb` (clamped to 0..1): what its table holds at a grid point.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let rgb = rgb.map(|v| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        });
        match *self {
            Grade::Identity => rgb,
            Grade::Posterize {
                space: Space::Rgb,
                levels,
            } => {
                let n = level_count(levels);
                rgb.map(|v| (v * n).round() / n)
            }
            Grade::Posterize {
                space: Space::Oklch,
                levels,
            } => {
                let n = level_count(levels);
                let lch = lab(rgb).to_oklch();
                let snapped = Oklch {
                    l: (lch.l.clamp(0.0, 1.0) * n).round() / n,
                    c: ((lch.c / CHROMA_SPAN).clamp(0.0, 1.0) * n).round() / n * CHROMA_SPAN,
                    h: lch.h,
                };
                encoded(color::map_to_srgb(snapped.to_oklab())).map(|v| v.clamp(0.0, 1.0))
            }
            Grade::Snap(palette) => palette.snap(rgb),
            Grade::Colormap { map, steps } => {
                let t = lab(rgb).l;
                map.at(band(t, steps))
            }
            Grade::Duotone { ground, ink } => {
                let t = lab(rgb).l.clamp(0.0, 1.0);
                encoded(color::map_to_p3(mix(lab(ground), lab(ink), t)))
            }
        }
    }

    /// The look baked into a table of `side` (a snap's palette is converted to OKLab once).
    ///
    /// # Panics
    /// When `side` is outside the table's range ([`crate::lut::MIN_SIDE`]..=[`crate::lut::MAX_SIDE`]).
    pub fn bake(&self, side: usize) -> Lut {
        if let Grade::Colormap { map, steps } = *self {
            return Lut::colormap(side, map, steps);
        }
        if let Grade::Snap(palette) = *self {
            let colors = palette.colors();
            let labs: Vec<Oklab> = colors.iter().map(|c| lab(*c)).collect();
            return Lut::from_fn(side, |rgb| colors[nearest(lab(rgb), &labs)]);
        }
        Lut::from_fn(side, |rgb| self.apply(rgb))
    }

    /// Nearest for a look of flat steps (posterize, snap, banded maps), so its edges stay hard; trilinear for a
    /// smooth one.
    pub fn sampling(&self) -> Sampling {
        match *self {
            Grade::Posterize { .. } | Grade::Snap(_) => Sampling::Nearest,
            Grade::Colormap { steps, .. } if steps >= 2 => Sampling::Nearest,
            _ => Sampling::Trilinear,
        }
    }

    /// How far (in sRGB-encoded units, added to every channel) an ordered pre-dither moves a source: one step of
    /// the look, so a flat area mixes the two outputs around it in the right share; 0 for a smooth look.
    pub fn dither_step(&self) -> f32 {
        match *self {
            Grade::Posterize { levels, .. } => 1.0 / level_count(levels),
            Grade::Colormap { steps, .. } if steps >= 2 => 1.0 / f32::from(steps),
            Grade::Snap(palette) => mean_spacing(&palette.colors()),
            _ => 0.0,
        }
    }

    /// The look in words (a caption).
    pub fn word(&self) -> String {
        match *self {
            Grade::Identity => "source".into(),
            Grade::Posterize { space, levels } => {
                let space = match space {
                    Space::Rgb => "RGB",
                    Space::Oklch => "OkLCh",
                };
                format!("posterize {space} {levels}")
            }
            Grade::Snap(palette) => palette.word().into(),
            Grade::Colormap { map, steps: 0 } => map.word().into(),
            Grade::Colormap { map, steps } => format!("{} {steps} steps", map.word()),
            Grade::Duotone { .. } => "duotone".into(),
        }
    }
}

/// `t` cut into `steps` flat bands (the band's own position, 0 for the first and 1 for the last); `steps` under 2
/// leaves it smooth.
fn band(t: f32, steps: u8) -> f32 {
    if steps < 2 {
        return t;
    }
    let n = f32::from(steps);
    ((t.clamp(0.0, 1.0) * n).floor().min(n - 1.0)) / (n - 1.0)
}

/// A palette's mean distance from each color to its nearest neighbour, per channel (sRGB-encoded): the pre-dither
/// step a snap uses.
fn mean_spacing(colors: &[[f32; 3]]) -> f32 {
    if colors.len() < 2 {
        return 0.0;
    }
    let mut sum = 0.0;
    for (i, a) in colors.iter().enumerate() {
        let mut best = f32::INFINITY;
        for (j, b) in colors.iter().enumerate() {
            if i != j {
                let d = (0..3).map(|c| (a[c] - b[c]).powi(2)).sum::<f32>().sqrt();
                best = best.min(d);
            }
        }
        sum += best;
    }
    sum / colors.len() as f32 / 3f32.sqrt()
}

#[cfg(test)]
#[path = "palette_tests.rs"]
mod tests;

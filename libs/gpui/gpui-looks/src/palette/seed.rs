//! One accent colour to a whole palette: a seed, light or dark, at a contrast level from -1 to 1, read as twelve roles
//! ([`Palette12`]) through Material's HCT colour space and its dynamic scheme ([`mcu`], material-color-utilities as
//! gpui-kit-material ported it). For user themes and Admin flavours: a theme picked from one colour, legible at every
//! contrast level. Brand tokens stay as they are; nothing here is vulpine's.
//!
//! - [`scheme`]: a [`Seed`] to its twelve roles. The neutral roles and the accent are the dynamic scheme's own (tonal
//!   spot, the 2021 spec); `ok`, `warn` and `info` follow Material's custom-colour recipe, after gpui-kit-material's
//!   `SeedScheme` (MIT): the baseline scheme's success, warning and info colours harmonized toward the seed (their hue
//!   turned up to 15° toward it), at an accent's tone, held to the accents' contrast curve against the surface.
//! - [`tone`]: the colour of a hue, chroma and L* (the HCT solve), as sRGB bytes.
//!
//! What it costs: a scheme is a few hundred HCT solves on the CPU, once per theme change; it draws nothing and asks for
//! no frame.

pub mod mcu;

use mcu::contrast::ratio_of_tones;
use mcu::{
    blend::harmonize, foreground_tone, with_tone_memo, ContrastCurve, DynamicRole, DynamicScheme,
    Hct, SpecVersion, TonalPalette, Variant,
};

/// sRGB bytes.
pub type Rgb = [u8; 3];

/// What a palette is made from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seed {
    /// The accent as `0xRRGGBB`.
    pub rgb: u32,
    /// The dark palette (else the light one).
    pub dark: bool,
    /// -1 is the least contrast, 0 standard, 0.5 medium, 1 high; outside -1..1 it is clamped.
    pub contrast: f32,
}

impl Seed {
    /// A light palette at standard contrast.
    pub const fn new(rgb: u32) -> Seed {
        Seed {
            rgb: rgb & 0xff_ffff,
            dark: false,
            contrast: 0.,
        }
    }

    /// This seed, light or dark.
    pub const fn dark(self, dark: bool) -> Seed {
        Seed { dark, ..self }
    }

    /// This seed at another contrast level.
    pub const fn contrast(self, contrast: f32) -> Seed {
        Seed { contrast, ..self }
    }

    /// The dynamic scheme behind the palette (tonal spot, the 2021 spec).
    pub fn dynamic(&self) -> DynamicScheme {
        DynamicScheme::new(
            Hct::from_argb(0xff00_0000 | self.rgb),
            Variant::TonalSpot,
            self.dark,
            f64::from(self.contrast.clamp(-1., 1.)),
            SpecVersion::Spec2021,
        )
    }
}

/// Twelve roles: three grounds, a line, two inks, the accent and its ink, and four states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette12 {
    /// Below the ground: a well, an input (the lowest container in dark, the dimmed surface in light).
    pub sunken: Rgb,
    /// The page.
    pub ground: Rgb,
    /// A card or panel on the page (the high container).
    pub raised: Rgb,
    /// Hairlines and dividers (the outline variant).
    pub line: Rgb,
    /// Body text on any ground.
    pub text: Rgb,
    /// Secondary text.
    pub muted: Rgb,
    /// The accent (the primary).
    pub accent: Rgb,
    /// Text and marks on the accent.
    pub on_accent: Rgb,
    /// Good news, harmonized toward the seed.
    pub ok: Rgb,
    /// A warning, harmonized toward the seed.
    pub warn: Rgb,
    /// A failure (the scheme's error).
    pub bad: Rgb,
    /// Information, harmonized toward the seed.
    pub info: Rgb,
}

impl Palette12 {
    /// The role names, in [`Palette12::roles`]' order.
    pub const NAMES: [&'static str; 12] = [
        "sunken",
        "ground",
        "raised",
        "line",
        "text",
        "muted",
        "accent",
        "on_accent",
        "ok",
        "warn",
        "bad",
        "info",
    ];

    /// Every role with its name.
    pub fn roles(&self) -> [(&'static str, Rgb); 12] {
        let colors = [
            self.sunken,
            self.ground,
            self.raised,
            self.line,
            self.text,
            self.muted,
            self.accent,
            self.on_accent,
            self.ok,
            self.warn,
            self.bad,
            self.info,
        ];
        std::array::from_fn(|i| (Self::NAMES[i], colors[i]))
    }
}

/// The baseline scheme's state colours (md3.io's success, warning and info), which [`scheme`] turns toward the seed.
const BASELINE_OK: u32 = 0x006c4e;
const BASELINE_WARN: u32 = 0x974800;
const BASELINE_INFO: u32 = 0x0061a4;

fn rgb(argb: u32) -> Rgb {
    [(argb >> 16) as u8, (argb >> 8) as u8, argb as u8]
}

/// The twelve roles of `seed`'s palette.
pub fn scheme(seed: &Seed) -> Palette12 {
    let dynamic = seed.dynamic();
    with_tone_memo(|| {
        let role = |r: DynamicRole| rgb(dynamic.argb(r));
        Palette12 {
            sunken: role(if seed.dark {
                DynamicRole::SurfaceContainerLowest
            } else {
                DynamicRole::SurfaceDim
            }),
            ground: role(DynamicRole::Surface),
            raised: role(DynamicRole::SurfaceContainerHigh),
            line: role(DynamicRole::OutlineVariant),
            text: role(DynamicRole::OnSurface),
            muted: role(DynamicRole::OnSurfaceVariant),
            accent: role(DynamicRole::Primary),
            on_accent: role(DynamicRole::OnPrimary),
            ok: state(seed, &dynamic, BASELINE_OK),
            warn: state(seed, &dynamic, BASELINE_WARN),
            bad: role(DynamicRole::Error),
            info: state(seed, &dynamic, BASELINE_INFO),
        }
    })
}

/// A state colour: `baseline` harmonized toward the seed, at an accent's tone (40 light, 80 dark), moved until it holds
/// the accents' contrast curve (3, 4.5, 7, 7) against the surface foregrounds are measured on.
fn state(seed: &Seed, dynamic: &DynamicScheme, baseline: u32) -> Rgb {
    let palette =
        TonalPalette::from_argb(harmonize(0xff00_0000 | baseline, 0xff00_0000 | seed.rgb));
    let surface = if seed.dark {
        DynamicRole::SurfaceBright
    } else {
        DynamicRole::SurfaceDim
    };
    let mut tone = if seed.dark { 80. } else { 40. };
    let needed = ContrastCurve::new(3., 4.5, 7., 7.).get(dynamic.contrast_level);
    let surface_tone = dynamic.tone(surface);
    if ratio_of_tones(surface_tone, tone) < needed {
        tone = foreground_tone(surface_tone, needed);
    }
    rgb(palette.tone(tone))
}

/// The sRGB colour of a hue (degrees), chroma and L* (0 to 100): the HCT solve. A chroma out of reach at that hue and
/// L* is reduced to the most the gamut holds; the L* is kept.
pub fn tone(hue: f64, chroma: f64, l_star: f64) -> Rgb {
    rgb(Hct::from_hct(hue, chroma, l_star).argb())
}

#[cfg(test)]
#[path = "seed_tests.rs"]
mod tests;

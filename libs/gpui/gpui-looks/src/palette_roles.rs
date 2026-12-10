//! Palette roles: any palette read as three roles (its darkest color, its most chromatic middle color and its lightest)
//! and six operations on them, so one shader takes any palette without knowing its colors. The WGSL is the registry's
//! prelude ([`crate::registry::PRELUDE`], `src/wgsl/palette_roles.wgsl`); this is its CPU twin, the same math in the
//! same order, which the tests hold. The role names follow @arraypress/shaders' palette helpers (MIT); the math is
//! written here, in OKLab, on [`crate::color`]'s conversions.
//!
//! Colors are linear sRGB. [`Pal3::from_srgb`] takes a palette as the kit's tables give it (sRGB-encoded, e.g.
//! [`crate::palette::PeriodPalette::colors`]) and picks the three roles.

use crate::color::{self, Oklab};

type Rgb = [f32; 3];

/// A palette by role: three linear-sRGB colors (the WGSL prelude's `Pal3`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pal3 {
    pub dark: Rgb,
    pub mid: Rgb,
    pub light: Rgb,
}

fn lab(c: Rgb) -> Oklab {
    color::linear_srgb_to_oklab(c)
}

fn rgb(c: Oklab) -> Rgb {
    color::oklab_to_linear_srgb(c)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `a` to `b` at `t`, mixed in OKLab (the prelude's `role_mix`).
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let (a, b) = (lab(a), lab(b));
    rgb(Oklab {
        l: lerp(a.l, b.l, t),
        a: lerp(a.a, b.a, t),
        b: lerp(a.b, b.b, t),
    })
}

fn chroma(c: Oklab) -> f32 {
    (c.a * c.a + c.b * c.b).sqrt()
}

impl Pal3 {
    /// The roles of a palette given sRGB-encoded (the kit's tables): the darkest and the lightest by OKLab lightness,
    /// and the most chromatic of the others as the middle; with two colors, the middle is their OKLab midpoint, with
    /// one, all three are it. None for an empty palette.
    pub fn from_srgb(colors: &[Rgb]) -> Option<Pal3> {
        let linear: Vec<Rgb> = colors.iter().map(|c| c.map(color::decode)).collect();
        let mut by_l: Vec<(f32, Rgb)> = linear.iter().map(|&c| (lab(c).l, c)).collect();
        by_l.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (&(_, dark), &(_, light)) = (by_l.first()?, by_l.last()?);
        let mid = match by_l.len() {
            1 => dark,
            2 => mix(dark, light, 0.5),
            _ => {
                by_l[1..by_l.len() - 1]
                    .iter()
                    .max_by(|a, b| chroma(lab(a.1)).total_cmp(&chroma(lab(b.1))))?
                    .1
            }
        };
        Some(Pal3 { dark, mid, light })
    }

    /// The palette's color at lightness `l` (0 its dark, 0.5 its middle, 1 its light), mixed in OKLab (`pal_at_luma`).
    pub fn at_luma(&self, l: f32) -> Rgb {
        let t = l.clamp(0.0, 1.0);
        if t < 0.5 {
            mix(self.dark, self.mid, t * 2.0)
        } else {
            mix(self.mid, self.light, t * 2.0 - 1.0)
        }
    }

    /// `c` lifted toward the light by `t` (0 unchanged, 1 the light) (`pal_lift`).
    pub fn lift(&self, c: Rgb, t: f32) -> Rgb {
        mix(c, self.light, t.clamp(0.0, 1.0))
    }

    /// `c` lowered toward the dark by `t` (0 unchanged, 1 the dark) (`pal_lower`).
    pub fn lower(&self, c: Rgb, t: f32) -> Rgb {
        mix(c, self.dark, t.clamp(0.0, 1.0))
    }

    /// Dark, middle, light and back to dark as `t` runs over 0..1, wrapping (`pal_loop3`).
    pub fn loop3(&self, t: f32) -> Rgb {
        let x = (t - t.floor()) * 3.0;
        if x < 1.0 {
            mix(self.dark, self.mid, x)
        } else if x < 2.0 {
            mix(self.mid, self.light, x - 1.0)
        } else {
            mix(self.light, self.dark, x - 2.0)
        }
    }
}

/// `c` with its OKLab chroma scaled by 1 + `t` (-1 its grey, 0 unchanged), lightness and hue kept (`pal_vivid`).
pub fn vivid(c: Rgb, t: f32) -> Rgb {
    let o = lab(c);
    let k = (1.0 + t).max(0.0);
    rgb(Oklab {
        l: o.l,
        a: o.a * k,
        b: o.b * k,
    })
}

/// `c` with its OKLab hue turned by `turns` (1 a full circle), lightness and chroma kept (`pal_hue_turn`).
pub fn hue_turn(c: Rgb, turns: f32) -> Rgb {
    let o = lab(c);
    let (s, k) = (turns * std::f32::consts::TAU).sin_cos();
    rgb(Oklab {
        l: o.l,
        a: o.a * k - o.b * s,
        b: o.a * s + o.b * k,
    })
}

/// The WGSL functions the prelude defines, by the Rust twin's names (`at_luma` is `pal_at_luma`, ...).
pub const ROLES: [&str; 6] = [
    "pal_at_luma",
    "pal_lift",
    "pal_lower",
    "pal_vivid",
    "pal_hue_turn",
    "pal_loop3",
];

#[cfg(test)]
#[path = "palette_roles_tests.rs"]
mod tests;

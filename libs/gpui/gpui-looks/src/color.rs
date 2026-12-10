//! Oklch and Oklab colors that keep their chroma.
//!
//! gpui-component's `oklch()` converts to sRGB and clips each channel to 0..1, so a vivid color (Glyph's
//! `oklch(0.577 0.245 27.325)` red, a chroma ramp past sRGB's edge) loses chroma and shifts hue before GPUI sees it. These
//! keep the value: [`oklch`] and [`oklab`] return a [`gpui::Rgba`] in extended sRGB (sRGB-encoded channels that may
//! lie outside 0..1), mapped into Display P3 by CSS Color 4's chroma reduction when the color is past P3. A
//! wide-gamut window ([`crate::wide_gamut`]) shows it as WebKit shows the same CSS; an 8-bit window clips it per
//! channel, as it clipped gpui-component's.
//!
//! [`parse`] reads a theme token: `#rrggbb`, `#rrggbbaa`, `oklch(L C H [/ A])` and `oklab(L a b [/ A])`, with CSS's
//! percentages (`L` 100% = 1, `C`/`a`/`b` 100% = 0.4, `A` 100% = 1) and an optional `deg` on `H`.

use gpui::Rgba;

/// An Oklab color (`l` 0..1, `a` and `b` about -0.4..0.4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklab {
    pub l: f32,
    pub a: f32,
    pub b: f32,
}

/// An Oklch color (`l` 0..1, `c` 0..about 0.4, `h` in degrees).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Oklch {
    pub l: f32,
    pub c: f32,
    pub h: f32,
}

impl Oklch {
    pub fn to_oklab(self) -> Oklab {
        let h = self.h.to_radians();
        Oklab {
            l: self.l,
            a: self.c * h.cos(),
            b: self.c * h.sin(),
        }
    }
}

impl Oklab {
    pub fn to_oklch(self) -> Oklch {
        let c = (self.a * self.a + self.b * self.b).sqrt();
        let h = self.b.atan2(self.a).to_degrees().rem_euclid(360.0);
        Oklch { l: self.l, c, h }
    }
}

type Rgb = [f32; 3];

fn mul(m: &[[f32; 3]; 3], v: Rgb) -> Rgb {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

/// Oklab to linear sRGB (Ottosson's matrices).
pub fn oklab_to_linear_srgb(c: Oklab) -> Rgb {
    let l_ = c.l + 0.396_337_78 * c.a + 0.215_803_76 * c.b;
    let m_ = c.l - 0.105_561_346 * c.a - 0.063_854_17 * c.b;
    let s_ = c.l - 0.089_484_18 * c.a - 1.291_485_5 * c.b;
    let lms = [l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_];
    mul(
        &[
            [4.076_741_7, -3.307_711_6, 0.230_969_94],
            [-1.268_438, 2.609_757_4, -0.341_319_38],
            [-0.004_196_086_3, -0.703_418_6, 1.707_614_7],
        ],
        lms,
    )
}

/// Linear sRGB to Oklab.
pub fn linear_srgb_to_oklab(rgb: Rgb) -> Oklab {
    let lms = mul(
        &[
            [0.412_221_46, 0.536_332_55, 0.051_445_995],
            [0.211_903_5, 0.680_699_5, 0.107_396_96],
            [0.088_302_46, 0.281_718_85, 0.629_978_7],
        ],
        rgb,
    );
    let [l_, m_, s_] = lms.map(f32::cbrt);
    Oklab {
        l: 0.210_454_26 * l_ + 0.793_617_8 * m_ - 0.004_072_047 * s_,
        a: 1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_,
        b: 0.025_904_037 * l_ + 0.782_771_77 * m_ - 0.808_675_77 * s_,
    }
}

/// Linear sRGB to linear Display P3 (D65 both).
pub fn linear_srgb_to_p3(rgb: Rgb) -> Rgb {
    mul(
        &[
            [0.822_462_1, 0.177_538, 0.0],
            [0.033_194_2, 0.966_805_8, 0.0],
            [0.017_082_7, 0.072_397_4, 0.910_519_9],
        ],
        rgb,
    )
}

/// Linear Display P3 to linear sRGB.
pub fn linear_p3_to_srgb(rgb: Rgb) -> Rgb {
    mul(
        &[
            [1.224_940_1, -0.224_940_4, 0.0],
            [-0.042_056_9, 1.042_057_1, 0.0],
            [-0.019_637_6, -0.078_636_1, 1.098_273_5],
        ],
        rgb,
    )
}

/// The sRGB transfer curve, extended to negative values by symmetry (as extended sRGB and CSS define it).
pub fn encode(x: f32) -> f32 {
    let a = x.abs();
    let v = if a <= 0.003_130_8 {
        12.92 * a
    } else {
        1.055 * a.powf(1.0 / 2.4) - 0.055
    };
    v.copysign(x)
}

/// The inverse of [`encode`].
pub fn decode(x: f32) -> f32 {
    let a = x.abs();
    let v = if a <= 0.040_45 {
        a / 12.92
    } else {
        ((a + 0.055) / 1.055).powf(2.4)
    };
    v.copysign(x)
}

const EPS: f32 = 1e-4;

fn in_unit(rgb: Rgb) -> bool {
    rgb.iter().all(|v| (-EPS..=1.0 + EPS).contains(v))
}

/// Whether an Oklab color lies in sRGB.
pub fn in_srgb(c: Oklab) -> bool {
    in_unit(oklab_to_linear_srgb(c))
}

/// Whether an Oklab color lies in Display P3.
pub fn in_p3(c: Oklab) -> bool {
    in_unit(linear_srgb_to_p3(oklab_to_linear_srgb(c)))
}

fn delta_eok(x: Oklab, y: Oklab) -> f32 {
    ((x.l - y.l).powi(2) + (x.a - y.a).powi(2) + (x.b - y.b).powi(2)).sqrt()
}

/// A color clipped per channel in a gamut's linear space (`to` into it, `from` back to linear sRGB), as Oklab.
fn clip_in(c: Oklab, to: fn(Rgb) -> Rgb, from: fn(Rgb) -> Rgb) -> Oklab {
    let inside = to(oklab_to_linear_srgb(c)).map(|v| v.clamp(0.0, 1.0));
    linear_srgb_to_oklab(from(inside))
}

/// CSS Color 4's gamut mapping (§13.2.2, binary search on chroma with a local MINDE of 0.02 ΔEOK): the color with
/// the same lightness and hue whose chroma is cut until clipping it moves it less than a just-noticeable difference.
fn gamut_map(
    c: Oklab,
    inside: fn(Oklab) -> bool,
    to: fn(Rgb) -> Rgb,
    from: fn(Rgb) -> Rgb,
) -> Oklab {
    const JND: f32 = 0.02;
    if c.l >= 1.0 {
        return Oklab {
            l: 1.0,
            a: 0.0,
            b: 0.0,
        };
    }
    if c.l <= 0.0 {
        return Oklab {
            l: 0.0,
            a: 0.0,
            b: 0.0,
        };
    }
    if inside(c) {
        return c;
    }
    let lch = c.to_oklch();
    let at = |chroma: f32| Oklch { c: chroma, ..lch }.to_oklab();
    let mut clipped = clip_in(c, to, from);
    if delta_eok(clipped, c) < JND {
        return clipped;
    }
    let (mut min, mut max, mut min_inside) = (0.0f32, lch.c, true);
    while max - min > EPS {
        let chroma = (min + max) / 2.0;
        let current = at(chroma);
        if min_inside && inside(current) {
            min = chroma;
            continue;
        }
        clipped = clip_in(current, to, from);
        let e = delta_eok(clipped, current);
        if e < JND {
            if JND - e < EPS {
                return clipped;
            }
            min_inside = false;
            min = chroma;
        } else {
            max = chroma;
        }
    }
    clipped
}

fn identity(rgb: Rgb) -> Rgb {
    rgb
}

/// An Oklab color mapped into Display P3 (CSS Color 4), as extended sRGB.
pub fn map_to_p3(c: Oklab) -> Oklab {
    gamut_map(c, in_p3, linear_srgb_to_p3, linear_p3_to_srgb)
}

/// An Oklab color mapped into sRGB (CSS Color 4): what a CSS engine shows on an sRGB screen.
pub fn map_to_srgb(c: Oklab) -> Oklab {
    gamut_map(c, in_srgb, identity, identity)
}

fn to_rgba(c: Oklab, alpha: f32) -> Rgba {
    let [r, g, b] = oklab_to_linear_srgb(c).map(encode);
    Rgba { r, g, b, a: alpha }
}

/// An Oklab color in extended sRGB, unclipped, mapped into P3 when it is past P3.
pub fn oklab(l: f32, a: f32, b: f32, alpha: f32) -> Rgba {
    to_rgba(map_to_p3(Oklab { l, a, b }), alpha)
}

/// An Oklch color (hue in degrees) in extended sRGB, unclipped, mapped into P3 when it is past P3.
pub fn oklch(l: f32, c: f32, h: f32, alpha: f32) -> Rgba {
    to_rgba(map_to_p3(Oklch { l, c, h }.to_oklab()), alpha)
}

/// The same color clipped per channel to sRGB: what gpui-component's `oklch()` gives and an 8-bit window shows
/// (the Vivid tile's twin).
pub fn clipped_srgb(c: Rgba) -> Rgba {
    Rgba {
        r: c.r.clamp(0.0, 1.0),
        g: c.g.clamp(0.0, 1.0),
        b: c.b.clamp(0.0, 1.0),
        a: c.a,
    }
}

/// Whether a color's channels lie outside 0..1 (it needs a wide-gamut window to show as it is).
pub fn is_extended(c: Rgba) -> bool {
    [c.r, c.g, c.b]
        .iter()
        .any(|v| !(-EPS..=1.0 + EPS).contains(v))
}

/// A color's Oklab coordinates (its channels extended sRGB).
pub fn rgba_to_oklab(c: Rgba) -> Oklab {
    linear_srgb_to_oklab([c.r, c.g, c.b].map(decode))
}

/// A theme token as a color: `#rrggbb`, `#rrggbbaa`, `oklch(...)` or `oklab(...)`; None for anything else.
pub fn parse(token: &str) -> Option<Rgba> {
    let token = token.trim();
    if let Some(digits) = token.strip_prefix('#') {
        let v = u32::from_str_radix(digits, 16).ok()?;
        return match digits.len() {
            6 => Some(gpui::rgb(v)),
            8 => Some(gpui::rgba(v)),
            _ => None,
        };
    }
    let lower = token.to_ascii_lowercase();
    let (space, rest) = lower.split_once('(')?;
    let body = rest.strip_suffix(')')?;
    let (channels, alpha) = match body.split_once('/') {
        Some((c, a)) => (c, Some(a.trim())),
        None => (body, None),
    };
    let parts: Vec<&str> = channels.split_whitespace().collect();
    if parts.len() != 3 {
        return None;
    }
    let alpha = match alpha {
        Some(a) => number(a, 1.0)?.clamp(0.0, 1.0),
        None => 1.0,
    };
    let l = number(parts[0], 1.0)?;
    match space.trim() {
        "oklch" => {
            let c = number(parts[1], 0.4)?.max(0.0);
            let h = parts[2]
                .strip_suffix("deg")
                .unwrap_or(parts[2])
                .parse::<f32>()
                .ok()?;
            Some(oklch(l, c, h, alpha))
        }
        "oklab" => Some(oklab(
            l,
            number(parts[1], 0.4)?,
            number(parts[2], 0.4)?,
            alpha,
        )),
        _ => None,
    }
}

/// A CSS number, or a percentage of `full`.
fn number(text: &str, full: f32) -> Option<f32> {
    match text.strip_suffix('%') {
        Some(p) => p.parse::<f32>().ok().map(|v| v / 100.0 * full),
        None => text.parse::<f32>().ok(),
    }
    .filter(|v| v.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn srgb_round_trips_through_oklab() {
        for hex in [
            0xff0000u32,
            0x00ff00,
            0x0000ff,
            0x0f172a,
            0x6fd3ff,
            0xffffff,
            0x808080,
        ] {
            let c = gpui::rgb(hex);
            let back = to_rgba(rgba_to_oklab(c), 1.0);
            assert!(
                close(back.r, c.r, 1e-3) && close(back.g, c.g, 1e-3) && close(back.b, c.b, 1e-3),
                "{hex:06x}: {back:?}"
            );
        }
        // sRGB red is Oklab (0.628, 0.225, 0.126), Ottosson's published value.
        let red = rgba_to_oklab(gpui::rgb(0xff0000));
        assert!(
            close(red.l, 0.628, 2e-3) && close(red.a, 0.225, 2e-3) && close(red.b, 0.126, 2e-3)
        );
    }

    #[test]
    fn a_vivid_red_keeps_its_chroma_past_srgb() {
        // The design's color: outside sRGB, inside P3.
        let lab = Oklch {
            l: 0.65,
            c: 0.29,
            h: 25.0,
        }
        .to_oklab();
        assert!(!in_srgb(lab) && in_p3(lab), "{lab:?}");
        let c = oklch(0.65, 0.29, 25.0, 1.0);
        assert!(c.r > 1.0, "the red channel is past sRGB: {c:?}");
        assert!(c.g < 0.0 || c.b < 0.0, "a channel below zero: {c:?}");
        assert!(is_extended(c));
        // In P3 it is not mapped: its Oklab comes back.
        let back = rgba_to_oklab(c);
        assert!(delta_eok(back, lab) < 1e-3, "{back:?} vs {lab:?}");
        // The clipped twin is a different color: its hue moves and its chroma drops.
        let twin = rgba_to_oklab(clipped_srgb(c)).to_oklch();
        assert!(twin.c < 0.29 - 0.03, "{twin:?}");
    }

    #[test]
    fn colors_past_p3_are_cut_to_its_edge_with_their_hue() {
        let far = Oklch {
            l: 0.7,
            c: 0.4,
            h: 145.0,
        };
        assert!(!in_p3(far.to_oklab()));
        let mapped = map_to_p3(far.to_oklab());
        let lch = mapped.to_oklch();
        assert!(
            in_p3(mapped)
                || delta_eok(
                    clip_in(mapped, linear_srgb_to_p3, linear_p3_to_srgb),
                    mapped
                ) < 0.02
        );
        assert!(lch.c < 0.4 && lch.c > 0.2, "{lch:?}");
        assert!(close(lch.l, 0.7, 0.02), "{lch:?}");
        assert!(close(lch.h, 145.0, 2.0), "{lch:?}");
        // Lightness at or past the ends is white or black.
        assert_eq!(
            map_to_p3(Oklab {
                l: 1.2,
                a: 0.1,
                b: 0.0
            }),
            Oklab {
                l: 1.0,
                a: 0.0,
                b: 0.0
            }
        );
        // sRGB colors are in P3 and come back as they were.
        let slate = rgba_to_oklab(gpui::rgb(0x334155));
        assert_eq!(map_to_p3(slate), slate);
        // The sRGB map of a P3 color lands in sRGB.
        let red = Oklch {
            l: 0.65,
            c: 0.29,
            h: 25.0,
        }
        .to_oklab();
        let s = map_to_srgb(red);
        assert!(in_unit(
            oklab_to_linear_srgb(s).map(|v| v.clamp(-0.01, 1.01))
        ));
    }

    #[test]
    fn tokens_parse_as_css_reads_them() {
        assert_eq!(parse("#0f172a"), Some(gpui::rgb(0x0f172a)));
        assert_eq!(parse("#0f172a80"), Some(gpui::rgba(0x0f172a80)));
        assert_eq!(parse("#fff"), None);
        assert_eq!(parse("nope"), None);
        assert_eq!(parse("oklch(0.5 0.1)"), None);
        assert_eq!(parse("hsl(0 0 0)"), None);
        let a = parse("oklch(0.65 0.29 25)").unwrap();
        let pct = parse("oklch(65% 72.5% 25deg)").unwrap();
        assert!(close(pct.r, a.r, 1e-4) && close(pct.g, a.g, 1e-4) && close(pct.b, a.b, 1e-4));
        assert_eq!(parse("OKLCH( 0.65 0.29 25 )"), Some(a));
        let half = parse("oklch(0.65 0.29 25 / 0.5)").unwrap();
        assert_eq!((half.r, half.a), (a.r, 0.5));
        assert_eq!(parse("oklch(0.65 0.29 25 / 50%)"), Some(half));
        // oklab: white, and Ottosson's sRGB red.
        let white = parse("oklab(1 0 0)").unwrap();
        assert!(
            close(white.r, 1.0, 1e-3) && close(white.g, 1.0, 1e-3) && close(white.b, 1.0, 1e-3)
        );
        let red = parse("oklab(0.62796 0.22486 0.12585)").unwrap();
        assert!(
            close(red.r, 1.0, 2e-3) && close(red.g, 0.0, 2e-3) && close(red.b, 0.0, 2e-3),
            "{red:?}"
        );
        // Glyph's light destructive red is past sRGB; Tailwind's red-500 is not.
        assert!(is_extended(parse("oklch(0.577 0.245 27.325)").unwrap()));
        assert!(!is_extended(parse("oklch(0.63 0.245 25)").unwrap()));
    }
}

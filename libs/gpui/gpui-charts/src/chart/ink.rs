//! A contrast-safe ink rule for chart series. A series color must read as a mark on every ground
//! its chart may sit on (a dark card and a light one: the appearance can flip under it), so each color keeps its hue
//! and moves only in lightness (Oklab L) to the nearest lightness that stands [`MARKS`] (3:1, WCAG 1.4.11) over every
//! ground; where none does, the lightness that stands furthest from the nearest ground. A color already standing its
//! ratio is not touched.
//!
//! Two ink boosts ride with it, for colored series that replace gray hairlines (a pale tint at a hairline width all but
//! vanishes): [`stroke`] widens a line by [`STROKE_SCALE`] and [`alpha`] lifts its opacity to [`ALPHA_FLOOR`] at
//! least. The rule follows lieflat-charts' color presets (PolyForm Noncommercial: the idea only, rewritten here, no
//! code or values taken).
//!
//! [`series`] makes a caller's colors safe; [`palette`] makes `n` safe series hues spaced by the golden angle from a
//! start hue. Library-shaped: colors in, colors out, nothing about what they mean.

use gpui::Rgba;

use vulpine_gpui_components::theme::contrast;
use vulpine_gpui_looks::color::{encode, map_to_srgb, oklab_to_linear_srgb, rgba_to_oklab, Oklch};

/// The ratio a chart's marks stand over every ground (WCAG 2.2, 1.4.11 non-text contrast).
pub const MARKS: f64 = 3.0;
/// A colored series line is this much wider than a gray hairline would be.
pub const STROKE_SCALE: f32 = 1.8;
/// A colored series is drawn at least this opaque.
pub const ALPHA_FLOOR: f32 = 0.85;
/// The lightness steps searched, 0..1.
const STEPS: u16 = 400;
/// The golden angle, degrees: neighboring palette hues land far apart for any count.
const GOLDEN: f32 = 137.507_77;

/// The least ratio `ink` stands over any of `grounds` (infinite over none).
pub fn least(ink: Rgba, grounds: &[Rgba]) -> f64 {
    grounds
        .iter()
        .map(|g| contrast(opaque(ink), opaque(*g)))
        .fold(f64::INFINITY, f64::min)
}

fn opaque(c: Rgba) -> Rgba {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() / 255.0;
    Rgba {
        r: q(c.r),
        g: q(c.g),
        b: q(c.b),
        a: 1.0,
    }
}

/// The sRGB color at lightness `l` with `c`'s hue and chroma (chroma reduced into sRGB where it falls outside).
fn at_lightness(lch: Oklch, l: f32, alpha: f32) -> Rgba {
    let lab = map_to_srgb(Oklch { l, ..lch }.to_oklab());
    let [r, g, b] = oklab_to_linear_srgb(lab).map(encode);
    let mut out = opaque(Rgba { r, g, b, a: 1.0 });
    out.a = alpha;
    out
}

/// `ink` made safe over `grounds`: as it is when it already stands [`MARKS`] over each; else its hue at the nearest
/// lightness that does; else (no lightness does: grounds on both sides of the middle, close together) its hue at the
/// lightness that stands furthest from the nearest ground. Alpha is kept.
pub fn safe(ink: Rgba, grounds: &[Rgba]) -> Rgba {
    if least(ink, grounds) >= MARKS {
        return ink;
    }
    let lch = rgba_to_oklab(opaque(ink)).to_oklch();
    let mut nearest: Option<(f32, Rgba)> = None;
    let mut best: Option<(f64, Rgba)> = None;
    for step in 0..=STEPS {
        let l = f32::from(step) / f32::from(STEPS);
        let c = at_lightness(lch, l, ink.a);
        let ratio = least(c, grounds);
        if ratio >= MARKS {
            let off = (l - lch.l).abs();
            if nearest.is_none_or(|(d, _)| off < d) {
                nearest = Some((off, c));
            }
        }
        if best.is_none_or(|(r, _)| ratio > r) {
            best = Some((ratio, c));
        }
    }
    nearest
        .map(|(_, c)| c)
        .or(best.map(|(_, c)| c))
        .unwrap_or(ink)
}

/// Every one of `inks` made [`safe`] over `grounds`, in order.
pub fn series(inks: &[Rgba], grounds: &[Rgba]) -> Vec<Rgba> {
    inks.iter().map(|c| safe(*c, grounds)).collect()
}

/// `n` series hues spaced by the golden angle from `start` (degrees) at a moderate chroma, each made [`safe`] over
/// `grounds`.
pub fn palette(n: usize, start: f32, grounds: &[Rgba]) -> Vec<Rgba> {
    (0..n)
        .map(|i| {
            let h = (start + GOLDEN * i as f32).rem_euclid(360.0);
            let lch = Oklch { l: 0.7, c: 0.14, h };
            safe(at_lightness(lch, 0.7, 1.0), grounds)
        })
        .collect()
}

/// A colored series' line width for a gray hairline's `width`.
pub fn stroke(width: f32) -> f32 {
    width * STROKE_SCALE
}

/// A colored series' opacity: at least [`ALPHA_FLOOR`].
pub fn alpha(a: f32) -> f32 {
    a.clamp(ALPHA_FLOOR, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::{rgb, ChartTokens};
    use vulpine_gpui_looks::color::parse;

    /// The two grounds a chart card sits on: the dark card and the light one.
    fn grounds() -> [Rgba; 2] {
        [rgb(0x161a21), rgb(0xf7f8fa)]
    }

    fn hue(c: Rgba) -> f32 {
        rgba_to_oklab(c).to_oklch().h
    }

    fn hue_gap(a: f32, b: f32) -> f32 {
        let d = (a - b).rem_euclid(360.0);
        d.min(360.0 - d)
    }

    #[test]
    fn every_series_colour_clears_contrast_against_both_grounds() {
        let tokens = ChartTokens::default();
        let inks: Vec<Rgba> = tokens
            .series
            .iter()
            .chain([&tokens.line, &tokens.warn])
            .filter_map(|t| parse(t))
            .collect();
        assert!(inks.len() >= 6, "the shipped series");
        // Today the series are pale tints made for a dark card: on the light card most fail.
        assert!(
            inks.iter().any(|c| least(*c, &grounds()) < MARKS),
            "the rule has something to do"
        );
        for (raw, safe) in inks.iter().zip(series(&inks, &grounds())) {
            for g in grounds() {
                let r = contrast(opaque(safe), g);
                assert!(r >= MARKS, "{raw:?} -> {safe:?}: {r:.2}:1 over {g:?}");
            }
        }
        for ink in palette(8, 45.0, &grounds()) {
            assert!(least(ink, &grounds()) >= MARKS, "palette {ink:?}");
        }
    }

    #[test]
    fn the_hue_stays_and_a_safe_colour_is_untouched() {
        let fox = rgb(0xff7a3d);
        let made = safe(fox, &grounds());
        assert!(hue_gap(hue(fox), hue(made)) < 6.0, "{fox:?} -> {made:?}");
        // A mid color already standing 3:1 over both grounds comes back as it went in.
        let mid = rgb(0x2f6fd6);
        assert!(least(mid, &grounds()) >= MARKS);
        assert_eq!(safe(mid, &grounds()), mid);
        // Over the dark card alone, the pale tints are already marks: nothing moves.
        let sky = rgb(0x6fd3ff);
        assert_eq!(safe(sky, &grounds()[..1]), sky);
    }

    #[test]
    fn grounds_with_no_safe_lightness_get_the_furthest() {
        // A dim gray and a pale one: black stands under 3:1 over the dim one and white under 3:1 over the pale one,
        // so nothing stands 3:1 over both, and the ink goes where it stands furthest from the nearer (white, 2.96:1).
        let grey = [rgb(0x545454), rgb(0x969696)];
        assert!(least(rgb(0x000000), &grey) < MARKS && least(rgb(0xffffff), &grey) < MARKS);
        let made = safe(rgb(0x7f7f90), &grey);
        let r = least(made, &grey);
        assert!(r > 2.9 && r < MARKS, "{made:?}: {r:.2}");
    }

    #[test]
    fn palette_hues_spread_and_the_boosts_widen_and_lift() {
        let p = palette(6, 30.0, &grounds());
        for w in p.windows(2) {
            assert!(hue_gap(hue(w[0]), hue(w[1])) > 60.0, "{w:?}");
        }
        assert!((stroke(1.0) - 1.8).abs() < 1e-6);
        assert_eq!(alpha(0.4), ALPHA_FLOOR);
        assert_eq!(alpha(1.0), 1.0);
        let faded = Rgba {
            a: 0.4,
            ..rgb(0x6fd3ff)
        };
        assert_eq!(safe(faded, &grounds()).a, 0.4, "alpha is the caller's");
    }
}

//! Painting the cells: batched rounded quads, a soft bloom under the lit ones, a little white in the brightest core
//! (neko's `PixelGlyphRenderer.draw`, MIT, Copyright (c) 2026 Neko contributors). A glyph is one labeled node
//! (`Role::Image`, named by the caller, the activity's word as the value); its cells are decoration.

use gpui::{div, px, Div, ElementId, ParentElement, Rgba, Role, Styled};

use super::cells::Activity;
use super::mark::Mark;
use crate::a11y::{labeled, Name, Node};
use crate::theme::{self, ink, Tone};

/// A colour from OKLCH (lightness 0..1, chroma, hue in degrees), clipped to sRGB.
pub fn oklch(l: f32, c: f32, h: f32) -> Rgba {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l3, m3, s3) = (l_.powi(3), m_.powi(3), s_.powi(3));
    let lin = [
        4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3,
        -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_4 * s3,
        -0.004_196_086 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3,
    ];
    let gamma = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.003_130_8 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    Rgba {
        r: gamma(lin[0]),
        g: gamma(lin[1]),
        b: gamma(lin[2]),
        a: 1.0,
    }
}

/// The activity's hue: chroma is high on purpose, these are the only saturated pixels in a row.
pub fn color(activity: Activity) -> Rgba {
    match activity {
        Activity::Thinking => oklch(0.70, 0.17, 275.0),
        Activity::Analyzing => oklch(0.77, 0.16, 58.0),
        Activity::Reading => oklch(0.66, 0.21, 25.0),
        Activity::Creating => oklch(0.75, 0.15, 355.0),
        Activity::Debugging => oklch(0.72, 0.15, 242.0),
        Activity::Watching => oklch(0.78, 0.19, 148.0),
        Activity::NeedsYou => ink(Tone::Warn),
        Activity::Ready => ink(Tone::Info),
        Activity::Done => ink(Tone::Ok),
        Activity::Failed => ink(Tone::Bad),
        Activity::Idle => ink(Tone::Muted),
    }
}

fn alpha(c: Rgba, a: f32) -> Rgba {
    Rgba { a, ..c }
}

/// Mixes `c` toward white by `t`: the lit core.
fn toward_white(c: Rgba, t: f32) -> Rgba {
    Rgba {
        r: c.r + (1.0 - c.r) * t,
        g: c.g + (1.0 - c.g) * t,
        b: c.b + (1.0 - c.b) * t,
        a: c.a,
    }
}

/// One square cell at (`left`, `top`), `size` wide, in `fill`.
fn quad(left: f32, top: f32, size: f32, round: f32, fill: Rgba) -> Div {
    div()
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(size))
        .h(px(size))
        .rounded(px(round))
        .bg(fill)
}

/// Rec. 709 luma of the coded channels, for choosing the grid's polarity.
pub(super) fn luma(c: Rgba) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

fn cell_ink(base: Rgba, v: f32, light: bool) -> Rgba {
    if light {
        // On paper the crest is the most saturated ink, not a white LED.
        // Keep the quiet part of a glyph legible even on its parked frame.
        let shade = 0.64 - 0.12 * v;
        return Rgba {
            r: base.r * shade,
            g: base.g * shade,
            b: base.b * shade,
            a: 0.42 + 0.58 * v.sqrt(),
        };
    }
    let lit = alpha(base, 0.16 + 0.84 * v);
    if v > 0.5 {
        toward_white(lit, (v - 0.5) * 0.5)
    } else {
        lit
    }
}

/// A grid of `n` by `n` cells in a square of `size` points: `(x, y, brightness)` for each cell drawn.
fn lattice(n: usize, size: f32, base: Rgba, cells: &[(usize, usize, f32)]) -> Div {
    let light = luma(theme::rgb(theme::role::GROUND)) > luma(ink(Tone::Plain));
    let gap = size * if n >= 5 { 0.07 } else { 0.09 };
    let cell = (size - gap * (n as f32 - 1.0)) / n as f32;
    let round = cell * 0.26;
    let mut out = div().relative().flex_none().w(px(size)).h(px(size));
    // The bloom: a larger, fainter quad under each lit cell.
    for &(x, y, v) in cells.iter().filter(|c| c.2 > 0.2) {
        let (left, top) = (x as f32 * (cell + gap), y as f32 * (cell + gap));
        let grow = cell * 0.12;
        out = out.child(quad(
            left - grow,
            top - grow,
            cell + 2.0 * grow,
            round + grow,
            alpha(base, v * 0.18),
        ));
    }
    for &(x, y, v) in cells {
        let (left, top) = (x as f32 * (cell + gap), y as f32 * (cell + gap));
        let fill = cell_ink(base, v, light);
        out = out.child(quad(left, top, cell, round, fill));
    }
    out
}

/// The activity's cells at clock step `step` (`reduced`: one representative frame), `size` points square, with no
/// accessibility node: for a caller whose row already says the words (a screen reader skips it).
pub fn decor(activity: Activity, step: u64, reduced: bool, size: f32) -> Div {
    let step = activity.shown(step, reduced);
    let n = activity.grid();
    let cells: Vec<(usize, usize, f32)> = (0..n)
        .flat_map(|y| (0..n).map(move |x| (x, y)))
        .filter_map(|(x, y)| activity.cell(x, y, step).map(|v| (x, y, v)))
        .collect();
    lattice(n, size, color(activity), &cells)
}

/// The activity's glyph: [`decor`] as one labeled node, `Role::Image` named `name`, the activity's word as the value.
pub fn glyph(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    activity: Activity,
    step: u64,
    reduced: bool,
    size: f32,
) -> Node {
    labeled(id, Role::Image, name)
        .value(activity.label())
        .flex_none()
        .child(decor(activity, step, reduced, size))
}

/// The 3 by 3 mark in `color`, `size` points square; `Role::Image` named `name`, `says` as the value. Under
/// `reduced` (Reduce Motion) it draws the finished frame itself ([`Mark::reduced`]); pass the same flag to
/// [`Mark::moving`] for the host's [`super::Beat`].
pub fn mark(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    says: &str,
    mark: Mark,
    reduced: bool,
    color: Rgba,
    size: f32,
) -> Node {
    let mark = if reduced { mark.reduced() } else { mark };
    let gap = size * 0.12;
    let dot = (size - 2.0 * gap) / 3.0;
    let mut out = div().relative().flex_none().w(px(size)).h(px(size));
    for (i, level) in mark.dots().into_iter().enumerate() {
        let (x, y) = ((i % 3) as f32, (i / 3) as f32);
        out = out.child(quad(
            x * (dot + gap),
            y * (dot + gap),
            dot,
            dot / 2.0,
            alpha(color, level),
        ));
    }
    labeled(id, Role::Image, name)
        .value(says.to_string())
        .flex_none()
        .child(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;
    use crate::activity::{Status, ALL};

    #[test]
    fn a_glyph_is_a_named_image_saying_its_activity() {
        let node =
            read_back(glyph("g", "Build", Activity::Creating, 3, false, 22.0)).expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (Role::Image, Some("Build"), Some("Creating"))
        );
        let node = read_back(mark(
            "m",
            "Sync",
            "40 %",
            Mark::new(Status::Working(Some(40)), 0, 0),
            false,
            color(Activity::Done),
            16.0,
        ))
        .expect("a node");
        assert_eq!((node.role(), node.value()), (Role::Image, Some("40 %")));
    }

    #[test]
    fn a_decor_glyph_is_no_node_for_a_screen_reader() {
        assert!(read_back(decor(Activity::Done, 0, true, 18.0)).is_none());
    }

    #[test]
    fn a_reduced_mark_draws_the_finished_frame_whatever_the_step() {
        let levels = |step, reduced| {
            let m = Mark::new(Status::Working(None), step, 0);
            if reduced { m.reduced() } else { m }.dots()
        };
        assert_eq!(levels(3, true), levels(9, true), "held still");
        assert_ne!(levels(3, false), levels(9, false), "moving without it");
        // the entry point applies it: the node is built from the same reduced mark.
        let node = read_back(mark(
            "m",
            "Sync",
            "working",
            Mark::new(Status::Working(None), 3, 0),
            true,
            color(Activity::Done),
            16.0,
        ));
        assert!(node.is_some());
    }

    #[test]
    fn light_activity_glyphs_keep_a_readable_crest_even_when_parked() {
        use crate::theme::{self, TokenSet};
        for set in TokenSet::ALL {
            let _palette = theme::scoped_active(Some(&set.theme(false)));
            let ground = theme::rgb(theme::role::GROUND);
            for activity in ALL {
                let peak = activity
                    .frame(activity.shown(0, true))
                    .into_iter()
                    .flatten()
                    .fold(0., f32::max);
                let cell = cell_ink(color(activity), peak, true);
                let over = |c: f32, bg: f32| bg + cell.a * (c - bg);
                let visible = Rgba {
                    r: over(cell.r, ground.r),
                    g: over(cell.g, ground.g),
                    b: over(cell.b, ground.b),
                    a: 1.,
                };
                assert!(
                    theme::contrast(visible, ground) >= 3.,
                    "{set:?} {activity:?}: {visible:?}"
                );
            }
        }
    }

    #[test]
    fn every_activity_has_its_own_hue() {
        let hues: Vec<[u32; 3]> = ALL
            .iter()
            .map(|a| {
                let c = color(*a);
                [c.r, c.g, c.b].map(|v| (v * 255.0) as u32)
            })
            .collect();
        for (i, a) in hues.iter().enumerate() {
            assert!(!hues[i + 1..].contains(a), "{:?} repeats a hue", ALL[i]);
        }
    }

    #[test]
    fn oklch_lands_in_srgb() {
        let c = oklch(0.70, 0.17, 275.0);
        assert!([c.r, c.g, c.b].iter().all(|v| (0.0..=1.0).contains(v)));
        assert!(c.b > c.g, "thinking is a violet-blue");
    }
}

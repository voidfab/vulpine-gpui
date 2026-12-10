//! The block drawers' lit pictures: what a breakdown's bar, a progress' segments, a comparison's tracks and a stats
//! tile's meter are when the host has a stage ([`crate::glamour`]), built from the same view-model numbers and the same
//! look tokens as the flat drawing they stand in for.
//!
//! A host's block drawers call them. Each builder asks the host's [`Spots`] for the picture and answers its sized
//! element (and, while the picture slides from a body it replaced, what a value word counts from); `None` means the
//! block paints its flat drawing.

use crate::glamour::picture::{Part, Picture, Rgb, Step, StepLook, MAX_LIGHTS, MAX_PARTS};
use crate::glamour::tween::decimals;
use crate::glamour::{Spots, Spotted};
use crate::gpui::{div, px, AnyElement, IntoElement, ParentElement, Rgba, Styled};
use crate::look::{color, PanelTokens};
use crate::paint::{at, circle, fill_rect, hatch, painted, ring, stroke_rect, sub, wh};
use crate::tone::StateTone;

/// A token color as the picture draws it: opaque, a faded one laid over the card's well.
fn solid(ink: Rgba, look: &PanelTokens) -> Rgb {
    let well = color(look.well);
    let over = |top: f32, under: f32| under + (top - under) * ink.a.clamp(0.0, 1.0);
    [
        over(ink.r, well.r),
        over(ink.g, well.g),
        over(ink.b, well.b),
        1.0,
    ]
}

/// The picture in a box of its own height that fills the row.
fn boxed(spotted: Spotted, height: f32) -> (AnyElement, Option<(Picture, f32)>) {
    (
        div()
            .w_full()
            .h(px(height))
            .flex_none()
            .child(spotted.element)
            .into_any_element(),
        spotted.moved,
    )
}

fn placed(
    spots: &dyn Spots,
    slot: usize,
    picture: Picture,
) -> Option<(AnyElement, Option<(Picture, f32)>)> {
    if picture.check().is_err() {
        return None;
    }
    let height = picture.height();
    spots
        .spot(slot, picture)
        .map(|spotted| boxed(spotted, height))
}

/// A breakdown's bar: each part's share in its category's color, then the rest. With it, each part's share while
/// the bar slides from an older body (`None`: at rest), for the share words.
fn ribbon(
    spots: &dyn Spots,
    look: &PanelTokens,
    shares: &[(usize, f64)],
    rest: Option<f64>,
) -> Option<(AnyElement, Option<Vec<f64>>)> {
    let parts: Vec<Part> = shares
        .iter()
        .take(MAX_PARTS)
        .map(|(cat, share)| Part {
            share: (*share as f32).clamp(0.0, 1.0),
            tone: solid(look.category(*cat), look),
        })
        .collect();
    let now: Vec<f64> = shares.iter().take(MAX_PARTS).map(|(_, s)| *s).collect();
    let picture = Picture::Ribbon {
        parts,
        rest: rest.map(|r| (r as f32).clamp(0.0, 1.0)),
    };
    let (element, moved) = placed(spots, 0, picture)?;
    let counted = moved.and_then(|(from, t)| match from {
        Picture::Ribbon { parts, .. } if parts.len() == now.len() => Some(
            parts
                .iter()
                .zip(&now)
                .map(|(old, new)| {
                    f64::from(old.share) + (new - f64::from(old.share)) * f64::from(t)
                })
                .collect(),
        ),
        _ => None,
    });
    Some((element, counted))
}

/// A progress' segments: each step by its tone.
fn rail(spots: &dyn Spots, look: &PanelTokens, tones: &[StateTone]) -> Option<AnyElement> {
    let steps = tones
        .iter()
        .take(MAX_PARTS)
        .map(|tone| {
            let step = match tone {
                StateTone::Good | StateTone::Bad | StateTone::Warn => StepLook::Lit,
                StateTone::Active => StepLook::Active,
                StateTone::Pending => StepLook::Pending,
                StateTone::Quiet => StepLook::Quiet,
            };
            Step::new(step, solid(look.tone(*tone), look))
        })
        .collect();
    placed(spots, 0, Picture::Rail { steps }).map(|(element, _)| element)
}

/// A comparison row's track: the value's move from `a` to `b` (each 0..=1 along it) in the change's ink.
fn comet(
    spots: &dyn Spots,
    look: &PanelTokens,
    row: usize,
    (a, b): (f32, f32),
    ink: Rgba,
) -> Option<AnyElement> {
    let picture = Picture::Comet {
        from: a.clamp(0.0, 1.0),
        to: b.clamp(0.0, 1.0),
        tone: solid(ink, look),
    };
    placed(spots, row, picture).map(|(element, _)| element)
}

/// A stats tile's meter at `share` of its whole in `tone`. With it, the share the value word counts at while the
/// meter slides from an older reading (`None`: at rest).
fn gauge(
    spots: &dyn Spots,
    look: &PanelTokens,
    tile: usize,
    share: f64,
    tone: Rgba,
) -> Option<(AnyElement, Option<f64>)> {
    let picture = Picture::Gauge {
        value: (share as f32).clamp(0.0, 1.0),
        tone: solid(tone, look),
    };
    let (element, moved) = placed(spots, tile, picture)?;
    let counted = moved.and_then(|(from, t)| match from {
        Picture::Gauge { value, .. } => {
            Some(f64::from(value) + (share - f64::from(value)) * f64::from(t))
        }
        _ => None,
    });
    Some((element, counted))
}

/// A stats tile's meter: the lit gauge where the host places it (and, while it slides from an older reading, the
/// share its value word counts at), else the flat bar.
pub fn meter(
    spots: &dyn Spots,
    look: &PanelTokens,
    tile: usize,
    share: f64,
    tone: Rgba,
) -> (AnyElement, Option<f64>) {
    if let Some(lit) = gauge(spots, look, tile, share, tone) {
        return lit;
    }
    let track = color(look.mark_soft);
    let flat = painted(None, 6.0, move |b, window| {
        let (w, h) = wh(b);
        fill_rect(window, b, h / 2.0, track);
        let fw = (w * share as f32).max(if share > 0.0 { h } else { 0.0 });
        fill_rect(window, sub(b, 0.0, 0.0, fw, h), h / 2.0, tone);
    });
    (flat.into_any_element(), None)
}

/// A progress' segments: the lit rail where the host places it, else the flat ones.
pub fn segments(spots: &dyn Spots, look: &PanelTokens, tones: Vec<StateTone>) -> AnyElement {
    if let Some(lit) = rail(spots, look, &tones) {
        return lit;
    }
    let look = *look;
    painted(None, 8.0, move |b, window| {
        let (w, h) = wh(b);
        let n = tones.len().max(1) as f32;
        let sw = (w - 3.0 * (n - 1.0)) / n;
        for (i, tone) in tones.iter().enumerate() {
            let r = sub(b, i as f32 * (sw + 3.0), 0.0, sw.max(3.0), h);
            match tone {
                StateTone::Good | StateTone::Bad | StateTone::Warn => {
                    fill_rect(window, r, 2.0, look.tone(*tone))
                }
                StateTone::Active => {
                    hatch(window, r, color(look.accent), 2.0, 5.0);
                    stroke_rect(window, r, 2.0, color(look.accent), 1.0);
                }
                StateTone::Pending => stroke_rect(window, r, 2.0, color(look.mark), 1.0),
                StateTone::Quiet => fill_rect(window, r, 2.0, color(look.mark_soft)),
            }
        }
    })
    .into_any_element()
}

/// A comparison row's track from `a` to `b`: the lit comet where the host places it, else the flat dumbbell.
pub fn track(
    spots: &dyn Spots,
    look: &PanelTokens,
    row: usize,
    (a, b): (f32, f32),
    ink: Rgba,
) -> AnyElement {
    if let Some(lit) = comet(spots, look, row, (a, b), ink) {
        return lit;
    }
    let look = *look;
    painted(None, 14.0, move |bounds, window| {
        let (w, h) = wh(bounds);
        let y = h / 2.0;
        let pad = 6.0;
        let x = |f: f32| pad + (w - 2.0 * pad) * f;
        fill_rect(
            window,
            sub(bounds, pad, y - 0.5, w - 2.0 * pad, 1.0),
            0.0,
            color(look.hairline),
        );
        let (lo, hi) = (x(a).min(x(b)), x(a).max(x(b)));
        fill_rect(window, sub(bounds, lo, y - 1.25, hi - lo, 2.5), 0.0, ink);
        circle(window, at(bounds, x(a), y), 4.5, color(look.well));
        ring(window, at(bounds, x(a), y), 4.5, color(look.quiet), 1.5);
        circle(window, at(bounds, x(b), y), 5.0, ink);
    })
    .into_any_element()
}

/// A breakdown's bar: the lit ribbon where the host places it (and, while it slides from an older body, each
/// part's share for the share words), else the flat proportion bar.
pub fn proportions(
    spots: &dyn Spots,
    look: &PanelTokens,
    shares: Vec<(usize, f64)>,
    rest: Option<f64>,
) -> (AnyElement, Option<Vec<f64>>) {
    if let Some(lit) = ribbon(spots, look, &shares, rest) {
        return lit;
    }
    let look = *look;
    let flat = painted(None, 12.0, move |b, window| {
        let (w, h) = wh(b);
        let mut x = 0.0;
        let total_gaps = shares.iter().filter(|(_, s)| *s > 0.0).count() as f32
            + rest.map_or(0.0, |_| 1.0)
            - 1.0;
        let usable = w - 2.0 * total_gaps.max(0.0);
        for (cat, share) in &shares {
            if *share <= 0.0 {
                continue;
            }
            let pw = usable * *share as f32;
            fill_rect(window, sub(b, x, 0.0, pw, h), 2.0, look.category(*cat));
            x += pw + 2.0;
        }
        if let Some(share) = rest {
            let r = sub(b, x, 0.0, usable * share as f32, h);
            hatch(window, r, color(look.mark), 1.3, 4.6);
            stroke_rect(window, r, 2.0, color(look.mark), 1.0);
        }
    });
    (flat.into_any_element(), None)
}

/// A state's tone as a lamp's look: settled lit, in trouble ringed, running in its arc, to come dashed.
fn lamp_look(tone: StateTone) -> StepLook {
    match tone {
        StateTone::Good => StepLook::Lit,
        StateTone::Bad | StateTone::Warn => StepLook::Alarm,
        StateTone::Active => StepLook::Active,
        StateTone::Pending => StepLook::Pending,
        StateTone::Quiet => StepLook::Quiet,
    }
}

fn lamp(look: &PanelTokens, tone: StateTone) -> Step {
    Step::new(lamp_look(tone), solid(look.tone(tone), look))
}

/// A status block's fleet as a row of beacons over a horizon, one per item in its state's tone (the lit picture where
/// the host places it; `None`: the block has no picture over its grid).
pub fn beacons(spots: &dyn Spots, look: &PanelTokens, tones: &[StateTone]) -> Option<AnyElement> {
    let lights = tones
        .iter()
        .take(MAX_LIGHTS)
        .map(|tone| lamp(look, *tone))
        .collect();
    placed(spots, 0, Picture::Beacons { lights }).map(|(element, _)| element)
}

/// The slot a timeline's NOW beam takes (after every row's node).
pub(crate) const BEAM_SLOT: usize = MAX_LIGHTS;

/// A timeline row's node: the lit lamp on its rail where the host places it, else `flat`.
pub fn node(
    spots: &dyn Spots,
    look: &PanelTokens,
    row: usize,
    (tone, above, below): (StateTone, bool, bool),
    flat: AnyElement,
) -> AnyElement {
    let picture = Picture::Node {
        step: lamp(look, tone),
        above,
        below,
    };
    if picture.check().is_err() {
        return flat;
    }
    // The node's box is as tall as its row (a row with a detail line is taller than the lamp's 28 pt), so its rail
    // meets the next row's: before, each rail stopped at 28 pt and the timeline's line was broken between rows
    let least = picture.height();
    match spots.spot(row, picture) {
        Some(spotted) => div()
            .w(px(14.0))
            .min_h(px(least))
            .flex_none()
            .relative()
            .child(div().absolute().inset_0().child(spotted.element))
            .into_any_element(),
        None => flat,
    }
}

/// A timeline's NOW line: the lit beam where the host places it, else the flat line in `ink`.
pub fn now_line(spots: &dyn Spots, look: &PanelTokens, ink: Rgba) -> AnyElement {
    let picture = Picture::Beam {
        tone: solid(ink, look),
    };
    match placed(spots, BEAM_SLOT, picture) {
        Some((element, _)) => div().flex_1().child(element).into_any_element(),
        None => div().flex_1().h(px(1.0)).bg(ink).into_any_element(),
    }
}

/// A list row's share bar at `share` in `ink`: the lit share where the host places it, else the flat bar. With it,
/// while the bar slides from an older body, the row's figure as it counts from the old one (`figure` is the row's own
/// number now, `None` for a row without one).
pub fn share_bar(
    spots: &dyn Spots,
    look: &PanelTokens,
    row: usize,
    (share, figure): (f64, Option<f64>),
    ink: Rgba,
) -> (AnyElement, Option<f64>) {
    let picture = Picture::Share {
        value: (share as f32).clamp(0.0, 1.0),
        tone: solid(ink, look),
        figure: figure.map(|f| f as f32),
    };
    if let Some((element, moved)) = placed(spots, row, picture) {
        let counted = moved.and_then(|(from, t)| match (from, figure) {
            (
                Picture::Share {
                    figure: Some(old), ..
                },
                Some(new),
            ) => Some(f64::from(old) + (new - f64::from(old)) * f64::from(t)),
            _ => None,
        });
        return (div().pt(px(4.0)).child(element).into_any_element(), counted);
    }
    let track = color(look.mark_soft);
    let flat = div()
        .pt(px(6.0))
        .child(painted(None, 3.0, move |b, window| {
            let (w, h) = wh(b);
            fill_rect(window, b, 2.0, track);
            fill_rect(window, sub(b, 0.0, 0.0, w * share as f32, h), 0.0, ink);
        }));
    (flat.into_any_element(), None)
}

/// A reading `share` of a whole `of`, at the precision `target` (the reading it counts to) is written with.
pub fn counted_value(share: f64, of: f64, target: f64) -> f64 {
    let scale = 10f64.powi(decimals(target) as i32);
    let rounded = (share * of * scale).round() / scale;
    if rounded.is_finite() {
        rounded
    } else {
        target
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glamour::Flat;
    use crate::look::GRAPHITE;

    #[test]
    fn without_a_stage_every_block_paints_its_flat_drawing() {
        assert!(ribbon(&Flat, &GRAPHITE, &[(0, 0.5), (1, 0.5)], None).is_none());
        assert!(rail(&Flat, &GRAPHITE, &[StateTone::Good]).is_none());
        assert!(comet(&Flat, &GRAPHITE, 0, (0.2, 0.4), color(GRAPHITE.good)).is_none());
        assert!(gauge(&Flat, &GRAPHITE, 0, 0.61, color(GRAPHITE.good)).is_none());
    }

    #[test]
    fn a_faded_token_is_laid_over_the_well() {
        let half = crate::look::faded(GRAPHITE.accent, 0.5);
        let (accent, well) = (color(GRAPHITE.accent), color(GRAPHITE.well));
        let laid = solid(half, &GRAPHITE);
        assert!((laid[0] - (accent.r + well.r) / 2.0).abs() < 1e-6);
        assert_eq!(laid[3], 1.0);
        assert_eq!(solid(accent, &GRAPHITE)[1], accent.g);
    }

    #[test]
    fn a_meters_word_counts_at_its_readings_precision() {
        assert_eq!(counted_value(0.31, 100.0, 61.0), 31.0, "whole percents");
        assert_eq!(
            counted_value(0.5, 7.5, 7.5),
            3.8,
            "tenths, as 7.5 is written"
        );
    }
}

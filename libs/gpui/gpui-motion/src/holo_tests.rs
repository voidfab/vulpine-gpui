//! The holo wash's numbers: nothing before a change and nothing after its run, a bloom that rises from the card's foot,
//! covers it, then withdraws to a rim that takes the new state's colour and fades, the veil over the content gone
//! before the end, every dot inside the card's rounded corners, and never more than the ceiling a frame.

use super::*;

const CARD: (f32, f32) = (420.0, 180.0);
const CORNER: f32 = 8.0;

fn dots_at(holo: &Holo, size: (f32, f32), t: f32) -> Vec<Bead> {
    let mut out = Vec::new();
    holo.dots(size, CORNER, t, &mut out);
    out
}

#[test]
fn before_and_after_its_run_the_card_is_left_alone() {
    let holo = Holo::CARD;
    for t in [0.0, 1.0, 1.5, -0.2, f32::NAN] {
        assert!(dots_at(&holo, CARD, t).is_empty(), "no dot at {t}");
        assert_eq!(holo.frame(t).veil, 0.0, "no veil at {t}");
    }
    assert!(holo.at_rest(1.0) && holo.at_rest(2.0));
    assert!(!holo.at_rest(0.0) && !holo.at_rest(0.5));
    assert!(
        dots_at(&holo, (0.0, 0.0), 0.3).is_empty(),
        "a box of no size"
    );
    assert!(dots_at(&holo, (f32::INFINITY, 40.0), 0.3).is_empty());
}

#[test]
fn the_bloom_rises_from_the_foot() {
    let holo = Holo::CARD;
    let early = dots_at(&holo, CARD, 0.08);
    assert!(
        early.len() > 10,
        "the bloom has started: {} dots",
        early.len()
    );
    let lowest = early.iter().map(|d| d.y).fold(f32::INFINITY, f32::min);
    assert!(
        lowest > CARD.1 * 0.5,
        "early on every dot sits in the card's lower half (highest at y {lowest})"
    );
    // Its front climbs: the highest lit dot rises as the run goes on.
    let top = |t: f32| {
        dots_at(&holo, CARD, t)
            .iter()
            .map(|d| d.y)
            .fold(f32::INFINITY, f32::min)
    };
    assert!(
        top(0.2) < top(0.08) && top(0.32) < top(0.2),
        "the front climbs"
    );
    assert!(
        top(0.32) < CARD.1 * 0.1,
        "by a third of the run it reaches the top"
    );
}

#[test]
fn at_its_peak_the_bloom_covers_the_card_and_veils_the_content() {
    let holo = Holo::CARD;
    let peak = dots_at(&holo, CARD, 0.34);
    let pitch = holo.pitch_for(CARD);
    let cells = ((CARD.0 / pitch) * (CARD.1 / pitch)) as usize;
    assert!(
        peak.len() * 2 > cells,
        "more than half the cells lit at the peak: {} of {cells}",
        peak.len()
    );
    assert!(
        holo.frame(0.34).veil > 0.6,
        "the content is veiled at the peak"
    );
    assert!(
        holo.frame(0.05).veil < holo.frame(0.34).veil,
        "the veil rises with the bloom"
    );
    assert_eq!(
        holo.frame(0.8).veil,
        0.0,
        "the content is clear before the rim fades"
    );
}

#[test]
fn it_withdraws_to_a_rim_that_takes_the_new_colour_and_fades() {
    let holo = Holo::CARD;
    let late = dots_at(&holo, CARD, 0.82);
    assert!(!late.is_empty(), "the rim is still there at 0.82");
    let edge = |d: &Bead| d.x.min(d.y).min(CARD.0 - d.x).min(CARD.1 - d.y);
    let far = late.iter().map(edge).fold(0.0f32, f32::max);
    assert!(
        far <= holo.rim + 0.5 * holo.pitch_for(CARD),
        "every late dot on the rim (one {far} px in)"
    );
    assert!(
        late.iter().all(|d| d.rim > 0.9),
        "the rim wears the new state's colour"
    );
    let early = dots_at(&holo, CARD, 0.2);
    assert!(
        early.iter().all(|d| d.rim < 0.05),
        "the bloom wears the spectrum"
    );
    let light = |t: f32| dots_at(&holo, CARD, t).iter().map(|d| d.alpha).sum::<f32>();
    assert!(light(0.95) < light(0.82) * 0.5, "the rim fades out");
}

#[test]
fn every_dot_sits_inside_the_cards_rounded_corners_and_runs_the_palette() {
    let holo = Holo::CARD;
    let corner = 24.0;
    let mut out = Vec::new();
    let mut hues = (f32::INFINITY, f32::NEG_INFINITY);
    for i in 1..20 {
        holo.dots(CARD, corner, i as f32 / 20.0, &mut out);
        for d in &out {
            assert!(d.x >= 0.0 && d.x <= CARD.0 && d.y >= 0.0 && d.y <= CARD.1);
            // Inside the rounded rectangle: within `corner` of a corner's centre when in that corner's square.
            let cx = d.x.clamp(corner, CARD.0 - corner);
            let cy = d.y.clamp(corner, CARD.1 - corner);
            let off = ((d.x - cx).powi(2) + (d.y - cy).powi(2)).sqrt();
            assert!(
                off <= corner,
                "a dot outside the corner at ({}, {})",
                d.x,
                d.y
            );
            assert!((0.0..=1.0).contains(&d.hue) && (0.0..=1.0).contains(&d.alpha));
            assert!(d.radius > 0.0 && d.radius <= 0.5 * holo.pitch_for(CARD) + f32::EPSILON);
            hues = (hues.0.min(d.hue), hues.1.max(d.hue));
        }
    }
    assert!(
        hues.0 < 0.1 && hues.1 > 0.9,
        "the bloom runs the whole palette: {hues:?}"
    );
}

#[test]
fn a_frame_never_paints_more_than_the_ceiling_and_repeats_itself() {
    let holo = Holo::CARD;
    let wide = (2400.0, 1400.0);
    assert!(
        holo.pitch_for(wide) > holo.pitch,
        "a large box spreads its cells"
    );
    for i in 0..=20 {
        let t = i as f32 / 20.0;
        let dots = dots_at(&holo, wide, t);
        assert!(dots.len() <= MAX_DOTS, "{} dots at {t}", dots.len());
        assert_eq!(dots, dots_at(&holo, wide, t), "the same frame twice");
    }
    assert!(holo.cells(wide) <= MAX_DOTS);
}

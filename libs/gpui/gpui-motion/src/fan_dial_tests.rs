use std::f32::consts::PI;

use super::*;

const GLYPHS: [u16; 4] = [0b111_101_111, 0b111_000_111, 0b010_111_010, 0b101_010_101];

#[test]
fn the_fan_opens_fast_holds_and_folds_back_to_nothing() {
    let d = FanDial::new(112.0);
    let open = |t: f64| d.pose(0, 3, 4, t).map_or(0.0, |p| p.open);
    assert!(
        d.pose(0, 3, 4, -0.01).is_none() && d.pose(0, 3, 4, f64::from(FAN_DIAL_SECS)).is_none()
    );
    assert!(open(0.0) < 1e-6, "folded at the start");
    assert!(
        open(0.1) > 0.6,
        "most of the way open in a tenth of a second"
    );
    assert!(
        (open(0.3) - 1.0).abs() < 1e-6 && (open(0.75) - 1.0).abs() < 1e-6,
        "open while it holds"
    );
    assert!(
        open(0.95) < open(0.85) && open(1.0999) < 0.01,
        "folding back"
    );
    // the opening never falls while it opens, and never rises while it folds
    let curve: Vec<f32> = (0..=110).map(|i| open(i as f64 * 0.01)).collect();
    assert!(curve[..30].windows(2).all(|w| w[1] >= w[0] - 1e-6));
    assert!(curve[80..].windows(2).all(|w| w[1] <= w[0] + 1e-6));
}

#[test]
fn it_asks_frames_only_while_it_is_out() {
    let d = FanDial::new(60.0);
    assert!(!d.needs_frame(-0.1) && d.needs_frame(0.0) && d.needs_frame(1.09));
    assert!(!d.needs_frame(f64::from(FAN_DIAL_SECS)) && !d.needs_frame(5.0));
}

#[test]
fn the_spring_starts_still_overshoots_once_and_settles() {
    let d = FanDial::new(112.0);
    assert_eq!(d.spring(-1.0), 1.0);
    assert!((d.spring(0.0) - 1.0).abs() < 1e-6);
    // no speed at the start: the first millisecond barely moves
    assert!(1.0 - d.spring(0.001) < 1e-3);
    let path: Vec<f32> = (0..200).map(|i| d.spring(i as f32 * 0.005)).collect();
    let (low_at, lowest) = path
        .iter()
        .copied()
        .enumerate()
        .fold((0, f32::MAX), |m, (i, v)| if v < m.1 { (i, v) } else { m });
    assert!(
        lowest < -0.05 && lowest > -0.6,
        "one modest overshoot: {lowest}"
    );
    // after the overshoot it comes back short of a second visible one
    let bounce = path[low_at..].iter().copied().fold(f32::MIN, f32::max);
    assert!(
        bounce < 0.1,
        "one overshoot, not two: the bounce is {bounce}"
    );
    assert!(
        d.spring(0.65).abs() < 0.03 && d.spring(2.0).abs() < 1e-3,
        "settled"
    );
}

#[test]
fn the_needle_leaves_the_old_choice_overshoots_the_new_one_once_and_settles_on_it() {
    let d = FanDial::new(112.0);
    let (from, to) = (sector_angle(0, 4), sector_angle(2, 4));
    let at = |t: f64| d.pose(0, 2, 4, t).expect("out").needle;
    assert!(
        (at(0.05) - from).abs() < 1e-6,
        "held on the old choice until the swing"
    );
    let path: Vec<f32> = (0..90).map(|i| at(0.1 + i as f64 * 0.01)).collect();
    let lowest = path.iter().copied().fold(f32::MAX, f32::min);
    assert!(lowest < to - 0.05, "overshoots the new choice");
    assert!(lowest > to - 0.6 * (from - to), "one modest overshoot");
    assert!(
        (at(0.75) - to).abs() < 0.03 * (from - to),
        "settled on the new choice"
    );
}

#[test]
fn a_long_swing_stops_at_the_fans_end_instead_of_rising_past_it() {
    let d = FanDial::new(52.0);
    for (from, to) in [(3, 0), (0, 3), (2, 0), (1, 3)] {
        for i in 0..110 {
            let p = d.pose(from, to, 4, i as f64 * 0.01).expect("out");
            assert!(
                (0.0..=PI).contains(&p.needle),
                "{from}->{to} at {i}0 ms: the needle at {} leaves the fan",
                p.needle
            );
        }
    }
    // the far end is reached and held: the overshoot rests on the stop
    let end = (0..110)
        .map(|i| d.pose(3, 0, 4, i as f64 * 0.01).expect("out").needle)
        .fold(0.0_f32, f32::max);
    assert!((end - PI).abs() < 1e-6, "rests on the end stop: {end}");
}

#[test]
fn sectors_run_left_to_right_and_light_after_the_needle_lands() {
    assert!(sector_angle(0, 4) > sector_angle(1, 4) && sector_angle(2, 4) > sector_angle(3, 4));
    assert!(sector_angle(0, 4) < PI && sector_angle(3, 4) > 0.0);
    assert!(
        (sector_angle(0, 4) + sector_angle(3, 4) - PI).abs() < 1e-6,
        "symmetric about straight down"
    );
    assert!(
        (sector_angle(0, 0) - PI * 0.5).abs() < 1e-6,
        "no choices is one sector"
    );
    let d = FanDial::new(112.0);
    let lit = |t: f64| d.pose(1, 3, 4, t).expect("out").lit;
    assert_eq!(lit(0.2), 0.0);
    assert!((lit(0.6) - 1.0).abs() < 1e-6);
    assert!(lit(1.05) < lit(0.75), "fades with the fold");
}

#[test]
fn every_mark_lands_inside_the_open_bounds_below_the_pivot() {
    for radius in [40.0_f32, 52.0, 112.0, 200.0] {
        let d = FanDial::new(radius);
        let (px, py) = (300.0, 50.0);
        let [bx, by, bw, bh] = d.open_bounds(px, py);
        let mut out = Vec::new();
        for (from, to) in (0..16).map(|k| (k / 4, k % 4)) {
            for i in 0..110 {
                let Some(p) = d.pose(from, to, 4, i as f64 * 0.01) else {
                    continue;
                };
                out.clear();
                d.marks((px, py), &p, to, 4, &GLYPHS, &mut out);
                for m in &out {
                    assert!(
                        m.x >= bx - 1e-3
                            && m.y >= by - 1e-3
                            && m.x + m.w <= bx + bw + 1e-3
                            && m.y + m.h <= by + bh + 1e-3,
                        "radius {radius}: {m:?} outside {:?}",
                        [bx, by, bw, bh]
                    );
                    assert!(m.alpha >= 0.0 && m.alpha <= 1.0 && m.lit >= 0.0 && m.lit <= 1.0);
                }
            }
        }
        assert!(d.reach() > radius && d.reach() < radius + 15.0);
    }
}

#[test]
fn the_plate_is_drawn_first_the_hub_last_and_nothing_while_folded() {
    let d = FanDial::new(52.0);
    let mut out = Vec::new();
    let folded = FanPose {
        open: 0.0,
        needle: 0.0,
        lit: 0.0,
        spin: 0.0,
    };
    d.marks((0.0, 0.0), &folded, 0, 4, &GLYPHS, &mut out);
    assert!(out.is_empty(), "nothing while folded");
    let p = d.pose(0, 1, 4, 0.6).expect("out");
    d.marks((0.0, 0.0), &p, 1, 4, &GLYPHS, &mut out);
    assert_eq!(out[0].kind, FanMarkKind::Plate);
    assert_eq!(out.last().map(|m| m.kind), Some(FanMarkKind::HubCore));
    let glyph_dots = out.iter().filter(|m| m.kind == FanMarkKind::Glyph).count();
    let want: u32 = GLYPHS.iter().map(|g| g.count_ones()).sum();
    assert_eq!(glyph_dots as u32, want, "every glyph's dots");
    // only the chosen sector's marks are lit
    assert!(out
        .iter()
        .filter(|m| m.lit > 0.0)
        .all(|m| matches!(m.kind, FanMarkKind::Rim | FanMarkKind::Glyph)));
    assert!(out.iter().any(|m| m.lit > 0.9));
    // no glyphs given, none drawn; no choices, nothing drawn
    out.clear();
    d.marks((0.0, 0.0), &p, 1, 4, &[], &mut out);
    assert!(out.iter().all(|m| m.kind != FanMarkKind::Glyph) && !out.is_empty());
    out.clear();
    d.marks((0.0, 0.0), &p, 0, 0, &GLYPHS, &mut out);
    assert!(out.is_empty());
}

/// A card 600 by 300 with a heading across its top, a column of labels on its right and a button's foot at (300, 40).
const CARD: [f32; 4] = [0.0, 0.0, 600.0, 300.0];
const HEADING: [f32; 4] = [0.0, 0.0, 600.0, 24.0];
const LABELS: [[f32; 4]; 3] = [
    [420.0, 60.0, 180.0, 20.0],
    [420.0, 90.0, 180.0, 20.0],
    [420.0, 120.0, 180.0, 20.0],
];

#[test]
fn a_placed_fan_is_the_largest_that_clears_every_label_and_one_step_more_would_not() {
    let keep: Vec<[f32; 4]> = std::iter::once(HEADING).chain(LABELS).collect();
    let p = place(&[(300.0, 40.0)], &keep, CARD, 30.0, 200.0).expect("a fan fits");
    assert_eq!((p.foot, p.pivot), (0, (300.0, 40.0)));
    assert!(p.dial.clears(p.pivot, &keep, CARD));
    assert!(
        !FanDial::new(p.dial.radius + PLACE_STEP).clears(p.pivot, &keep, CARD),
        "radius {} is not the largest",
        p.dial.radius
    );
    // the labels bound it: without them it grows to the card's foot
    let alone = place(&[(300.0, 40.0)], &[HEADING], CARD, 30.0, 400.0).expect("a fan fits");
    assert!(alone.dial.radius > p.dial.radius + 20.0);
    let b = alone.dial.open_bounds(300.0, 40.0);
    assert!(b[1] + b[3] <= 300.0 && 300.0 - (b[1] + b[3]) < 1.0, "{b:?}");
}

#[test]
fn the_foot_with_room_for_the_largest_fan_wins_and_a_tie_keeps_the_first() {
    let keep: Vec<[f32; 4]> = std::iter::once(HEADING).chain(LABELS).collect();
    // a foot beside the labels has less room than one far from them
    let near = (470.0, 40.0);
    let far = (200.0, 40.0);
    let p = place(&[near, far], &keep, CARD, 20.0, 200.0).expect("a fan fits");
    assert_eq!(p.foot, 1, "the far foot leaves room for a larger fan");
    // two feet with the same room: the first offered
    let twin = place(&[(150.0, 40.0), (150.0, 40.0)], &keep, CARD, 20.0, 120.0).unwrap();
    assert_eq!(twin.foot, 0);
}

#[test]
fn no_foot_that_fits_the_smallest_fan_places_none() {
    // a label right under the only foot
    let keep = [[280.0, 44.0, 40.0, 10.0]];
    assert!(place(&[(300.0, 40.0)], &keep, CARD, 30.0, 200.0).is_none());
    // and a foot so near the card's edge that even the smallest fan leaves it
    assert!(place(&[(5.0, 40.0)], &[], CARD, 30.0, 200.0).is_none());
    assert!(place(&[], &[], CARD, 30.0, 200.0).is_none());
}

#[test]
fn every_mark_of_a_placed_fan_stays_off_the_labels_through_every_swing() {
    let keep: Vec<[f32; 4]> = std::iter::once(HEADING).chain(LABELS).collect();
    let p = place(&[(300.0, 40.0)], &keep, CARD, 30.0, 200.0).unwrap();
    let mut marks = Vec::new();
    for (from, to) in [(0, 2), (2, 0), (1, 1), (0, 1)] {
        for i in 0..=110 {
            let Some(pose) = p.dial.pose(from, to, 3, f64::from(i) * 0.01) else {
                continue;
            };
            marks.clear();
            p.dial.marks(p.pivot, &pose, to, 3, &GLYPHS, &mut marks);
            for m in &marks {
                for k in &keep {
                    assert!(
                        !overlaps([m.x, m.y, m.w, m.h], *k),
                        "{:?} at {from}->{to}, {} s covers {k:?}",
                        m.kind,
                        f64::from(i) * 0.01
                    );
                }
            }
        }
    }
}

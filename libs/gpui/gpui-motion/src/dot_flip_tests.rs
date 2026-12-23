use super::*;

const SUN: [&str; 5] = [".#.#.", "..#..", "#####", "..#..", ".#.#."];
const MOON: [&str; 5] = ["..##.", ".##..", ".##..", ".##..", "..##."];

fn spots(poses: &[DotPose]) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = poses
        .iter()
        .map(|p| ((p.x * 2.0).round() as i32, (p.y * 2.0).round() as i32))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn cells(glyph: &DotGlyph) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = glyph
        .dots()
        .iter()
        .map(|&(c, r)| (2 * c as i32 + 1, 2 * r as i32 + 1))
        .collect();
    out.sort_unstable();
    out
}

#[test]
fn a_glyph_reads_its_lit_cells_from_rows() {
    let sun = DotGlyph::from_rows(&SUN);
    assert_eq!(sun.side(), 5);
    assert_eq!(sun.dots().len(), 11);
    assert!(sun.dots().contains(&(0, 2)) && sun.dots().contains(&(4, 2)));
    assert!(!sun.dots().contains(&(0, 0)));
    // A ragged row and an `o` count too; the side is the longer of the rows and the columns.
    let odd = DotGlyph::from_rows(&["o", "...#"]);
    assert_eq!(odd.side(), 4);
    assert_eq!(odd.dots(), &[(0, 0), (3, 1)]);
}

#[test]
fn a_flip_starts_on_the_first_glyph_and_lands_on_the_second() {
    let sun = DotGlyph::from_rows(&SUN);
    let moon = DotGlyph::from_rows(&MOON);
    assert_eq!(spots(&poses(&sun, &moon, 0.0, 7)), cells(&sun));
    assert_eq!(spots(&poses(&sun, &moon, 1.0, 7)), cells(&moon));
    // Back the other way too, and every dot is whole and lit at rest.
    assert_eq!(spots(&poses(&moon, &sun, 1.0, 7)), cells(&sun));
    for p in poses(&sun, &moon, 0.0, 7)
        .iter()
        .chain(&poses(&sun, &moon, 1.0, 7))
    {
        assert!(
            (p.size - 1.0).abs() < 1e-6 && (p.alpha - 1.0).abs() < 1e-6,
            "{p:?}"
        );
    }
}

#[test]
fn halfway_the_dots_are_a_scattered_cloud_of_smaller_dots() {
    let sun = DotGlyph::from_rows(&SUN);
    let moon = DotGlyph::from_rows(&MOON);
    let mid = poses(&sun, &moon, 0.5, 7);
    assert_eq!(mid.len(), 11, "one dot per dot of the larger glyph");
    let on_a_cell = mid
        .iter()
        .filter(|p| ((p.x - 0.5).fract().abs() < 0.05) && ((p.y - 0.5).fract().abs() < 0.05))
        .count();
    assert!(on_a_cell <= 2, "{on_a_cell} dots still sit on a cell");
    let shrunk = mid.iter().filter(|p| p.size < 0.9).count();
    assert!(shrunk >= 10, "only {shrunk} dots shrank");
    // The cloud stays near the glyph: no dot strays past half a side outside it.
    for p in &mid {
        assert!(p.x > -2.5 && p.x < 7.5 && p.y > -2.5 && p.y < 7.5, "{p:?}");
    }
}

#[test]
fn the_scatter_is_the_seeds_and_a_pure_function_of_progress() {
    let sun = DotGlyph::from_rows(&SUN);
    let moon = DotGlyph::from_rows(&MOON);
    assert_eq!(poses(&sun, &moon, 0.4, 3), poses(&sun, &moon, 0.4, 3));
    assert_ne!(poses(&sun, &moon, 0.4, 3), poses(&sun, &moon, 0.4, 4));
    // Out of range and NaN are the ends.
    assert_eq!(poses(&sun, &moon, -1.0, 3), poses(&sun, &moon, 0.0, 3));
    assert_eq!(poses(&sun, &moon, 2.0, 3), poses(&sun, &moon, 1.0, 3));
    assert_eq!(poses(&sun, &moon, f32::NAN, 3), poses(&sun, &moon, 0.0, 3));
}

#[test]
fn an_empty_glyph_fades_its_partner_in_place() {
    let sun = DotGlyph::from_rows(&SUN);
    let none = DotGlyph::from_rows(&[".....", "....."]);
    let out = poses(&sun, &none, 0.5, 1);
    assert_eq!(out.len(), 11);
    assert!(out.iter().all(|p| p.alpha > 0.0 && p.alpha < 1.0));
    assert!(poses(&sun, &none, 1.0, 1).iter().all(|p| p.alpha == 0.0));
    assert!(poses(&none, &none, 0.5, 1).is_empty());
}

#[test]
fn the_first_look_is_not_a_flip() {
    let mut flip = DotFlip::default();
    let frame = flip.observe(true, 10.0, false);
    assert_eq!(
        frame,
        FlipFrame {
            on: true,
            progress: 1.0,
            moving: false
        }
    );
    let frame = flip.observe(true, 11.0, false);
    assert!(!frame.moving);
}

#[test]
fn a_change_flips_over_flip_secs_and_then_rests() {
    let mut flip = DotFlip::default();
    flip.observe(false, 0.0, false);
    let start = flip.observe(true, 1.0, false);
    assert!(start.moving && start.progress == 0.0);
    let mid = flip.observe(true, 1.0 + FLIP_SECS / 2.0, false);
    assert!(mid.moving && (mid.progress - 0.5).abs() < 1e-4, "{mid:?}");
    let end = flip.observe(true, 1.0 + FLIP_SECS + 0.01, false);
    assert_eq!(
        end,
        FlipFrame {
            on: true,
            progress: 1.0,
            moving: false
        }
    );
}

#[test]
fn a_flip_turned_back_midway_returns_from_where_it_was() {
    let mut flip = DotFlip::default();
    flip.observe(false, 0.0, false);
    flip.observe(true, 1.0, false);
    let back = flip.observe(false, 1.0 + FLIP_SECS * 0.3, false);
    assert!(
        (back.progress - 0.3).abs() < 1e-4 && back.moving,
        "{back:?}"
    );
    // It takes the share of a flip it has to undo, not a whole one.
    let home = flip.observe(false, 1.0 + FLIP_SECS * 0.6 + 0.001, false);
    assert_eq!(
        home,
        FlipFrame {
            on: false,
            progress: 0.0,
            moving: false
        }
    );
}

#[test]
fn reduce_motion_lands_a_flip_at_once() {
    let mut flip = DotFlip::default();
    flip.observe(false, 0.0, true);
    let frame = flip.observe(true, 0.5, true);
    assert_eq!(
        frame,
        FlipFrame {
            on: true,
            progress: 1.0,
            moving: false
        }
    );
}

#[test]
fn the_rim_light_runs_from_low_left_to_high_right_and_warms() {
    let off = rim(0.0);
    let on = rim(1.0);
    let deg = |r: f32| r.to_degrees().rem_euclid(360.0);
    assert!((deg(off.centre) - 135.0).abs() < 0.5, "{off:?}");
    assert!((deg(on.centre) - 315.0).abs() < 0.5, "{on:?}");
    assert_eq!((off.warmth, on.warmth), (0.0, 1.0));
    // Midway it passes the top-left (through the left, never the bottom-right), wider than at rest.
    let mid = rim(0.5);
    assert!((deg(mid.centre) - 225.0).abs() < 1.0, "{mid:?}");
    assert!(mid.sweep > off.sweep && (off.sweep - on.sweep).abs() < 1e-6);
    // The knob's travel eases: still at the ends, fastest in the middle.
    assert_eq!((knob(0.0), knob(1.0)), (0.0, 1.0));
    assert!(knob(0.1) < 0.1 && knob(0.9) > 0.9 && (knob(0.5) - 0.5).abs() < 1e-6);
}

#[test]
fn each_dot_turns_on_its_own_schedule() {
    let (sun, moon) = (DotGlyph::from_rows(&SUN), DotGlyph::from_rows(&MOON));
    let turns = |t: f32| -> Vec<f32> { poses(&sun, &moon, t, 7).iter().map(|p| p.turn).collect() };
    assert!(
        turns(0.0).iter().all(|&t| t == 0.0),
        "every dot at its start"
    );
    assert!(turns(1.0).iter().all(|&t| t == 1.0), "every dot home");
    let mid = turns(0.5);
    let (low, high) = mid
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), &t| (lo.min(t), hi.max(t)));
    assert!(
        low < 0.4 && high > 0.6,
        "midway some dots have turned and some have not: {mid:?}"
    );
    let empty = DotGlyph::default();
    assert!(
        poses(&empty, &moon, 0.25, 7).iter().all(|p| p.turn == 0.25),
        "a fade turns with the flip"
    );
}

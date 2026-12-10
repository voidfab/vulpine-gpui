//! The tone sweep. The first test: every cell is off at 0 and whole at 1, a cell never steps back while the sweep runs,
//! the corner goes first, a cell's lean stays inside its grain, a begun cell shows its first tone, and the cover is
//! whole across its hold and gone at both ends.

use super::*;

const BOX: (f32, f32) = (1200.0, 760.0);

/// A grid of points over the box, with their indices.
fn points() -> Vec<(u32, (f32, f32))> {
    let mut out = Vec::new();
    let mut i = 0;
    for row in 0..20 {
        for col in 0..32 {
            out.push((i, (col as f32 * 38.0 + 7.0, row as f32 * 38.0 + 3.0)));
            i += 1;
        }
    }
    out
}

#[test]
fn every_cell_is_off_at_the_start_and_whole_at_the_end() {
    let sweep = ToneFront::CORNER;
    for (i, p) in points() {
        let place = sweep.place(BOX, p, i);
        assert!((0.0..=1.0).contains(&place), "place {place} of {p:?}");
        assert_eq!(sweep.level(place, 0.0), 0.0, "{p:?} at 0");
        assert_eq!(sweep.level(place, 1.0), 1.0, "{p:?} at 1");
        assert_eq!(sweep.tone(sweep.level(place, 0.0)), 0);
        assert_eq!(sweep.tone(sweep.level(place, 1.0)), sweep.steps);
    }
}

#[test]
fn a_cell_never_steps_back_while_the_sweep_runs() {
    let sweep = ToneFront::CORNER;
    for (i, p) in points() {
        let place = sweep.place(BOX, p, i);
        let (mut level, mut tone) = (0.0f32, 0u8);
        for k in 0..=240 {
            let t = k as f32 / 240.0;
            let (l, s) = (sweep.level(place, t), sweep.tone(sweep.level(place, t)));
            assert!(l >= level, "{p:?}: level {l} under {level} at {t}");
            assert!(s >= tone, "{p:?}: tone {s} under {tone} at {t}");
            (level, tone) = (l, s);
        }
    }
}

#[test]
fn the_corner_goes_first_and_the_far_corner_last() {
    let clean = ToneFront {
        grain: 0.0,
        ..ToneFront::CORNER
    };
    // From the top-right corner: that corner is the start of the order, the bottom-left one its end.
    assert!(clean.place(BOX, (BOX.0, 0.0), 0) < 1e-4);
    assert!((clean.place(BOX, (0.0, BOX.1), 1) - 1.0).abs() < 1e-4);
    let near = clean.place(BOX, (1100.0, 60.0), 2);
    let mid = clean.place(BOX, (600.0, 380.0), 3);
    let far = clean.place(BOX, (100.0, 700.0), 4);
    assert!(near < mid && mid < far, "{near} {mid} {far}");
    // An edge start: the left edge's middle first, the right edge last.
    let edge = ToneFront {
        from: (0.0, 0.5),
        ..clean
    };
    assert!(edge.place(BOX, (0.0, 380.0), 5) < 1e-4);
    assert!(edge.place(BOX, (300.0, 380.0), 6) < edge.place(BOX, (900.0, 380.0), 7));
    // At a middle progress the near cell is further on than the far one.
    let t = 0.4;
    assert!(clean.level(near, t) > clean.level(far, t));
}

#[test]
fn a_cells_lean_stays_inside_its_grain_and_repeats() {
    let sweep = ToneFront::CORNER;
    let clean = ToneFront {
        grain: 0.0,
        ..sweep
    };
    let mut leaned = 0;
    for (i, p) in points() {
        let (place, share) = (sweep.place(BOX, p, i), clean.place(BOX, p, i));
        let base = (1.0 - sweep.grain) * share;
        assert!(
            place >= base - 1e-5 && place <= base + sweep.grain + 1e-5,
            "{p:?}: {place} outside {base}..{}",
            base + sweep.grain
        );
        assert_eq!(
            place,
            sweep.place(BOX, p, i),
            "the same cell, the same place"
        );
        if (place - base).abs() > 1e-3 {
            leaned += 1;
        }
    }
    assert!(leaned > 300, "the grain leans most cells ({leaned})");
    // Another seed leans them another way.
    let other = ToneFront {
        seed: sweep.seed ^ 0x9e37,
        ..sweep
    };
    let moved = points()
        .into_iter()
        .filter(|(i, p)| (other.place(BOX, *p, *i) - sweep.place(BOX, *p, *i)).abs() > 1e-4)
        .count();
    assert!(moved > 300, "{moved}");
}

#[test]
fn a_begun_cell_shows_its_first_tone_and_the_steps_are_whole() {
    let sweep = ToneFront::CORNER;
    assert!(sweep.steps >= 2);
    assert_eq!(sweep.tone(0.0), 0);
    assert_eq!(sweep.tone(1e-4), 1, "a cell the front has touched shows");
    assert_eq!(sweep.tone(1.0), sweep.steps);
    assert_eq!(
        sweep.tone(0.999),
        sweep.steps,
        "the last step is whole only at the end of its band"
    );
    assert_eq!(sweep.tone(-1.0), 0);
    assert_eq!(sweep.tone(f32::NAN), 0);
    let one = ToneFront { steps: 0, ..sweep };
    assert_eq!(one.tone(0.5), 1, "fewer than one step is one");
}

#[test]
fn the_cover_is_whole_across_its_hold_and_gone_at_both_ends() {
    let sweep = ToneFront::CORNER;
    let hold = 0.05;
    for (i, p) in points() {
        let place = sweep.place(BOX, p, i);
        assert_eq!(sweep.cover(place, 0.0, hold), 0.0, "{p:?} at 0");
        assert_eq!(sweep.cover(place, 1.0, hold), 0.0, "{p:?} at 1");
        for p in [0.45, 0.47, 0.5, 0.53, 0.55] {
            assert_eq!(sweep.cover(place, p, hold), 1.0, "whole at {p}");
        }
        // It grows until the hold, then withdraws.
        let mut last = 0.0f32;
        for k in 0..=50 {
            let at = k as f32 / 100.0;
            let c = sweep.cover(place, at, hold);
            assert!(c >= last, "grows: {c} under {last} at {at}");
            last = c;
        }
        for k in 50..=100 {
            let at = k as f32 / 100.0;
            let c = sweep.cover(place, at, hold);
            assert!(c <= last, "withdraws: {c} over {last} at {at}");
            last = c;
        }
    }
    // First in, first out: going out, the corner's cells clear before the far ones.
    let clean = ToneFront {
        grain: 0.0,
        ..sweep
    };
    let (near, far) = (
        clean.place(BOX, (1100.0, 60.0), 0),
        clean.place(BOX, (100.0, 700.0), 1),
    );
    assert!(clean.cover(near, 0.75, hold) < clean.cover(far, 0.75, hold));
    assert!(clean.cover(near, 0.25, hold) > clean.cover(far, 0.25, hold));
}

#[test]
fn a_box_of_no_size_is_all_start() {
    let sweep = ToneFront::CORNER;
    let place = sweep.place((0.0, 0.0), (5.0, 5.0), 3);
    assert!((0.0..=1.0).contains(&place));
    assert!(place <= sweep.grain + 1e-5);
}

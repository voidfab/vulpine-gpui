//! The rain and the mark it leaves: the plan's four REDs first (the settled cells are the mask's, nothing outside the
//! strip, no frame after the settle, one seed one fall), then the fall itself, letting go and the switch.

use super::*;
use std::collections::BTreeMap;

/// A ring with a soft edge on `side` by `side` pixels: covered, half covered and clear cells.
fn ring(side: usize) -> Vec<u8> {
    let mid = side as f32 / 2.0;
    (0..side * side)
        .map(|i| {
            let (x, y) = ((i % side) as f32 + 0.5, (i / side) as f32 + 0.5);
            let d = (x - mid).hypot(y - mid) / mid;
            ((1.0 - ((d - 0.7).abs() - 0.2) * 12.0).clamp(0.0, 1.0) * 255.0) as u8
        })
        .collect()
}

fn mask() -> RainMask {
    RainMask::from_alpha(&ring(90), 90, 90, 20, 20)
}

fn spec() -> RainSpec {
    RainSpec {
        cols: 160,
        rows: 32,
        at: (30, 6),
        threshold: 0.4,
        density: 0.4,
        seed: 7,
    }
}

fn lit(field: &mut RainField, moment: RainMoment) -> BTreeMap<(usize, usize), f32> {
    let mut out = Vec::new();
    field.cells(&moment, &mut out);
    let n = out.len();
    let cells: BTreeMap<_, _> = out
        .iter()
        .map(|c| ((usize::from(c.col), usize::from(c.row)), c.level))
        .collect();
    assert_eq!(cells.len(), n, "each cell once");
    cells
}

fn falling(t: f64) -> RainMoment {
    RainMoment {
        fall: Some(t),
        gone: None,
    }
}

fn dropping(fell: f64, since: f64) -> RainMoment {
    RainMoment {
        fall: None,
        gone: Some((fell, since)),
    }
}

/// The mask's cells at or over the threshold, where they sit in the strip.
fn wanted(spec: &RainSpec, mask: &RainMask) -> BTreeMap<(usize, usize), f32> {
    let mut out = BTreeMap::new();
    for row in 0..mask.rows() {
        for col in 0..mask.cols() {
            let (x, y) = (col as i32 + spec.at.0, row as i32 + spec.at.1);
            let inside = (0..spec.cols as i32).contains(&x) && (0..spec.rows as i32).contains(&y);
            let cover = mask.cover(col, row);
            if inside && cover >= spec.threshold {
                out.insert((x as usize, y as usize), cover);
            }
        }
    }
    out
}

#[test]
fn at_settle_the_lit_cells_are_the_masks_at_the_threshold() {
    let mask = mask();
    for seed in [1, 7, 99] {
        let spec = RainSpec { seed, ..spec() };
        let want = wanted(&spec, &mask);
        assert!(want.len() > 100, "a ring to find: {}", want.len());
        assert!(
            want.values().any(|c| *c < 0.95),
            "with half covered cells in it"
        );
        let mut field = RainField::new(&spec, &mask);
        for t in [SETTLE_SECS, SETTLE_SECS + 0.1, 60.0] {
            assert_eq!(lit(&mut field, falling(t)), want, "seed {seed} at {t}");
        }
    }
}

#[test]
fn no_cell_is_lit_outside_the_strip() {
    // the mask whole in the strip, and hanging over each edge of it
    let mask = mask();
    for at in [(30, 6), (-9, -7), (150, 20)] {
        let spec = RainSpec { at, ..spec() };
        let mut field = RainField::new(&spec, &mask);
        let mut most = 0;
        for i in 0..=90 {
            let t = f64::from(i) / 60.0;
            for moment in [falling(t), dropping(0.4, t), dropping(SETTLE_SECS, t)] {
                let cells = lit(&mut field, moment);
                most = most.max(cells.len());
                for ((col, row), level) in cells {
                    assert!(col < spec.cols && row < spec.rows, "({col}, {row}) at {t}");
                    assert!(level > 0.0 && level <= 1.0, "level {level}");
                }
            }
        }
        assert!(most > 100, "something fell: {most}");
    }
}

#[test]
fn a_run_asks_no_frame_after_its_settle() {
    let mut run = RainRun::default();
    assert!(!run.needs_frame(0.0), "off at rest");
    run.turn(true, 10.0, false);
    let whole = SETTLE_SECS + CRISP_SECS;
    assert!(whole < 1.5, "a short fall: {whole} s");
    assert!(run.needs_frame(10.0) && run.needs_frame(10.0 + whole - 1e-6));
    for after in [0.0, 0.01, 5.0] {
        assert!(!run.needs_frame(10.0 + whole + after), "{after} s after");
    }
    assert!(run.is_on());
    run.turn(false, 20.0, false);
    assert!(run.needs_frame(20.0) && !run.needs_frame(20.0 + LET_GO_SECS));
    assert!(!run.is_on());
}

#[test]
fn one_seed_is_one_fall() {
    let mask = mask();
    let mut a = RainField::new(&spec(), &mask);
    let mut b = RainField::new(&spec(), &mask);
    let mut c = RainField::new(&RainSpec { seed: 8, ..spec() }, &mask);
    let mut differs = 0;
    // read out of order: a moment does not depend on the ones read before it
    for i in [30, 5, 60, 12, 45, 5] {
        let t = falling(f64::from(i) / 60.0);
        let first = lit(&mut a, t);
        assert!(!first.is_empty(), "something falls at frame {i}");
        assert_eq!(first, lit(&mut b, t));
        differs += usize::from(first != lit(&mut c, t));
    }
    assert_eq!(differs, 6, "another seed, another fall");
}

#[test]
fn what_lands_stays_and_the_mark_fills_as_it_falls() {
    let (spec, mask) = (spec(), mask());
    let want = wanted(&spec, &mask);
    let mut field = RainField::new(&spec, &mask);
    let mut run_of = BTreeMap::new();
    let mut filled = Vec::new();
    for i in 0..=66 {
        let cells = lit(&mut field, falling(f64::from(i) / 60.0));
        let mut standing = 0;
        for (at, cover) in &want {
            let on = cells.get(at).is_some_and(|l| l >= cover);
            // a streak only passing lights a cell for a few frames; a landed one never goes out again
            let run = run_of.entry(*at).or_insert(0);
            *run = if on { *run + 1 } else { 0 };
            standing += usize::from(*run > 12);
        }
        filled.push(standing);
    }
    assert!(filled.is_sorted(), "it only fills: {filled:?}");
    let share = |i: usize| filled[i] as f64 / want.len() as f64;
    assert!(share(20) < 0.2, "not there at once: {}", share(20));
    assert!(
        share(48) > 0.35,
        "it stands among the grains: {}",
        share(48)
    );
}

#[test]
fn the_fall_starts_across_the_strip_and_thins_to_nothing() {
    let (spec, mask) = (spec(), mask());
    let mut field = RainField::new(&spec, &mask);
    let loose = |field: &mut RainField, t: f64| -> Vec<usize> {
        let columns = spec.at.0 as usize..spec.at.0 as usize + mask.cols();
        lit(field, falling(t))
            .keys()
            .map(|(col, _)| *col)
            .filter(|col| !columns.contains(col))
            .collect()
    };
    let counts: Vec<usize> = (0..=66)
        .map(|i| loose(&mut field, f64::from(i) / 60.0).len())
        .collect();
    let most = *counts.iter().max().unwrap();
    let peak = counts.iter().position(|n| *n == most).unwrap();
    assert!(most > 40, "a fall to see: {most}");
    assert!(peak < 36, "thickest early: frame {peak}");
    assert!(counts[54] * 4 < most, "thin near the end: {counts:?}");
    assert_eq!(counts[66], 0, "gone at the settle");
    let across = loose(&mut field, peak as f64 / 60.0);
    for quarter in 0..4 {
        let span = quarter * spec.cols / 4..(quarter + 1) * spec.cols / 4;
        assert!(
            across.iter().any(|c| span.contains(c)),
            "grains in quarter {quarter}"
        );
    }
}

#[test]
fn let_go_the_mark_drops_from_where_it_stands_and_leaves() {
    let (spec, mask) = (spec(), mask());
    let mut field = RainField::new(&spec, &mask);
    let stood = lit(&mut field, falling(SETTLE_SECS));
    assert_eq!(
        lit(&mut field, dropping(SETTLE_SECS, 0.0)),
        stood,
        "from where it stands"
    );
    // let go mid-fall: what has landed and what is in the air, no jump
    assert_eq!(
        lit(&mut field, dropping(0.5, 0.0)),
        lit(&mut field, falling(0.5))
    );
    // weighed by its light, it only goes down
    let mut last = 0.0;
    for i in 0..18 {
        let cells = lit(&mut field, dropping(SETTLE_SECS, f64::from(i) / 60.0));
        assert!(!cells.is_empty(), "still dropping at frame {i}");
        let light: f32 = cells.values().sum();
        let low = cells.iter().map(|((_, r), l)| *r as f32 * l).sum::<f32>() / light;
        assert!(low >= last - 1.0, "frame {i}: {last} to {low}");
        last = last.max(low);
    }
    assert!(last > 20.0, "down by the strip's foot: {last}");
    assert!(lit(&mut field, dropping(SETTLE_SECS, LET_GO_SECS)).is_empty());
}

#[test]
fn the_crisp_picture_comes_up_over_whole_cells_and_goes_first() {
    assert_eq!(falling(SETTLE_SECS).crisp(), 0.0);
    assert_eq!(falling(SETTLE_SECS).grain(), 1.0);
    let end = falling(SETTLE_SECS + CRISP_SECS);
    assert_eq!((end.crisp(), end.grain()), (1.0, 0.0));
    for i in 0..=100 {
        let m = falling(SETTLE_SECS + CRISP_SECS * f64::from(i) / 100.0);
        // one over the other, the mark never dims under the hand-over by more than a quarter
        let shows = 1.0 - (1.0 - m.crisp()) * (1.0 - m.grain());
        assert!(shows > 0.75, "{shows} at {i}");
    }
    let whole = SETTLE_SECS + CRISP_SECS;
    assert_eq!(dropping(whole, 0.0).crisp(), 1.0, "no jump when let go");
    assert_eq!(dropping(whole, 0.2).crisp(), 0.0);
    assert_eq!(dropping(whole, 0.2).grain(), 1.0);
}

#[test]
fn a_run_turned_back_keeps_what_it_let_go_and_reduced_motion_only_switches() {
    let mut run = RainRun::default();
    run.turn(true, 0.0, false);
    run.turn(true, 0.2, false);
    assert_eq!(run.moment(0.4), Some(falling(0.4)), "on twice is on once");
    run.turn(false, 0.5, false);
    assert_eq!(run.moment(0.6).unwrap().gone.unwrap().0, 0.5);
    run.turn(true, 0.7, false);
    let both = run.moment(0.75).unwrap();
    assert!(both.fall.is_some() && both.gone.is_some(), "{both:?}");
    // held: the same state, nothing moving
    run.hold(true);
    assert!(run.needs_frame(0.75), "held as it is changes nothing");
    run.hold(false);
    assert!(!run.is_on() && !run.needs_frame(0.75));
    run.turn(true, 1.0, true);
    assert!(run.is_on() && !run.needs_frame(1.0), "simply there");
    run.turn(false, 1.0, true);
    assert!(!run.is_on() && !run.needs_frame(1.0), "simply gone");
}

#[test]
fn coverage_is_the_mean_alpha_under_a_cell() {
    // 3 by 2 pixels on 2 by 1 cells: the middle column is cut in two
    let mask = RainMask::from_alpha(&[255, 0, 0, 255, 255, 0], 3, 2, 2, 1);
    assert!((mask.cover(0, 0) - 2.5 / 3.0).abs() < 1e-6);
    assert!((mask.cover(1, 0) - 0.5 / 3.0).abs() < 1e-6);
    assert_eq!(mask.cover(2, 0), 0.0);
    assert_eq!(RainMask::from_alpha(&[], 0, 0, 2, 2).cover(1, 1), 0.0);
}

use std::f32::consts::PI;

use super::*;

/// The magic page's five rings, outer first: a tick ring, a gauge, a sweep hand with a budget mark, an iris, a small
/// gauge.
fn rings() -> Vec<InstrumentRing> {
    vec![
        InstrumentRing::new(
            0.92,
            0.08,
            RingKind::Ticks {
                ticks: 72,
                major: 6,
            },
            0.0,
            60.0,
        ),
        InstrumentRing::new(
            0.77,
            0.09,
            RingKind::Gauge {
                segments: 40,
                sweep: 1.5 * PI,
            },
            420.0,
            820.0,
        ),
        InstrumentRing::new(
            0.63,
            0.08,
            RingKind::Hand {
                sweep: 1.5 * PI,
                mark: Some(8.3),
            },
            0.0,
            10.0,
        ),
        InstrumentRing::new(0.48, 0.12, RingKind::Iris { spokes: 32 }, 0.0, 1.0),
        InstrumentRing::new(
            0.33,
            0.07,
            RingKind::Gauge {
                segments: 24,
                sweep: 5.0 / 3.0 * PI,
            },
            0.0,
            1.0,
        ),
    ]
}

fn series(seed: f32) -> Vec<f32> {
    (0..40)
        .map(|i| (0.5 + 0.5 * (i as f32 * 0.37 + seed).sin()).clamp(0.0, 1.0))
        .collect()
}

/// Every mark of every ring lies inside the outer radius for all values (below, inside and above each range),
/// at every moment of the assembly and of the isolate move of every ring, and the numeral sits inside it too.
#[test]
fn every_mark_lies_inside_the_outer_radius_for_all_values() {
    let c = (200.0, 196.0);
    for outer in [60.0f32, 150.0, 240.0] {
        let mut inst = RingInstrument::new(outer, rings());
        let mut out = Vec::new();
        let mut worst = 0.0f32;
        let picks = [None, Some(0), Some(1), Some(2), Some(3), Some(4)];
        for step in 0..=24 {
            let share = step as f32 / 24.0 * 1.4 - 0.2;
            for (i, s) in rings().iter().enumerate() {
                inst.place(i, s.lo + (s.hi - s.lo) * share);
            }
            inst.set_series(&series(share * 7.0), 0.0);
            inst.step(10.0);
            for pick in picks {
                for amount in [0.0f32, 0.3, 0.7, 1.0, 1.15] {
                    let geo = layout(&inst.rings, outer, pick, amount);
                    for (i, (spec, g)) in inst.rings.iter().zip(&geo).enumerate() {
                        for assemble in [0.05f32, 0.5, 1.0] {
                            let shown = series(share * 3.0);
                            let pose = RingPose {
                                radius: g.radius,
                                width: g.width,
                                value: share,
                                target: 1.0 - share,
                                phase: share * 9.0,
                                series: &shown,
                                assemble,
                                alpha: g.alpha,
                                focus: g.focus,
                            };
                            out.clear();
                            ring_marks(spec, i as u8, c, inst.unit(), &pose, &mut out);
                            for m in &out {
                                let r = m.reach(c.0, c.1);
                                worst = worst.max(r / outer);
                                assert!(
                                    r <= outer + 1e-3,
                                    "outer {outer}, share {share}, pick {pick:?} {amount}: {m:?} reaches {r}"
                                );
                            }
                        }
                    }
                }
            }
            out.clear();
            inst.marks(c, "8888", 10.0, &mut out);
            assert!(out.iter().all(|m| m.reach(c.0, c.1) <= outer + 1e-3));
        }
        assert!(
            worst > 0.95,
            "the outermost marks come close to the rim: {worst}"
        );
    }
}

/// Each gauge's lit arc (and the hand ring's) grows with its value and never falls, from below its range to
/// above it, and spans the whole sweep's lit share at its top.
#[test]
fn each_gauges_lit_arc_is_monotone_in_its_value() {
    let c = (0.0, 0.0);
    for (i, spec) in rings().iter().enumerate() {
        if !matches!(spec.kind, RingKind::Gauge { .. } | RingKind::Hand { .. }) {
            continue;
        }
        let mut last = -1.0f32;
        let mut out = Vec::new();
        for step in 0..=600 {
            let value = spec.lo + (spec.hi - spec.lo) * (step as f32 / 500.0 - 0.1);
            let share = spec.share(value);
            out.clear();
            let pose = RingPose {
                radius: spec.radius * 150.0,
                width: spec.width * 150.0,
                value: share,
                target: share,
                phase: 0.0,
                series: &[],
                assemble: 1.0,
                alpha: 1.0,
                focus: 0.0,
            };
            ring_marks(spec, i as u8, c, 1.0, &pose, &mut out);
            let lit: f32 = out.iter().map(RingMark::lit_angle).sum();
            assert!(
                lit >= last - 1e-5,
                "ring {i}: the lit arc fell from {last} to {lit} at {value}"
            );
            last = lit;
        }
        assert!(last > 0.5, "ring {i} lights a real arc at its top: {last}");
    }
}

/// Once its springs settle and the assembly has ended the instrument asks for no frame, whatever moved it
/// (values, a series, the tick ring's turn, an isolate and its fold, a hover).
#[test]
fn at_rest_the_stepper_asks_for_no_frame() {
    let mut inst = RingInstrument::new(150.0, rings());
    assert!(!inst.needs_frame(0.0), "a new instrument is at rest");
    inst.assemble(1.0);
    assert!(inst.needs_frame(1.0) && inst.needs_frame(1.5));
    let built = 1.0 + f64::from(inst.assembly.secs(5));
    inst.step(built + 0.01);
    assert!(!inst.needs_frame(built + 0.01), "assembled and at rest");
    // a beat: every ring moves
    let t = built + 1.0;
    for (i, s) in rings().iter().enumerate() {
        inst.set_value(i, s.lo + (s.hi - s.lo) * 0.7, t);
    }
    inst.set_series(&series(2.0), t);
    inst.turn(-PI / 48.0, t);
    inst.hover(Some(3), t);
    inst.step(t + 0.05);
    assert!(inst.needs_frame(t + 0.05), "moving after a beat");
    inst.isolate(Some(3), t + 0.1);
    inst.step(t + 0.2);
    assert!(inst.isolation().0 == Some(3) && inst.isolation().1 > 0.1);
    inst.isolate(None, t + 1.2);
    inst.hover(None, t + 1.2);
    let mut frames = 0;
    let mut settled_at = None;
    for f in 0..600 {
        let now = t + 1.2 + f64::from(f) / 120.0;
        inst.step(now);
        if inst.needs_frame(now) {
            frames += 1;
        } else if settled_at.is_none() {
            settled_at = Some(now - t - 1.2);
        }
    }
    let settled = settled_at.expect("it settles");
    assert!(settled < 4.0, "settles in a few seconds: {settled}");
    // a beat's springs settle inside a second, so a feed beating once a second leaves it at rest between beats
    let mut beat = RingInstrument::new(150.0, rings());
    for (i, s) in rings().iter().enumerate() {
        beat.set_value(i, s.hi, 0.0);
    }
    beat.set_series(&series(1.0), 0.0);
    beat.turn(-PI / 36.0, 0.0);
    beat.step(0.85);
    assert!(
        !beat.needs_frame(0.85),
        "a full-range beat rests within 0.85 s"
    );
    assert_eq!(inst.isolation(), (None, 0.0), "folded");
    // and stays at rest, with the values exactly on their targets
    let end = t + 10.0;
    inst.step(end);
    assert!(!inst.needs_frame(end) && frames > 0);
    assert!((inst.shown(1) - (420.0 + 400.0 * 0.7)).abs() < 1e-3);
    assert!(inst
        .series_shown()
        .iter()
        .zip(series(2.0))
        .all(|(a, b)| (a - b).abs() < 1e-6));
}

#[test]
fn the_assembly_builds_ring_by_ring_outer_first_and_the_numeral_last() {
    let a = Assemble::DEFAULT;
    let at = |i: usize, t: f32| a.ring(i, t);
    assert_eq!(at(0, 0.0), 0.0);
    assert!(at(0, 0.3) > at(1, 0.3) && at(1, 0.3) >= at(4, 0.3));
    assert!(a.numeral(5, a.secs(5) - 0.3) < 1.0 && a.numeral(5, a.secs(5)) >= 1.0 - 1e-6);
    let mut inst = RingInstrument::new(150.0, rings());
    inst.assemble(0.0);
    for (i, s) in rings().iter().enumerate() {
        inst.place(i, s.lo + (s.hi - s.lo) * 0.5);
    }
    inst.set_series(&series(0.0), 0.0);
    inst.step(5.0);
    let count = |t: f64| {
        let mut out = Vec::new();
        inst.marks((0.0, 0.0), "612", t, &mut out);
        out
    };
    assert!(count(0.0).is_empty(), "nothing before it starts");
    let early = count(0.15);
    assert!(early.iter().all(|m| m.ring == 0), "the outer ring first");
    let built = count(5.0);
    assert!(built
        .iter()
        .any(|m| m.ring == NUMERAL && m.kind == RingMarkKind::Digit));
    // the mark budget: arcs as bands, not a quad per pixel
    assert!(built.len() < 600, "{} marks", built.len());
}

#[test]
fn isolate_pulls_one_ring_out_and_parts_the_others_then_folds() {
    let mut inst = RingInstrument::new(150.0, rings());
    let rest = inst.layout();
    inst.isolate(Some(2), 0.0);
    inst.step(1.5);
    let out = inst.layout();
    assert!(out[2].width > rest[2].width * 1.6 && out[2].focus > 0.99);
    // inner rings part inward, outer ones outward, and both dim
    assert!(out[1].radius > rest[1].radius && out[3].radius < rest[3].radius);
    assert!(out[0].alpha < 0.4 && out[4].alpha < 0.4 && out[2].alpha == 1.0);
    // a click on the same ring again folds it (the host's toggle), and the hit test finds rings by their bands
    let g = rest[3];
    assert_eq!(inst.hit(0.0, -out[3].radius), Some(3));
    assert_eq!(inst.hit(0.0, 0.0), None);
    assert_eq!(inst.hit(200.0, 0.0), None);
    inst.isolate(None, 2.0);
    inst.step(4.0);
    assert_eq!(inst.layout()[3].radius, g.radius);
    assert_eq!(inst.picked(), None);
}

#[test]
fn the_tick_ring_turns_only_by_its_steps_and_the_numeral_draws_its_digits() {
    let mut inst = RingInstrument::new(150.0, rings());
    for b in 0..3 {
        inst.turn(-0.1, f64::from(b) * 0.3);
    }
    inst.step(20.0);
    let mut out = Vec::new();
    inst.marks((0.0, 0.0), "", 20.0, &mut out);
    let first = out
        .iter()
        .find(|m| m.ring == 0 && m.kind == RingMarkKind::TickMajor)
        .expect("a long tick");
    let MarkShape::Bar { x0, y0, .. } = first.shape else {
        panic!("a bar")
    };
    // three steps of -0.1 turned the ring 0.3 rad the other way (counterclockwise on screen)
    assert!((y0.atan2(x0) - 0.3).abs() < 1e-3, "{}", y0.atan2(x0));
    out.clear();
    numeral_marks("8.8", (0.0, 0.0), 20.0, 1.0, 1.0, &mut out);
    assert_eq!(
        out.iter().filter(|m| m.kind == RingMarkKind::Digit).count(),
        15
    );
    out.clear();
    numeral_marks("1", (0.0, 0.0), 20.0, 1.0, 1.0, &mut out);
    assert_eq!(
        out.iter().filter(|m| m.kind == RingMarkKind::Digit).count(),
        2
    );
    assert_eq!(out.len(), 7);
}

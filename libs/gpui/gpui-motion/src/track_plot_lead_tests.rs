//! The gap, the lead and the search ring: a jump never draws a line, a still track has no lead, and a ring that has
//! stopped widening asks for no frame.

use super::super::tests::{plot, DT, TAG};
use super::*;

fn length(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The longest straight piece of any trail.
fn longest(m: &PlotMarks) -> f32 {
    m.trails
        .iter()
        .flat_map(|t| t.points.windows(2))
        .map(|w| length(w[0].0, w[1].0))
        .fold(0.0, f32::max)
}

/// Twenty fixes at 2 units a frame, a jump of 400 units, twenty more.
fn jumped(p: &mut TrackPlot) -> f64 {
    let mut now = 0.0;
    for n in 0..40u32 {
        now = f64::from(n) * DT;
        let x = 100.0 + 2.0 * n as f32 + if n >= 20 { 400.0 } else { 0.0 };
        p.update(1, (x, 200.0), TAG, now);
    }
    now
}

#[test]
fn a_jump_breaks_the_trail() {
    let mut p = plot(0.0);
    p.spec.gap = 60.0;
    let now = jumped(&mut p);
    let m = p.marks(now);
    assert_eq!(m.trails.len(), 2, "one track, two runs");
    assert!(m.trails.iter().all(|t| t.id == 1 && t.points.len() == 20));
    assert!(longest(&m) <= p.spec.gap, "a piece {} long", longest(&m));
    // lost, its last-known dashes keep the break
    p.lose(1, now);
    let m = p.marks(now + 0.1);
    let (left, right) = (100.0 + 38.0, 100.0 + 440.0);
    assert!(!m.lost[0].dashes.is_empty());
    for [a, b] in &m.lost[0].dashes {
        assert!(
            b.0 <= left + 0.01 || a.0 >= right - 0.01,
            "a dash {a:?} {b:?} crosses the jump"
        );
    }
}

#[test]
fn the_gap_is_measured_on_the_screen_and_a_flagged_jump_breaks_however_near() {
    // 400 host units are 40 on this screen: under the gap, one run
    let mut p = plot(0.0);
    p.spec.gap = 60.0;
    p.set_view(PlotView::new(0.1, (0.0, 0.0)));
    let now = jumped(&mut p);
    assert_eq!(p.marks(now).trails.len(), 1);
    // no gap rule: the host's flag alone breaks it
    let mut p = plot(0.0);
    for n in 0..10u32 {
        p.update(1, (n as f32, 0.0), TAG, f64::from(n) * DT);
    }
    p.jump(1, (30.0, 0.0), TAG, 10.0 * DT);
    p.update(1, (31.0, 0.0), TAG, 11.0 * DT);
    let m = p.marks(11.0 * DT);
    assert_eq!(m.trails.len(), 2);
    assert!(longest(&m) <= 1.001);
}

#[test]
fn the_fit_is_the_speed_of_a_steady_path_and_zero_once_still() {
    let path = |n: i32| {
        (
            f64::from(n) * DT,
            [f64::from(n) * DT * 30.0, f64::from(n) * DT * -40.0],
        )
    };
    let fixes: Vec<_> = (0..=60).rev().map(path).collect();
    let v = fitted_velocity(fixes.iter().copied(), 1.0, 0.6);
    assert!(
        (v[0] - 30.0).abs() < 1e-6 && (v[1] + 40.0).abs() < 1e-6,
        "{v:?}"
    );
    // it stops: the fit falls without a step, and is exactly zero a window later
    let mut last = 50.0;
    for n in 0..=60 {
        let now = 1.0 + f64::from(n) * 0.01;
        let v = fitted_velocity(fixes.iter().copied(), now, 0.6);
        let speed = v[0].hypot(v[1]);
        assert!((speed - last).abs() < 2.0, "at {now}: {last} then {speed}");
        last = speed;
    }
    assert_eq!(fitted_velocity(fixes.iter().copied(), 1.601, 0.6), [0.0; 2]);
    assert_eq!(fitted_velocity([], 1.0, 0.6), [0.0; 2]);
    assert_eq!(fitted_velocity([(1.0, [5.0, 5.0])], 1.0, 0.6), [0.0; 2]);
}

#[test]
fn the_lead_points_ahead_is_capped_and_is_none_for_a_still_track() {
    let mut p = plot(0.0);
    p.spec.lead = LeadSpec::DEFAULT;
    let max = p.spec.lead.max as f32;
    let mut now = 0.0;
    let mut x = 100.0f32;
    // 40 units a second: 48 ahead
    for _ in 0..60 {
        now += DT;
        x += 40.0 * DT as f32;
        p.update(1, (x, 200.0), TAG, now);
        p.update(2, (300.0, 100.0), TAG, now);
    }
    let m = p.marks(now);
    assert_eq!(m.leads.len(), 1, "the still track has no lead");
    let dots = &m.leads[0].dots;
    assert_eq!(m.leads[0].id, 1);
    let far = dots.last().unwrap().0;
    assert!(dots
        .iter()
        .all(|((dx, y), a)| *dx > x && (*y - 200.0).abs() < 0.01 && *a > 0.0));
    assert!(
        (far.0 - x) > 48.0 - 7.1 && (far.0 - x) <= 48.01,
        "{}",
        far.0 - x
    );
    // ten times as fast: capped
    for _ in 0..60 {
        now += DT;
        x += 400.0 * DT as f32;
        p.update(1, (x, 200.0), TAG, now);
    }
    let far = p.marks(now).leads[0].dots.last().unwrap().0;
    let at = p.position(1).unwrap();
    assert!(length(at, far) <= max + 0.01 && length(at, far) > max - 7.1);
    // it jumps: the lead starts again, not along the jump
    p.spec.gap = 100.0;
    now += DT;
    p.update(1, (x, 420.0), TAG, now);
    assert!(p.marks(now).leads.is_empty(), "no lead along a jump");
    // it stands still: no lead, and in the end no frame
    p.pause_sweep(now);
    let still = now + p.spec.lead.window + 0.01;
    assert!(p.marks(still).leads.is_empty());
    assert!(!p.needs_frame(now + 10.0), "a still track asks no frame");
}

#[test]
fn the_search_ring_widens_with_the_lost_speed_settles_and_goes_when_the_track_returns() {
    let mut p = plot(0.0);
    p.spec.search_secs = 4.0;
    p.spec.search_max = 200.0;
    p.pause_sweep(0.0);
    p.set_view(PlotView::new(2.0, (10.0, 0.0)));
    let mut now = 0.0;
    for n in 0..90 {
        now = f64::from(n) * DT;
        p.update(1, (100.0 + 20.0 * now as f32, 50.0), TAG, now);
    }
    assert!(p.marks(now).searches.is_empty(), "a seen track has no ring");
    let at = p.view().show(p.position(1).unwrap());
    p.lose(1, now);
    let mut last = 0.0f32;
    for n in 0..240 {
        let age = f64::from(n) * DT;
        p.step(now + age);
        let m = p.marks(now + age);
        let s = m.searches[0];
        assert_eq!((s.id, s.at), (1, at));
        assert!(s.radius >= last, "it only widens");
        // screen units: twice the 20 units a second it was last seen at
        assert!(
            s.radius >= 2.0 * 19.5 * age as f32,
            "it covers where the track may be"
        );
        last = s.radius;
        assert!(!s.settled);
        assert!(p.needs_frame(now + age), "widening asks");
    }
    let rest = now + 4.01;
    p.step(rest);
    assert!(!p.needs_frame(rest), "a settled ring asks no frame");
    let settled = p.marks(rest).searches[0];
    assert!(settled.settled);
    assert!(settled.alpha > 0.0 && settled.radius <= 2.0 * 200.0 + 20.0);
    p.step(rest + 60.0);
    assert_eq!(p.marks(rest + 60.0).searches[0], settled, "it stands");
    assert_eq!(p.marks(rest + 60.0).tags.len(), 1, "with its tag");
    // the track returns
    p.update(1, (180.0, 50.0), TAG, rest + 61.0);
    let m = p.marks(rest + 61.0);
    assert!(m.searches.is_empty());
    assert_eq!(m.blips.len(), 1);
    // lost again and forgotten
    p.lose(1, rest + 62.0);
    p.forget(1);
    assert!(p.ids().is_empty() && p.marks(rest + 62.0).searches.is_empty());
}

#[test]
fn a_lost_track_without_a_search_goes_as_before() {
    let mut p = plot(0.0);
    p.update(1, (100.0, 50.0), TAG, 0.0);
    p.lose(1, 1.0);
    assert!(p.marks(1.5).searches.is_empty());
    assert!(p.step(1.0 + p.spec.lost_secs));
    assert!(p.ids().is_empty());
}

/// The film's defect: a target at 40 units a second read "SPD 1" just after a jump, its new run fitted as if it had
/// stood still for the rest of the window.
#[test]
fn a_young_run_reads_its_whole_speed_or_none() {
    let mut p = plot(0.0);
    p.spec.gap = 60.0;
    let mut now = 0.0;
    for n in 0..80u32 {
        now = f64::from(n) * DT;
        let x = 100.0 + 40.0 * now as f32 + if n >= 40 { 300.0 } else { 0.0 };
        p.update(1, (x, 200.0), TAG, now);
        match p.velocity(1, now) {
            Some((vx, vy)) => {
                assert!(
                    (vx - 40.0).abs() < 0.5 && vy.abs() < 0.5,
                    "step {n}: {vx} {vy}"
                )
            }
            None => assert!(n % 40 < 4, "step {n}: no fit yet"),
        }
    }
    assert_eq!(p.velocity(1, now + 1.0), Some((0.0, 0.0)), "still");
    p.lose(1, now);
    assert_eq!(p.velocity(1, now), None);
}

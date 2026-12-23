//! The live line: liveline's math.test.ts cases for `range` and `momentum` ported, the spline's no-overshoot rule,
//! the tip's glide to rest and the burst's limits.

use super::*;
use vulpine_gpui_components::theme::rgb;

#[test]
fn range_adds_a_margin_and_keeps_the_current_and_reference_values() {
    // math.test.ts: computeRange.
    let (lo, hi) = range([10.0, 20.0], 15.0, None, MIN_SPAN);
    assert!(lo < 10.0 && hi > 20.0, "{lo}..{hi}");
    assert!(
        (lo - (10.0 - 1.2)).abs() < 1e-4 && (hi - 21.2).abs() < 1e-4,
        "12 %"
    );
    let (_, hi) = range([10.0, 20.0], 25.0, None, MIN_SPAN);
    assert!(hi > 25.0, "the current value is in view");
    let (lo, _) = range([10.0, 20.0], 15.0, Some(5.0), MIN_SPAN);
    assert!(lo < 5.0, "the reference is in view");
    let (lo, hi) = range([10.0, 10.0, 10.0], 10.0, None, MIN_SPAN);
    assert!(hi - lo > 0.0, "a flat series still has a span");
    assert!((hi - lo - MIN_SPAN).abs() < 1e-5);
    let (lo, hi) = range([50.0], 50.0, None, MIN_SPAN);
    assert!(
        ((lo + hi) / 2.0 - 50.0).abs() < 0.1,
        "symmetric about a single value"
    );
    let (lo, hi) = range([f32::NAN], 3.0, None, 10.0);
    assert!(
        lo.is_finite() && hi.is_finite() && lo < 3.0 && hi > 3.0,
        "a NaN is skipped"
    );
}

#[test]
fn small_changes_use_the_minimum_span_and_stop_at_high_refresh_rates() {
    let mut opts = LiveOpts::new(10., rgb(0xff7a3d));
    opts.min_span = 100.;
    let mut l = LiveLine::new(opts);
    l.push(0., 4800.);
    l.step(0.);
    l.push(1., 4801.);
    let (_, (lo, hi)) = l.target().unwrap();
    assert!(hi - lo >= 100., "{lo}..{hi}");
    for _ in 0..240 {
        l.step(1000. / 120.);
    }
    assert!(!l.step(1000. / 120.).moving);
    assert_eq!(l.shown(), 4801.);
}

#[test]
fn sub_pixel_progress_below_one_float_step_terminates() {
    let mut l = LiveLine::new(LiveOpts::new(10., rgb(0xff7a3d)));
    l.push(0., 4800.);
    l.step(0.);
    l.push(1., 4801.);
    for _ in 0..500 {
        l.step(1000. / 240.);
    }
    assert!(!l.step(1000. / 240.).moving);
    assert_eq!(l.shown(), 4801.);
}

#[test]
fn momentum_reads_the_last_five_against_the_lookback() {
    // math.test.ts: detectMomentum.
    assert_eq!(momentum(&[1.0, 2.0, 3.0]), Momentum::Flat, "under five");
    assert_eq!(
        momentum(&[10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 20.0]),
        Momentum::Up
    );
    assert_eq!(
        momentum(&[20.0, 19.0, 18.0, 17.0, 16.0, 15.0, 10.0]),
        Momentum::Down
    );
    assert_eq!(
        momentum(&[10.0, 10.1, 10.2, 10.05, 10.15, 10.1]),
        Momentum::Flat
    );
    assert_eq!(momentum(&[5.0; 6]), Momentum::Flat, "all the same");
}

#[test]
fn the_speed_is_slow_for_a_jump_fast_for_a_tick_and_whole_under_reduce_motion() {
    let span = (0.0, 100.0);
    let jump = adaptive_speed(100.0, 0.0, span, false);
    let tick = adaptive_speed(1.0, 0.0, span, false);
    assert!((jump - LERP_BASE).abs() < 1e-6, "{jump}");
    assert!(tick > jump && tick <= LERP_BASE + ADAPTIVE_BOOST, "{tick}");
    assert_eq!(adaptive_speed(100.0, 0.0, span, true), 1.0);
}

#[test]
fn the_spline_passes_every_reading_and_never_overshoots_a_gap() {
    let pts = [
        (0.0, 10.0),
        (10.0, 30.0),
        (20.0, 28.0),
        (30.0, 80.0),
        (40.0, 80.0),
        (50.0, 5.0),
    ];
    let curves = monotone(&pts);
    assert_eq!(curves.len(), pts.len() - 1);
    for (i, c) in curves.iter().enumerate() {
        assert_eq!((c[0], c[3]), (pts[i], pts[i + 1]), "through the readings");
        let (a, b) = (pts[i].1.min(pts[i + 1].1), pts[i].1.max(pts[i + 1].1));
        for k in 0..=32 {
            let (_, y) = bezier_at(c, k as f32 / 32.0);
            assert!(
                y >= a - 1e-3 && y <= b + 1e-3,
                "gap {i}: {y} outside {a}..{b}"
            );
        }
    }
    // A flat gap stays flat; two points are a straight line.
    let (_, y) = bezier_at(&curves[3], 0.5);
    assert!((y - 80.0).abs() < 1e-4);
    let line = monotone(&[(0.0, 0.0), (3.0, 3.0)]);
    let (x, y) = bezier_at(&line[0], 0.5);
    assert!((x - y).abs() < 1e-4);
    assert!(monotone(&[(0.0, 1.0)]).is_empty());
    assert_eq!(spline_points(&pts, 4).len(), 1 + 5 * 4);
}

fn line() -> LiveLine {
    let mut opts = LiveOpts::new(30.0, rgb(0xff7a3d));
    opts.min_span = 100.0;
    let mut l = LiveLine::new(opts);
    for i in 0..12 {
        l.push(f64::from(i), 1000.0 + (i as f32 * 0.9).sin() * 40.0);
    }
    l
}

#[test]
fn the_tip_glides_to_a_new_reading_and_then_rests() {
    let mut l = line();
    assert!(!l.step(16.0).moving, "the first draw lands at once");
    l.push(12.0, 1400.0);
    let first = l.step(16.0);
    assert!(first.moving, "a new reading glides");
    assert!(l.shown() > 1000.0 && l.shown() < 1400.0, "{}", l.shown());
    let mut frames = 1;
    while l.step(16.0).moving {
        frames += 1;
        assert!(frames < 400, "the tip never rests");
    }
    assert!(frames > 5, "a glide, not a jump: {frames}");
    assert_eq!(l.shown(), 1400.0, "it lands on the reading");
    let (lo, hi) = l.span();
    assert!(lo < 960.0 && hi > 1400.0, "the span fits: {lo}..{hi}");
    for _ in 0..3 {
        assert!(!l.step(16.0).moving, "at rest nothing moves");
    }
}

#[test]
fn reduce_motion_lands_a_reading_at_once_and_bursts_nothing() {
    let mut l = line();
    l.opts.reduce_motion = true;
    l.step(16.0);
    l.push(12.0, 1900.0);
    assert!(!l.step(16.0).moving);
    assert_eq!(l.shown(), 1900.0);
    assert!(l.motes().is_empty());
}

#[test]
fn a_spike_bursts_capped_and_the_motes_die_away() {
    let mut l = line();
    l.step(16.0);
    // Readings climbing, then a spike: up momentum and a swing over 8 % of the span.
    for (k, v) in [1050.0, 1100.0, 1150.0, 1200.0, 1700.0]
        .into_iter()
        .enumerate()
    {
        l.push(12.0 + k as f64, v);
        l.step(16.0);
    }
    assert!(!l.motes().is_empty(), "the spike burst");
    assert!(l.motes().len() <= MOTES_MOST);
    let mut frames = 0;
    while l.step(16.0).moving {
        frames += 1;
        assert!(frames < 400, "never rests");
    }
    assert!(l.motes().is_empty(), "the motes die within their life");
}

#[test]
fn the_cooldown_elapses_between_readings_not_just_when_a_packet_arrives() {
    let mut l = line();
    l.step(16.);
    l.push(12., 1500.);
    l.step(16.);
    assert!(!l.motes().is_empty());
    for _ in 0..80 {
        l.step(16.);
    }
    assert!(l.motes().is_empty());
    l.push(13., 2000.);
    l.step(16.);
    assert!(
        !l.motes().is_empty(),
        "a second swing after more than a second"
    );
}

#[test]
fn an_interrupted_tip_becomes_a_real_unclipped_historical_peak() {
    let mut l = line();
    l.step(16.);
    l.push(12., 5000.);
    l.step(16.);
    let before = l.shown();
    l.push(13., 800.);
    l.step(0.);
    assert_eq!(l.shown(), before);
    let chart = l.chart();
    assert!(chart.span.1 >= 5000., "peak clipped at {}", chart.span.1);
    assert_eq!(chart.points[12], (12., 5000.));
}

#[test]
fn the_burst_limiter_waits_out_its_cooldown_and_its_run() {
    let mut b = SwingBurst::default();
    assert!(b.fire(Momentum::Up, 0.5, (0.5, 0.5), 16.0) > 0.0);
    assert_eq!(
        b.fire(Momentum::Up, 0.5, (0.5, 0.5), 16.0),
        0.0,
        "cooling down"
    );
    assert!(b.fire(Momentum::Up, 0.5, (0.5, 0.5), 400.0) > 0.0);
    assert!(b.fire(Momentum::Up, 0.5, (0.5, 0.5), 400.0) > 0.0);
    assert_eq!(
        b.fire(Momentum::Up, 0.5, (0.5, 0.5), 400.0),
        0.0,
        "three running, then a calm swing is owed"
    );
    assert_eq!(b.fire(Momentum::Up, 0.01, (0.5, 0.5), 400.0), 0.0);
    assert!(
        b.fire(Momentum::Up, 0.5, (0.5, 0.5), 400.0) > 0.0,
        "calm reset"
    );
    assert_eq!(
        b.fire(Momentum::Down, 0.5, (0.5, 0.5), 400.0),
        0.0,
        "down never bursts"
    );
    assert!(b.motes.len() <= MOTES_MOST);
}

#[test]
fn the_chart_draws_inside_its_box_in_every_look() {
    let mut l = line();
    l.opts.reference = Some((1100.0, rgb(0x888c96)));
    l.step(16.0);
    let chart = l.chart();
    for look in PaintMode::ALL {
        let shapes = chart.shapes(look, 320.0, 120.0);
        assert!(!shapes.is_empty(), "{look:?}");
    }
    let flat = chart.shapes(PaintMode::Flat, 320.0, 120.0);
    for s in &flat {
        if let Figure::Line { points, .. } = s {
            for (x, y) in points {
                assert!((0.0..=320.0).contains(x) && (0.0..=120.0).contains(y));
            }
        }
    }
    assert!(chart.shapes(PaintMode::Flat, 0.0, 120.0).is_empty());
    assert!(l.says().ends_with("steady") || l.says().contains(','));
}

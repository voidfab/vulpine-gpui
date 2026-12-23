use super::*;
use crate::chart::interact::brushed;
use gpui::Modifiers;
use vulpine_gpui_components::theme::rgb;

fn stream(f: impl Fn(usize) -> f32, n: usize) -> Arc<Stream> {
    let mut s = Stream::with_capacity(n);
    for i in 0..n {
        assert!(s.push(i as f64, f(i)));
    }
    Arc::new(s)
}

/// Two lines over 0..=100: a low flat one and a high one with a peak at 50.
fn two() -> Vec<StreamLine> {
    vec![
        StreamLine::new(stream(|_| 10.0, 101), rgb(0x6fd3ff)),
        StreamLine::new(
            stream(|i| if i == 50 { 95.0 } else { 80.0 }, 101),
            rgb(0xff7a3d),
        ),
    ]
}

#[test]
fn the_crosshair_snaps_to_the_nearest_point_of_the_nearest_series() {
    let lines = two();
    let (w, h) = (400.0, 100.0);
    let plot = framed(&lines, (0.0, 100.0), w, (0.0, 100.0), &[]);
    let drawn = points_px(&plot, w, h);
    // The high line is drawn near the top (y about 20 px), the low one near the bottom (y 90 px).
    let near_top = snap_point(&drawn, (201.0, 25.0)).expect("a point");
    assert_eq!(near_top.0, 1, "nearer the high line");
    let (x, y) = drawn[1][near_top.1];
    assert!((x - 200.0).abs() <= 4.0, "snapped to the nearest x: {x}");
    assert!(y < 10.0, "the peak at 50 survives the decimation: {y}");
    let near_bottom = snap_point(&drawn, (120.0, 80.0)).expect("a point");
    assert_eq!(near_bottom.0, 0, "nearer the low line");
    assert_eq!(snap_point(&[], (1.0, 1.0)), None);
    assert_eq!(snap_point(&drawn, (f32::NAN, 1.0)), None);
    assert_eq!(snap_point(&[Vec::new()], (1.0, 1.0)), None);
}

#[test]
fn the_crosshair_can_inspect_both_extremes_at_one_timestamp() {
    // Stream accepts two observations at the same x. The decimator keeps both
    // extrema, so neither end of that vertical stroke may be unreachable.
    let drawn = [vec![(0., 40.), (8., 80.), (8., 5.), (16., 40.)]];
    assert_eq!(snap_point(&drawn, (8., 6.)), Some((0, 2)));
    assert_eq!(snap_point(&drawn, (8.5, 79.)), Some((0, 1)));
    assert_eq!(snap_point(&drawn, (7.5, 6.)), Some((0, 2)));
    assert_eq!(snap_point(&drawn, (4., 5.)), Some((0, 0)));
}

#[test]
fn a_gap_does_not_turn_one_stream_into_competing_lines() {
    let mut s = Stream::new();
    s.push(0., 10.);
    s.push(4., 5.);
    s.push_after_gap(6., 95.);
    s.push(10., 90.);
    let lines = [StreamLine::new(Arc::new(s), rgb(0xff7a3d))];
    let plot = framed(&lines, (0., 10.), 100., (0., 100.), &[]);
    let drawn = points_px(&plot, 100., 100.);
    // Slightly closer to reading 4 than 6, even though 6 is at the pointer's height.
    assert_eq!(snap_point(&drawn, (49., 5.)), Some((0, 1)));
}

#[test]
fn reset_cancels_a_brush_even_before_zooming() {
    let mut state = Interact::default();
    state.press(10.);
    state.drag_to(80.);
    assert!(state.reset());
    assert!(!state.release((0., 100.), 100., 1.));
    assert!(state.view.is_none());
}

#[test]
fn interrupted_runs_keep_global_bucket_extremes_even_when_most_samples_are_missing() {
    let mut s = Stream::new();
    for i in 0..10_000 {
        assert!(s.push_after_gap((2 * i) as f64, ((i * 53) % 89) as f32));
    }
    assert!(!s.push_after_gap(0., 99.));
    assert_eq!(s.gaps(), 9999);
    for x in [(0., 19998.), (328., 456.), (1., 1.)] {
        let runs = s.runs(x, 95., rgb(0xff7a3d), 1.);
        assert!(runs.len() <= 96);
        assert!(runs.iter().all(|r| r.points.len() == 1));
        let expected = s.series(x, 95., rgb(0xff7a3d), 1.);
        assert!(runs.iter().flat_map(|r| &r.points).eq(&expected.points));
    }
}

#[test]
fn a_brush_maps_through_the_drawn_x_range() {
    let lines = two();
    let full = full_x(&lines).expect("a range");
    assert_eq!(full, (0.0, 100.0));
    // Zoom to 40..=80 (whole units), then brush the plot's left half: 40..60 is what was drawn there.
    let mut interact = Interact {
        view: Some((40.0, 80.0)),
        ..Interact::default()
    };
    let shown = interact.window(full);
    assert_eq!(brushed(shown, 400.0, 0.0, 200.0), Some((40.0, 60.0)));
    interact.press(0.0);
    interact.drag_to(200.0);
    assert!(interact.release(full, 400.0, 4.0));
    assert_eq!(interact.view, Some((40.0, 60.0)));
    // The plot drawn for that window starts its x at the window's start.
    let plot = framed(&lines, interact.window(full), 400.0, (0.0, 100.0), &[]);
    assert_eq!(plot.x, (0.0, 20.0));
    let first = plot.series[1].points.first().copied().expect("a point");
    assert!(first.0.abs() < 1e-6, "{first:?}");
}

#[test]
fn a_plain_wheel_does_not_zoom() {
    let full = (0.0, 100.0);
    let mut interact = Interact::default();
    assert_eq!(wheel_lines(3.0, &Modifiers::default()), None, "the page's");
    let held = Modifiers {
        platform: true,
        ..Modifiers::default()
    };
    let lines = wheel_lines(3.0, &held).expect("Command zooms");
    assert!(interact.wheel(full, lines, 0.5, 4.0));
    let (lo, hi) = interact.window(full);
    assert!(
        hi - lo < 100.0 && lo.fract() == 0.0 && hi.fract() == 0.0,
        "{lo}..{hi}"
    );
}

#[test]
fn a_long_series_is_drawn_at_the_pixel_width_with_every_peak() {
    // 200,000 readings with a spike every 7,919: the plot draws about two points per 2 px bucket, and each
    // bucket's true min and max is among them.
    let n = 200_000;
    let s = stream(
        |i| {
            if i % 7_919 == 3 {
                900.0
            } else {
                (i as f32 * 0.01).sin() * 10.0 + 100.0
            }
        },
        n,
    );
    let lines = vec![StreamLine::new(s.clone(), rgb(0xff7a3d))];
    let w = 600.0;
    let plot = framed(&lines, (0.0, (n - 1) as f64), w, (0.0, 1000.0), &[]);
    let points = &plot.series[0].points;
    assert!(points.len() <= 600, "{} points for {w} px", points.len());
    for (a, b) in s.buckets((0.0, (n - 1) as f64), (w / 2.0) as usize) {
        let Some(e) = s.scan(a, b) else { continue };
        for i in [e.min, e.max] {
            let (x, y) = s.get(i).expect("a sample");
            assert!(
                points.iter().any(|p| p.0 == x as f32 && p.1 == y),
                "bucket {a}..{b} keeps sample {i}"
            );
        }
    }
}

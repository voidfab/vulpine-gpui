use super::*;

#[test]
fn the_crosshair_snaps_to_the_nearest_sample() {
    let xs = [0.0, 10.0, 20.0, 30.0];
    assert_eq!(nearest(&xs, -5.0), Some(0));
    assert_eq!(nearest(&xs, 4.9), Some(0));
    assert_eq!(nearest(&xs, 5.0), Some(0), "a tie snaps left");
    assert_eq!(nearest(&xs, 5.1), Some(1));
    assert_eq!(nearest(&xs, 26.0), Some(3));
    assert_eq!(nearest(&xs, 99.0), Some(3));
    assert_eq!(nearest(&[], 3.0), None);
    assert_eq!(nearest(&xs, f32::NAN), None);
}

#[test]
fn a_brush_maps_to_the_data_range_under_it() {
    // A 200 px chart showing samples 100..300: 1 sample a px.
    assert!(near(
        brushed((100.0, 300.0), 200.0, 50.0, 150.0),
        (150.0, 250.0)
    ));
    assert_eq!(
        brushed((100.0, 300.0), 200.0, 150.0, 50.0),
        Some((150.0, 250.0)),
        "either way"
    );
    assert_eq!(
        brushed((100.0, 300.0), 200.0, -40.0, 400.0),
        Some((100.0, 300.0)),
        "clamped"
    );
    assert_eq!(brushed((100.0, 300.0), 200.0, 50.0, 52.0), None, "a click");
    assert_eq!(brushed((0.0, 1.0), 0.0, 0.0, 50.0), None);
}

fn near(view: Option<(f64, f64)>, want: (f64, f64)) -> bool {
    view.is_some_and(|(a, b)| (a - want.0).abs() < 1e-9 && (b - want.1).abs() < 1e-9)
}

#[test]
fn a_released_brush_becomes_the_window() {
    let mut i = Interact::default();
    let full = (0.0, 99.0);
    i.press(20.0);
    assert!(i.drag_to(60.0));
    assert_eq!(i.brush_px(), Some((20.0, 60.0)));
    assert!(i.release(full, 198.0, 4.0));
    assert!(near(i.view, (10.0, 30.0)), "{:?}", i.view);
    assert_eq!(i.brush, None);
    // A click is no brush and leaves the window.
    i.press(5.0);
    assert!(!i.release(full, 198.0, 4.0));
    assert!(near(i.view, (10.0, 30.0)), "{:?}", i.view);
    assert!(i.reset());
    assert!(!i.reset());
}

#[test]
fn the_wheel_zooms_around_the_pointer_inside_the_series() {
    let full = (0.0, 100.0);
    // In by one line at the middle: a tenth narrower, centred.
    let v = zoomed(full, full, -1.0, 0.5, 4.0);
    assert!(
        (v.0 - 5.0).abs() < 1e-9 && (v.1 - 95.0).abs() < 1e-9,
        "{v:?}"
    );
    // At the left edge the left end stays.
    let v = zoomed(full, full, -1.0, 0.0, 4.0);
    assert_eq!(v.0, 0.0);
    // Never narrower than the least span, never outside.
    let v = zoomed((40.0, 50.0), full, -100.0, 0.5, 4.0);
    assert!((v.1 - v.0 - 4.0).abs() < 1e-9, "{v:?}");
    let v = zoomed((40.0, 50.0), full, 100.0, 0.5, 4.0);
    assert_eq!(v, full);
    let mut i = Interact::default();
    assert!(i.wheel(full, -1.0, 0.5, 4.0));
    assert!(i.wheel(full, 5.0, 0.5, 4.0), "out to everything");
    assert_eq!(i.view, None, "everything is no window");
    assert!(
        !i.wheel(full, 5.0, 0.5, 4.0),
        "already everything: no frame"
    );
}

#[test]
fn a_repeated_hover_or_drag_reports_no_change() {
    let mut i = Interact::default();
    assert!(i.hover(Some(3)));
    // The pointer moves within the same sample's reach: nothing drawn changes, nothing is asked for.
    assert!(!i.hover(Some(3)));
    assert!(!i.hover(Some(3)));
    assert!(i.hover(None));
    assert!(!i.hover(None));
    // A drag that does not move draws nothing new.
    i.press(10.0);
    assert!(!i.drag_to(10.0));
    assert!(i.drag_to(30.0));
    assert!(!i.drag_to(30.0));
}

#[test]
fn the_tooltip_stays_inside_the_chart() {
    assert_eq!(
        tooltip_at((10.0, 10.0), (40.0, 18.0), (200.0, 100.0)),
        (20.0, 20.0)
    );
    // Near the right and bottom edges it flips.
    assert_eq!(
        tooltip_at((190.0, 95.0), (40.0, 18.0), (200.0, 100.0)),
        (140.0, 67.0)
    );
    // A chart shorter than the tooltip keeps it on the top edge.
    assert_eq!(
        tooltip_at((100.0, 15.0), (40.0, 18.0), (200.0, 30.0)).1,
        EDGE_INSET
    );
}

#[test]
fn a_window_shows_at_least_two_samples() {
    assert_eq!(shown((0.0, 99.0), 100), (0, 99));
    assert_eq!(shown((10.2, 30.7), 100), (10, 31));
    assert_eq!(shown((99.0, 99.0), 100), (98, 99));
    assert_eq!(shown((5.0, 5.0), 100), (5, 6));
    assert_eq!(shown((0.0, 0.0), 1), (0, 0));
    assert_eq!(shown((0.0, 10.0), 0), (0, 0));
}

#[test]
fn the_crosshair_draws_over_the_spark_at_the_hovered_sample() {
    let ink = InteractInk {
        crosshair: vulpine_gpui_components::theme::rgb(0xffffff),
        brush: vulpine_gpui_components::theme::rgb(0x333333),
        tooltip_ground: vulpine_gpui_components::theme::rgb(0x000000),
        tooltip_text: vulpine_gpui_components::theme::rgb(0xffffff),
    };
    let spark = Sparkline::new(
        vec![0.0, 10.0, 5.0],
        (0.0, 10.0),
        vulpine_gpui_components::theme::rgb(0xff7a3d),
    );
    let base = spark.shapes(PaintMode::Flat, 100.0, 20.0).len();
    let o = Overlay {
        spark: spark.clone(),
        hover: Some((1, 10.0)),
        brush: None,
        ink,
    };
    let shapes = o.shapes(PaintMode::Flat, 100.0, 20.0);
    assert_eq!(shapes.len(), base + 2);
    assert!(matches!(shapes[base], Figure::Line { ref points, .. } if points[0] == (50.0, 0.0)));
    assert!(matches!(shapes[base + 1], Figure::Dot { x, y, .. } if x == 50.0 && y == 0.0));
    let idle = Overlay {
        spark,
        hover: None,
        brush: None,
        ink,
    };
    assert_eq!(
        idle.shapes(PaintMode::Flat, 100.0, 20.0).len(),
        base,
        "at rest it draws the spark alone"
    );
}

#[test]
fn snap_reads_the_sample_under_the_pointer_without_a_list() {
    // 5 samples over 100 px: 25 px apart.
    assert_eq!(snap(0.0, 100.0, (0, 4), 5), Some(0));
    assert_eq!(snap(12.0, 100.0, (0, 4), 5), Some(0));
    assert_eq!(snap(13.0, 100.0, (0, 4), 5), Some(1));
    assert_eq!(snap(100.0, 100.0, (0, 4), 5), Some(4));
    assert_eq!(snap(-30.0, 100.0, (0, 4), 5), Some(0));
    // A zoomed window: samples 10..=20 over 100 px.
    assert_eq!(snap(50.0, 100.0, (10, 20), 30), Some(15));
    assert_eq!(snap(50.0, 100.0, (3, 3), 30), Some(3));
}

#[test]
fn an_empty_sparkline_has_nothing_to_snap_to() {
    assert_eq!(snap(50.0, 100.0, (0, 0), 0), None);
    assert_eq!(snap(f32::NAN, 100.0, (0, 4), 5), None);
    assert_eq!(snap(50.0, 0.0, (0, 4), 5), None);
    assert_eq!(shown((0.0, 0.0), 0), (0, 0));
}

#[test]
fn a_plain_wheel_scrolls_the_page_and_only_a_held_modifier_zooms() {
    let plain = Modifiers::default();
    assert_eq!(wheel_lines(1.0, &plain), None);
    let command = Modifiers {
        platform: true,
        ..Modifiers::default()
    };
    let control = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    assert_eq!(wheel_lines(1.0, &command), Some(-1.0), "up zooms in");
    assert_eq!(wheel_lines(-2.0, &control), Some(2.0));
    assert_eq!(wheel_lines(0.0, &command), None);
}

#[test]
fn the_window_stays_on_whole_samples() {
    let full = (0.0, 99.0);
    assert_eq!(whole((10.2, 30.7), full, 4.0), (10.0, 31.0));
    assert_eq!(
        whole((5.0, 5.0), full, 4.0),
        (3.0, 7.0),
        "never under the least span"
    );
    assert_eq!(whole((97.6, 99.0), full, 4.0), (95.0, 99.0), "kept inside");
    let mut i = Interact::default();
    for _ in 0..60 {
        i.wheel(full, -1.0, 0.3, 4.0);
        let (lo, hi) = i.window(full);
        assert_eq!((lo.fract(), hi.fract()), (0.0, 0.0), "{lo}..{hi}");
    }
    // Every line in moves at least a sample, down to the least span.
    assert_eq!(i.window(full).1 - i.window(full).0, 4.0);
    assert!(
        !i.wheel(full, -1.0, 0.3, 4.0),
        "at the least span nothing changes"
    );
}

#[test]
fn a_brush_after_a_zoom_maps_through_the_samples_drawn() {
    let full = (0.0, 99.0);
    let mut i = Interact {
        view: Some((10.0, 30.0)),
        ..Interact::default()
    };
    // 200 px drawing samples 10..=30: the left half is samples 10..=20.
    i.press(0.0);
    i.drag_to(100.0);
    assert!(i.release(full, 200.0, 4.0));
    assert_eq!(i.view, Some((10.0, 20.0)));
}

#[test]
fn a_brush_released_outside_ends_where_the_pointer_last_was_inside() {
    let full = (0.0, 99.0);
    let mut i = Interact::default();
    i.press(20.0);
    assert!(i.drag_to(60.0));
    // The pointer leaves the chart: no more drag_to; the button comes up outside.
    assert!(i.release(full, 198.0, 4.0));
    assert_eq!(i.brush, None, "the brush is never left drawn");
    assert!(near(i.view, (10.0, 30.0)), "{:?}", i.view);
}

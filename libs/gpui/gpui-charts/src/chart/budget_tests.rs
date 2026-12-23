use super::*;
use vulpine_gpui_components::a11y::read_back;
use vulpine_gpui_components::theme::rgb;

fn tones() -> Tones {
    Tones {
        track: rgb(0x222222),
        within: rgb(0x3fb47a),
        over: rgb(0xe54d4d),
        ceiling: rgb(0x888888),
        text: rgb(0xffffff),
        muted: rgb(0xaaaaaa),
    }
}

#[test]
fn crossing_sends_one_finite_ripple_only_above_budget() {
    let shapes = |tail, t| {
        let bar = LaneBar {
            lane: Allowance::new("leg", tail, 100.),
            span: 2.,
            tones: tones(),
        };
        Filling(bar, t).shapes(PaintMode::Flat, 320., 24.)
    };
    let fronts = |tail, t| {
        shapes(tail, t)
            .into_iter()
            .filter(|shape| matches!(shape,Figure::Rect {h, w, ..} if *h == 24. && *w == 2.))
            .count()
    };
    assert_eq!(fronts(150., 0.1), 0);
    assert!(fronts(150., 0.5) > 0);
    assert_eq!(fronts(150., 0.9), 0);
    assert_eq!(fronts(100., 0.5), 0);
    assert_eq!(fronts(0., 0.5), 0);
}

#[test]
fn ratio_is_the_slow_time_over_its_ceiling() {
    assert_eq!(Allowance::new("leg", 425.0, 850.0).ratio(), 0.5);
    assert_eq!(Allowance::new("leg", 1700.0, 850.0).ratio(), 2.0);
}

#[test]
fn red_starts_above_the_budget_as_the_contract_says() {
    // turn-budget.v1: a leg is over when its slow time is above its budget; at the budget is within.
    assert!(!Allowance::new("leg", 99.0, 100.0).over());
    assert!(
        !Allowance::new("leg", 100.0, 100.0).over(),
        "at the budget is within"
    );
    assert!(
        !Allowance::new("leg", 350.0, 350.0).over(),
        "no float ratio decides it"
    );
    assert!(Allowance::new("leg", 100.5, 100.0).over());
    assert!(Allowance::new("leg", 351.0, 350.0).over());
}

#[test]
fn a_zero_or_broken_ceiling_is_unbudgeted_never_red() {
    for ceiling in [0.0, -5.0, f32::NAN, f32::INFINITY] {
        let lane = Allowance::new("leg", 400.0, ceiling);
        assert!(!lane.budgeted(), "{ceiling}");
        assert_eq!(lane.ratio(), 0.0, "{ceiling}");
        assert!(!lane.over(), "{ceiling}");
    }
    assert_eq!(Allowance::new("leg", f32::NAN, 100.0).ratio(), 0.0);
    assert!(!Allowance::new("leg", f32::NAN, 100.0).over());
}

#[test]
fn the_axis_fits_the_furthest_lane_within_its_bounds() {
    assert_eq!(span(&[]), SPAN_LEAST);
    assert_eq!(span(&[Allowance::new("a", 50.0, 100.0)]), SPAN_LEAST);
    let s = span(&[Allowance::new("a", 150.0, 100.0)]);
    assert!((s - 1.62).abs() < 1e-4, "{s}");
    assert_eq!(span(&[Allowance::new("a", 900.0, 100.0)]), SPAN_MOST);
}

#[test]
fn every_lane_puts_its_ceiling_on_the_same_line() {
    let lanes = [
        Allowance::new("fast", 30.0, 50.0),
        Allowance::new("slow", 5000.0, 5500.0),
    ];
    let s = span(&lanes);
    let at: Vec<f32> = lanes
        .iter()
        .map(|lane| {
            let bar = LaneBar {
                lane: lane.clone(),
                span: s,
                tones: tones(),
            };
            bar.shapes(PaintMode::Flat, 300.0, 20.0)
                .into_iter()
                .find_map(|shape| match shape {
                    Figure::Line {
                        points,
                        dashed: true,
                        ..
                    } => Some(points[0].0),
                    _ => None,
                })
                .expect("a ceiling line")
        })
        .collect();
    assert_eq!(at[0], at[1]);
    assert_eq!(at[0], 300.0 / s);
}

fn bar_rects(bar: &LaneBar) -> Vec<(f32, f32, Rgba)> {
    bar.shapes(PaintMode::Flat, 400.0, 20.0)
        .into_iter()
        .skip(1)
        .filter_map(|shape| match shape {
            Figure::Rect { x, w, color, .. } => Some((x, w, color)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_bar_runs_from_the_typical_time_to_the_slow_one_red_only_above_the_budget() {
    let t = tones();
    let within = LaneBar {
        lane: Allowance::new("a", 80.0, 100.0).typical(40.0),
        span: 2.0,
        tones: t,
    };
    assert_eq!(bar_rects(&within), vec![(80.0, 80.0, t.within)]);
    let at_limit = LaneBar {
        lane: Allowance::new("a", 100.0, 100.0),
        span: 2.0,
        tones: t,
    };
    assert_eq!(bar_rects(&at_limit), vec![(0.0, 200.0, t.within)]);
    // Past the axis the bar stops at the edge.
    let far = LaneBar {
        lane: Allowance::new("a", 900.0, 100.0).typical(50.0),
        span: 2.0,
        tones: t,
    };
    assert_eq!(bar_rects(&far), vec![(100.0, 300.0, t.over)]);
    // A typical time equal to the slow one still draws 2 px where they are.
    let level = LaneBar {
        lane: Allowance::new("a", 50.0, 100.0).typical(50.0),
        span: 2.0,
        tones: t,
    };
    assert_eq!(bar_rects(&level), vec![(100.0, 2.0, t.within)]);
    // Both past the axis: 2 px at its right edge, red.
    let gone = LaneBar {
        lane: Allowance::new("a", 900.0, 100.0).typical(500.0),
        span: 2.0,
        tones: t,
    };
    assert_eq!(bar_rects(&gone), vec![(398.0, 2.0, t.over)]);
    // Not measured: the track and the ceiling, no bar.
    let unmeasured = LaneBar {
        lane: Allowance::new("a", f32::NAN, 100.0),
        span: 2.0,
        tones: t,
    };
    assert_eq!(bar_rects(&unmeasured), vec![]);
    // Unbudgeted: the track only, no ceiling.
    let none = LaneBar {
        lane: Allowance::new("a", 80.0, 0.0),
        span: 2.0,
        tones: t,
    };
    assert_eq!(none.shapes(PaintMode::Flat, 400.0, 20.0).len(), 1);
}

#[test]
fn a_lane_says_its_verdict_in_words() {
    assert_eq!(
        Allowance::new("leg", 3735.0, 1200.0).says(),
        "3.74 s against a 1.20 s budget, 311 %, over budget"
    );
    assert_eq!(
        Allowance::new("leg", 810.0, 850.0).says(),
        "810 ms against a 850 ms budget, 95 %, within budget"
    );
    assert_eq!(Allowance::new("leg", 12.0, 0.0).says(), "12 ms, no budget");
    assert_eq!(
        Allowance::new("leg", f32::NAN, 850.0).says(),
        "not measured"
    );
    assert_eq!(
        Allowance::new("leg", 850.0, 850.0).says(),
        "850 ms against a 850 ms budget, 100 %, within budget"
    );
}

#[test]
fn a_lane_is_plain_data_a_card_can_carry() {
    let lane = Allowance::new("Thinking", 2372.0, 5500.0).typical(1540.0);
    let json = serde_json::to_string(&lane).unwrap();
    assert_eq!(
        json,
        r#"{"label":"Thinking","tail_ms":2372.0,"ceiling_ms":5500.0,"typical_ms":1540.0}"#
    );
    assert_eq!(serde_json::from_str::<Allowance>(&json).unwrap(), lane);
    let bare: Allowance =
        serde_json::from_str(r#"{"label":"x","tail_ms":1,"ceiling_ms":2}"#).unwrap();
    assert_eq!(bare.typical_ms, None);
}

#[test]
fn each_rendered_lane_is_a_named_image_that_says_its_lane() {
    let lanes = vec![Allowance::new("Hearing you finish", 3735.0, 1200.0)];
    let row = render_lanes("budget", &lanes, &tones(), PaintMode::Flat)
        .into_iter()
        .next()
        .expect("a row");
    let _ = row;
    let node = read_back(chart(
        "budget-0",
        "Hearing you finish lane",
        lanes[0].says(),
        PaintMode::Flat,
        LaneBar {
            lane: lanes[0].clone(),
            span: span(&lanes),
            tones: tones(),
        },
    ))
    .expect("a node");
    assert_eq!(node.label(), Some("Hearing you finish lane"));
    assert_eq!(
        node.value(),
        Some("3.74 s against a 1.20 s budget, 311 %, over budget")
    );
}

#[test]
fn a_scaled_strip_grows_its_bars_with_its_rows_and_one_is_the_strip_itself() {
    // the kit's row: the bar is BAR_H, and never taller than a short box
    assert_eq!(bar_height(ROW_H), BAR_H);
    assert_eq!(bar_height(5.0), 5.0);
    assert_eq!(bar_height(BAR_H), BAR_H);
    // a row twice as tall carries a bar twice as tall
    assert_eq!(bar_height(ROW_H * 2.0), BAR_H * 2.0);
    assert_eq!(strip_scale(1.0), 1.0);
    assert_eq!(strip_scale(0.01), SCALES.0);
    assert_eq!(strip_scale(40.0), SCALES.1);
    assert_eq!(strip_scale(f32::NAN), 1.0);
    let lane = Allowance::new("leg", 425.0, 850.0);
    let bar = LaneBar {
        lane: lane.clone(),
        span: span(std::slice::from_ref(&lane)),
        tones: tones(),
    };
    let height = |h: f32| match bar.shapes(PaintMode::Flat, 200.0, h)[0] {
        Figure::Rect { h, .. } => h,
        _ => panic!("the track is a rect"),
    };
    assert_eq!(height(ROW_H), BAR_H);
    assert_eq!(height(ROW_H * 1.5), BAR_H * 1.5);
    let lanes = vec![lane];
    assert_eq!(
        render_lanes_sized("budget", &lanes, &tones(), PaintMode::Flat, 1.5).len(),
        render_lanes("budget", &lanes, &tones(), PaintMode::Flat).len()
    );
}

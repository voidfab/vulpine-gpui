//! The port is held to rough.js 4.6.4's own output (sketch-main's fixture, every op within 1e-6), and the short form is
//! a pure function of the shape and the seed.

use super::*;

fn reference() -> serde_json::Value {
    let s = include_str!("../tests/fixtures/rough/roughjs-4.6.4-reference.json");
    serde_json::from_str(s).unwrap()
}

fn compare(name: &str, sets: &[OpSet]) {
    let r = reference();
    let want = r[name].as_array().unwrap();
    assert_eq!(want.len(), sets.len(), "{name}: set count");
    for (w, s) in want.iter().zip(sets) {
        let kind = match s.kind {
            SetKind::Path => "path",
            SetKind::FillPath => "fillPath",
            SetKind::FillSketch => "fillSketch",
        };
        assert_eq!(w["type"], kind, "{name}");
        let ops = w["ops"].as_array().unwrap();
        assert_eq!(ops.len(), s.ops.len(), "{name}: op count ({kind})");
        for (i, (wo, so)) in ops.iter().zip(&s.ops).enumerate() {
            let wo = wo.as_array().unwrap();
            let nums: Vec<f64> = wo[1..].iter().map(|v| v.as_f64().unwrap()).collect();
            let (op, got): (&str, Vec<f64>) = match so {
                DrawOp::Move(p) => ("move", vec![p.x, p.y]),
                DrawOp::Line(p) => ("lineTo", vec![p.x, p.y]),
                DrawOp::Bez(a, b, p) => ("bcurveTo", vec![a.x, a.y, b.x, b.y, p.x, p.y]),
            };
            assert_eq!(wo[0], op, "{name} op {i}");
            for (a, b) in nums.iter().zip(&got) {
                assert!((a - b).abs() < 1e-6, "{name} op {i}: {nums:?} vs {got:?}");
            }
        }
    }
}

fn base(seed: i32) -> Opts {
    let mut o = Opts::new(seed);
    o.stroke_width = 2.0;
    o
}

#[test]
fn rng_matches_rough_js() {
    let r = Rng::new(7);
    // Math.imul(48271, 7) = 337897 → 337897 / 2^31
    assert!((r.next() - 337897.0 / 2147483648.0).abs() < 1e-15);
}

#[test]
fn matches_rough_js_reference_output() {
    let mut o = base(7);
    o.fill = true;
    o.hachure_gap = 8.0;
    o.fill_weight = 1.0;
    o.preserve_vertices = true;
    compare(
        "rect_hachure",
        &g_rectangle(Rect::new(10.0, 20.0, 120.0, 80.0), &o),
    );

    let mut o = base(3);
    o.fill = true;
    o.fill_style = FillStyle::Solid;
    compare(
        "rect_solid",
        &g_rectangle(Rect::new(0.0, 0.0, 50.0, 40.0), &o),
    );

    let mut o = base(42);
    o.fill = true;
    o.fill_style = FillStyle::CrossHatch;
    o.hachure_gap = 8.0;
    o.fill_weight = 1.0;
    o.curve_fitting = 1.0;
    compare("ellipse_cross", &g_ellipse(v2(60.0, 40.0), 120.0, 80.0, &o));

    let mut o = base(5);
    o.fill = true;
    o.fill_style = FillStyle::Solid;
    o.curve_fitting = 1.0;
    o.roughness = 2.0;
    compare("ellipse_solid", &g_ellipse(v2(30.0, 30.0), 60.0, 60.0, &o));

    let mut o = base(11);
    o.fill = true;
    o.fill_style = FillStyle::Zigzag;
    o.hachure_gap = 8.0;
    o.fill_weight = 1.0;
    let diamond = [
        v2(50.0, 0.0),
        v2(100.0, 50.0),
        v2(50.0, 100.0),
        v2(0.0, 50.0),
    ];
    compare("polygon_zigzag", &g_polygon(&diamond, &o));

    let o = base(9);
    let pts = [
        v2(0.0, 0.0),
        v2(40.0, 30.0),
        v2(80.0, -10.0),
        v2(120.0, 40.0),
    ];
    compare("curve", &g_curve(&pts, &o));

    let mut o = base(13);
    o.roughness = 2.0;
    compare("line", &g_line(v2(0.0, 0.0), v2(300.0, 120.0), &o));

    let mut o = base(21);
    o.disable_multi_stroke = true;
    o.stroke_width = 2.5;
    let pts = [v2(0.0, 0.0), v2(60.0, 10.0), v2(90.0, 70.0)];
    compare("linear_dashed", &g_linear_path(&pts, &o));

    let mut o = base(17);
    o.fill = true;
    o.hachure_gap = 8.0;
    o.fill_weight = 1.0;
    o.preserve_vertices = true;
    let p = Segs::new()
        .move_to(v2(10.0, 0.0))
        .line_to(v2(90.0, 0.0))
        .quad_to(v2(100.0, 0.0), v2(100.0, 10.0))
        .line_to(v2(100.0, 50.0))
        .quad_to(v2(100.0, 60.0), v2(90.0, 60.0))
        .line_to(v2(10.0, 60.0))
        .quad_to(v2(0.0, 60.0), v2(0.0, 50.0))
        .line_to(v2(0.0, 10.0))
        .quad_to(v2(0.0, 0.0), v2(10.0, 0.0));
    compare("path_rounded", &g_path(p.segs(), &o));

    let mut o = base(19);
    o.fill = true;
    o.fill_style = FillStyle::Solid;
    let p = Segs::new()
        .move_to(v2(0.0, 0.0))
        .line_to(v2(80.0, 0.0))
        .cubic_to(v2(100.0, 0.0), v2(100.0, 40.0), v2(80.0, 40.0))
        .line_to(v2(0.0, 40.0))
        .close();
    compare("path_solid", &g_path(p.segs(), &o));
}

#[test]
fn adjust_roughness_matches_excalidraw() {
    assert_eq!(adjust_roughness(1.0, 100.0, 100.0, false, false), 1.0);
    assert_eq!(adjust_roughness(2.0, 30.0, 8.0, false, false), 1.0);
    assert!((adjust_roughness(2.0, 8.0, 8.0, false, false) - 2.0 / 3.0).abs() < 1e-12);
    assert_eq!(adjust_roughness(2.0, 60.0, 2.0, false, true), 2.0);
}

#[test]
fn one_seed_draws_the_same_lines_every_time_and_another_seed_does_not() {
    let card = Rect::new(10.0, 10.0, 160.0, 96.0);
    let rough = Rough::new(7).filled(FillStyle::Hachure).gap(8.0);
    let a = rect(card, &rough);
    let b = rect(card, &rough);
    assert_eq!(a, b, "a held seed draws the same ops");
    let c = rect(card, &Rough { seed: 8, ..rough });
    assert_ne!(a, c, "another seed wobbles otherwise");
    assert_eq!(a.len(), 2, "the hatch, then the outline");
    assert_eq!(a[0].kind, SetKind::FillSketch);
    assert_eq!(a[1].kind, SetKind::Path);
}

#[test]
fn roughness_zero_draws_the_shape_itself() {
    let card = Rect::new(0.0, 0.0, 100.0, 50.0);
    let sets = rect(card, &Rough::new(3).roughness(0.0));
    let corners = [v2(0.0, 0.0), v2(100.0, 0.0), v2(100.0, 50.0), v2(0.0, 50.0)];
    for op in &sets[0].ops {
        let p = match *op {
            DrawOp::Move(p) | DrawOp::Line(p) | DrawOp::Bez(_, _, p) => p,
        };
        assert!(
            corners.iter().any(|c| c.dist(p) < 1e-9),
            "{p:?} is a corner at roughness 0"
        );
    }
}

#[test]
fn every_fill_style_fills_and_names_itself() {
    let diamond = [
        v2(50.0, 0.0),
        v2(100.0, 50.0),
        v2(50.0, 100.0),
        v2(0.0, 50.0),
    ];
    for style in FillStyle::ALL {
        assert_eq!(FillStyle::from_key(style.key()), Some(style));
        let set = fill(&[diamond.to_vec()], &Rough::new(5).filled(style).gap(10.0));
        assert!(!set.ops.is_empty(), "{style:?} draws");
        let want = if style == FillStyle::Solid {
            SetKind::FillPath
        } else {
            SetKind::FillSketch
        };
        assert_eq!(set.kind, want, "{style:?}");
    }
}

//! The bar of cells as numbers and shapes, without a window.

use super::*;
use vulpine_gpui_components::theme::rgb;

const W: f32 = 300.0;
const H: f32 = 48.0;

fn track() -> Rgba {
    rgb(0x15181c)
}

fn edge() -> Rgba {
    rgb(0xf4f6f2)
}

fn blue() -> Rgba {
    rgb(0x3d8bff)
}

fn green() -> Rgba {
    rgb(0x52d68a)
}

fn pink() -> Rgba {
    rgb(0xff4f9e)
}

/// Three parts of a whole of 20: 2, `b` and 5.
fn parts(b: f32) -> Vec<Portion> {
    vec![
        Portion::new("a", 2.0, blue()),
        Portion::new("b", b, green()),
        Portion::new("c", 5.0, pink()),
    ]
}

fn bar(b: f32) -> Shares {
    Shares::new(parts(b), 20.0, track(), edge())
}

#[test]
fn spark56_scan_has_a_bright_edge_only_in_motion() {
    let edges = |p| {
        bar(3.).reveal(p).shapes(PaintMode::Flat,W,H).iter().filter(|s|
        matches!(s,Figure::Line{points,..} if points.len()==2 && points[0].0==points[1].0)
    ).count()
    };
    assert!(edges(0.5) > 0);
    assert_eq!(edges(1.), 0);
}

fn same_hue(a: Rgba, b: Rgba) -> bool {
    (a.r - b.r).abs() < 1e-6 && (a.g - b.g).abs() < 1e-6 && (a.b - b.b).abs() < 1e-6
}

/// The whole-cell squares of `color`'s hue: (centre x, alpha).
fn cells_of(shapes: &[Figure], color: Rgba) -> Vec<(f32, f32)> {
    let side = PITCH - GAP;
    shapes
        .iter()
        .filter_map(|s| match s {
            Figure::Rect {
                x, w, h, color: c, ..
            } if (*w - side).abs() < 1e-4 && (*h - side).abs() < 1e-4 && same_hue(*c, color) => {
                Some((x + w / 2.0, c.a))
            }
            _ => None,
        })
        .collect()
}

/// Every corner a shape names.
fn corners(shape: &Figure) -> Vec<(f32, f32)> {
    match shape {
        Figure::Line { points, .. } | Figure::Area { points, .. } => points.clone(),
        Figure::Rect { x, y, w, h, .. } => vec![(*x, *y), (x + w, y + h)],
        Figure::Dot { x, y, r, .. } => vec![(x - r, y - r), (x + r, y + r)],
        Figure::Text { x, y, .. } => vec![(*x, *y)],
    }
}

#[test]
fn spans_are_each_parts_share_of_the_whole_in_order() {
    let at = |s: Vec<Band>| s.iter().map(|s| (s.x0, s.x1)).collect::<Vec<_>>();
    assert_eq!(
        at(spans(&parts(3.0), 20.0, 200.0)),
        vec![(0.0, 20.0), (20.0, 50.0), (50.0, 100.0)]
    );
    // No whole: the parts' sum is the whole.
    assert_eq!(
        at(spans(&parts(3.0), 0.0, 200.0)).last(),
        Some(&(100.0, 200.0))
    );
    // A part that is not a positive number takes no room.
    assert_eq!(
        at(spans(&parts(f32::NAN), 20.0, 200.0)),
        vec![(0.0, 20.0), (20.0, 20.0), (20.0, 70.0)]
    );
    // Parts past the whole stop at the right edge.
    assert_eq!(
        at(spans(&parts(3.0), 5.0, 200.0)).last(),
        Some(&(200.0, 200.0))
    );
    let shares = bar(3.0).shares();
    assert_eq!(shares[1], ("b".to_string(), 0.15));
}

#[test]
fn a_parts_cells_are_its_own_grain_and_hold_still() {
    let shapes = bar(3.0).shapes(PaintMode::Flat, W, H);
    assert_eq!(
        shapes,
        bar(3.0).shapes(PaintMode::Flat, W, H),
        "the same bar draws the same"
    );
    // a holds 0..30 px: four columns (centres 6, 12, 18, 24) of five rows.
    let a = cells_of(&shapes, blue());
    assert_eq!(a.len(), 20);
    assert!(a.iter().all(|(x, _)| (0.0..30.0).contains(x)));
    // Its grain: cells at more than two lights.
    let mut lights: Vec<i32> = a
        .iter()
        .map(|(_, alpha)| (alpha * 100.0).round() as i32)
        .collect();
    lights.sort_unstable();
    lights.dedup();
    assert!(lights.len() >= 3, "{lights:?}");
    // The whole past c (150 px on) is the empty grid, in the edge's ink at 5 %.
    let empty = cells_of(&shapes, edge());
    assert!(
        !empty.is_empty()
            && empty
                .iter()
                .all(|(x, alpha)| *x >= 150.0 && (alpha - 0.05).abs() < 1e-6)
    );
}

#[test]
fn the_scan_reveals_from_the_left_behind_a_bright_front() {
    // The parts end at 150 px; halfway the front is at 75.
    let half = bar(3.0).reveal(0.5);
    assert_eq!(half.front(W), Some(75.0));
    let shapes = half.shapes(PaintMode::Flat, W, H);
    for color in [blue(), green(), pink()] {
        assert!(
            cells_of(&shapes, color).iter().all(|(x, _)| *x <= 75.0),
            "a part's cell past the front"
        );
    }
    // The front: two bright columns (centres 66 and 72, in b) of five rows.
    let bright = cells_of(&shapes, mix(green(), edge(), 0.8));
    assert_eq!(bright.len(), FRONT_COLUMNS * 5);
    assert!(bright
        .iter()
        .all(|(x, alpha)| (63.0..=75.0).contains(x) && *alpha == 1.0));
    // Done: no front, no bright cell, and the bar is the bar at rest.
    let done = bar(3.0).reveal(1.0);
    assert_eq!(done.front(W), None);
    assert_eq!(
        done.shapes(PaintMode::Flat, W, H),
        bar(3.0).shapes(PaintMode::Flat, W, H)
    );
    assert!(cells_of(
        &done.shapes(PaintMode::Flat, W, H),
        mix(green(), edge(), 0.8)
    )
    .is_empty());
}

#[test]
fn focus_dims_every_other_part_and_keeps_the_focused_one() {
    let rest = bar(3.0).shapes(PaintMode::Flat, W, H);
    for (t, keeps) in [(1.0, DIM), (0.5, 1.0 - (1.0 - DIM) * 0.5)] {
        let focused = bar(3.0).focus("b", t).shapes(PaintMode::Flat, W, H);
        assert_eq!(
            cells_of(&focused, green()),
            cells_of(&rest, green()),
            "b keeps its light"
        );
        for color in [blue(), pink()] {
            let (was, now) = (cells_of(&rest, color), cells_of(&focused, color));
            assert_eq!(was.len(), now.len());
            for ((x0, a0), (x1, a1)) in was.iter().zip(&now) {
                assert_eq!(x0, x1);
                assert!(
                    (a1 - a0 * keeps).abs() < 1e-5,
                    "t {t}: {a1} is not {a0} x {keeps}"
                );
            }
        }
    }
}

#[test]
fn a_part_that_shrinks_burns_back_in_sparks_while_the_rest_slide() {
    // b was 6 of 20 (90 px) and is 1 (15 px): its edge falls back from 120 to 45, and c slides from 120 to 45.
    let shift = |t: f32| bar(1.0).from(parts(6.0), 20.0, t);
    let span = |s: &Shares, key: &str| s.spans(W).into_iter().find(|s| s.key == key).unwrap();
    assert_eq!(
        shift(0.0).spans(W),
        spans(&parts(6.0), 20.0, W),
        "at 0 it is the earlier reading"
    );
    assert!(shift(0.0).sparks(W, H).is_empty());
    let mid = shift(0.5);
    assert_eq!((span(&mid, "b").x1, span(&mid, "c").x0), (82.5, 82.5));
    let sparks = mid.sparks(W, H);
    assert!(!sparks.is_empty() && sparks.len() <= MAX_SPARKS);
    for s in &sparks {
        // Born on the edge's way back (45 to 120 px), drifted right at most its drift.
        assert!(
            s.x >= 45.0 - PITCH && s.x <= 120.0 + SPARK_DRIFT,
            "a spark at {} off the burning edge",
            s.x
        );
        assert!(s.alpha > 0.0 && s.alpha <= 1.0);
        assert!(
            same_hue(s.color, mix(green(), edge(), 0.55)),
            "a spark in b's light"
        );
    }
    // Sparks rise: some are above the bar's top row by now.
    let (top, _) = Shares::bar(H);
    assert!(
        sparks.iter().any(|s| s.y < top + INSET),
        "no spark has risen"
    );
    // At 1 it is this reading, pixel for pixel, with no spark.
    assert!(shift(1.0).sparks(W, H).is_empty());
    assert_eq!(
        shift(1.0).shapes(PaintMode::Flat, W, H),
        bar(1.0).shapes(PaintMode::Flat, W, H)
    );
    // A part that grew sheds nothing.
    assert!(bar(6.0).from(parts(1.0), 20.0, 0.5).sparks(W, H).is_empty());
}

#[test]
fn a_part_that_left_closes_on_its_left_edge_and_a_new_one_grows_from_its_own() {
    let now = vec![
        Portion::new("a", 2.0, blue()),
        Portion::new("c", 5.0, pink()),
        Portion::new("d", 4.0, green()),
    ];
    let mid = Shares::new(now.clone(), 20.0, track(), edge()).from(parts(3.0), 20.0, 0.5);
    let span = |key: &str| mid.spans(W).into_iter().find(|s| s.key == key).unwrap();
    // b held 30..75: halfway it is 30..52.5.
    assert_eq!((span("b").x0, span("b").x1), (30.0, 52.5));
    // d holds 105..165 at this reading: halfway it is 105..135.
    assert_eq!((span("d").x0, span("d").x1), (105.0, 135.0));
    assert!(!mid.sparks(W, H).is_empty(), "b burns as it goes");
    let done = Shares::new(now, 20.0, track(), edge()).from(parts(3.0), 20.0, 1.0);
    assert!(done.spans(W).iter().all(|s| s.key != "b"));
}

#[test]
fn a_small_change_between_readings_slides_without_sparks() {
    // b was 3 of 20 (45 px) and is 2.6 (39 px): 6 px lost, under the spark floor, so it only slides back.
    let small = bar(2.6).from(parts(3.0), 20.0, 0.5);
    const { assert!(SPARK_FROM > 6.0) };
    assert!(small.sparks(W, H).is_empty(), "a small change sparked");
    // A loss at the floor sheds.
    let lost = SPARK_FROM / W * 20.0;
    assert!(!bar(3.0 - lost)
        .from(parts(3.0), 20.0, 0.5)
        .sparks(W, H)
        .is_empty());
}

#[test]
fn an_earlier_reading_is_laid_out_on_its_own_whole() {
    // b was 3 of 10 (90 px wide after a's 60) and is 3 of 20 (45 px after a's 30): at 0 the bar is the earlier reading
    // on its own whole, halfway it is between the two.
    let shift = |t: f32| bar(3.0).from(parts(3.0), 10.0, t);
    assert_eq!(shift(0.0).spans(W), spans(&parts(3.0), 10.0, W));
    let b = shift(0.5)
        .spans(W)
        .into_iter()
        .find(|s| s.key == "b")
        .unwrap();
    assert_eq!((b.x0, b.x1), (45.0, 112.5));
    assert!(
        !shift(0.5).sparks(W, H).is_empty(),
        "b lost 45 px and burns"
    );
}

#[test]
fn sparks_never_pass_their_ceiling() {
    let (w, h) = (1200.0, 120.0);
    let gone = |t: f32| {
        Shares::new(Vec::new(), 1000.0, track(), edge())
            .from(vec![Portion::new("all", 1000.0, blue())], 1000.0, t)
            .sparks(w, h)
            .len()
    };
    let most = (1..100).map(|i| gone(i as f32 / 100.0)).max().unwrap();
    assert!(most <= MAX_SPARKS, "{most}");
    assert!(
        most > MAX_SPARKS / 2,
        "a whole bar burning sheds a crowd: {most}"
    );
}

#[test]
fn every_look_paints_inside_its_box_and_ascii_in_glyphs() {
    let busy = bar(1.0)
        .reveal(0.6)
        .focus("a", 0.5)
        .from(parts(6.0), 20.0, 0.5);
    for look in PaintMode::ALL {
        for chart in [bar(3.0), busy.clone()] {
            let shapes = chart.shapes(look, W, H);
            assert!(!shapes.is_empty(), "{look:?} paints nothing");
            for shape in &shapes {
                for (x, y) in corners(shape) {
                    assert!(
                        (-0.01..=W + 0.01).contains(&x) && (-0.01..=H + 0.01).contains(&y),
                        "{look:?}: ({x}, {y}) outside the box: {shape:?}"
                    );
                }
            }
            let text = shapes.iter().any(|s| matches!(s, Figure::Text { .. }));
            assert_eq!(
                text,
                look == PaintMode::Ascii,
                "{look:?}: text only in ASCII"
            );
            assert!(chart.shapes(look, 0.0, H).is_empty());
        }
    }
}

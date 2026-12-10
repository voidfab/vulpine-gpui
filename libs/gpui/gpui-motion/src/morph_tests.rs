//! The morph's first test: `at(0)` and `at(1)` are the two shapes cubic for cubic, and a form at rest asks for no
//! frame.

use super::*;

/// Every point of `a` (sampled) lies on `b`'s outline (a fine polyline of it), within `tol`.
fn traces(a: &[Cubic], b: &[Cubic], tol: f32) -> bool {
    let line: Vec<Point> = b
        .iter()
        .flat_map(|c| (0..=64).map(move |i| c.point(i as f32 / 64.0)))
        .collect();
    let near = |p: Point| line.windows(2).any(|w| to_segment(p, w[0], w[1]) < tol);
    a.iter()
        .all(|c| (0..=16).all(|i| near(c.point(i as f32 / 16.0))))
}

/// How far `p` is from the segment `a`–`b`.
fn to_segment(p: Point, a: Point, b: Point) -> f32 {
    let (abx, aby, apx, apy) = (b.x - a.x, b.y - a.y, p.x - a.x, p.y - a.y);
    let l2 = abx * abx + aby * aby;
    let t = if l2 > 0.0 {
        ((apx * abx + apy * aby) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (apx - t * abx).hypot(apy - t * aby)
}

fn closed(cubics: &[Cubic]) -> bool {
    !cubics.is_empty()
        && cubics
            .iter()
            .zip(cubics.iter().cycle().skip(1))
            .all(|(a, b)| a.p1.distance(b.p0) < 1e-4)
}

#[test]
fn a_morph_starts_and_ends_on_its_shapes_cubic_for_cubic() {
    let all = shapes::all();
    for i in 0..all.len() {
        let (a, b) = (&all[i], &all[(i + 1) % all.len()]);
        let morph = Morph::new(a, b);
        assert_eq!(
            morph.at(0.0),
            morph.start(),
            "shape {i}: t = 0 is the first shape"
        );
        assert_eq!(
            morph.at(1.0),
            morph.end(),
            "shape {i}: t = 1 is the second shape"
        );
        assert_eq!(morph.start().len(), morph.end().len());
        assert!(morph.start().len() >= a.cubics().len().max(b.cubics().len()));
        // The cut outlines trace the shapes themselves, and stay closed.
        assert!(
            traces(morph.start(), a.cubics(), 2e-3),
            "shape {i}: the cut start is shape {i}"
        );
        assert!(
            traces(morph.end(), b.cubics(), 2e-3),
            "shape {i}: the cut end is the next shape"
        );
        assert!(closed(morph.start()) && closed(morph.end()) && closed(&morph.at(0.37)));
    }
}

#[test]
fn a_shape_morphed_into_itself_is_its_own_cubics() {
    for shape in shapes::all() {
        let morph = Morph::new(&shape, &shape);
        assert_eq!(morph.at(0.0), shape.cubics());
        assert_eq!(morph.at(0.5), shape.cubics());
        assert_eq!(morph.at(1.0), shape.cubics());
    }
}

#[test]
fn t_outside_the_span_is_held_to_its_ends() {
    let morph = Morph::new(&shapes::pentagon(), &shapes::oval());
    assert_eq!(morph.at(-1.0), morph.at(0.0));
    assert_eq!(morph.at(2.0), morph.at(1.0));
}

#[test]
fn every_shape_is_closed_clockwise_in_the_unit_box_and_starts_on_the_right() {
    for (i, shape) in shapes::all().iter().enumerate() {
        let c = shape.cubics();
        assert!(closed(c), "shape {i} is closed");
        for cubic in c {
            for p in [cubic.p0, cubic.p1] {
                assert!(
                    (-1e-4..=1.0001).contains(&p.x) && (-1e-4..=1.0001).contains(&p.y),
                    "shape {i}: {p:?}"
                );
            }
        }
        // Clockwise on screen (y down): the shoelace area of the anchors is positive.
        let area: f32 = c
            .iter()
            .map(|k| k.p0.x * k.p1.y - k.p1.x * k.p0.y)
            .sum::<f32>()
            / 2.0;
        assert!(
            area > 0.05,
            "shape {i} winds clockwise with some area: {area}"
        );
        let start = c[0].p0;
        let angle = (start.y - CENTRE.y).atan2(start.x - CENTRE.x).abs();
        assert!(angle < 0.75, "shape {i} starts near the right: {angle}");
    }
}

#[test]
fn a_rounded_corner_is_held_to_half_its_shorter_edge() {
    let square = [
        Point::new(0.0, 0.0),
        Point::new(1.0, 0.0),
        Point::new(1.0, 1.0),
        Point::new(0.0, 1.0),
    ];
    // A radius larger than the room: every corner meets its neighbour at the middle of the edge, a circle.
    let round = Shape::rounded_polygon(&square, 5.0);
    assert_eq!(round.cubics().len(), 4, "four arcs, no straight edge left");
    for c in round.cubics() {
        let mid = c.point(0.5);
        assert!(
            (mid.distance(CENTRE) - 0.5).abs() < 2e-3,
            "an arc on the circle: {mid:?}"
        );
    }
    // No rounding: four straight edges.
    assert_eq!(Shape::rounded_polygon(&square, 0.0).cubics().len(), 4);
    assert!((Shape::rounded_polygon(&square, 0.0).length() - 4.0).abs() < 1e-3);
}

#[test]
fn a_split_traces_the_same_curve() {
    let c = Cubic::new(
        Point::new(0.0, 0.0),
        Point::new(0.2, 0.9),
        Point::new(0.8, -0.4),
        Point::new(1.0, 0.3),
    );
    let (a, b) = c.split(0.3);
    assert!(a.p1.distance(c.point(0.3)) < 1e-5);
    assert!((a.length() + b.length() - c.length()).abs() < 2e-3);
    let at = c.t_at_share(0.5);
    let (head, _) = c.split(at);
    assert!((head.length() / c.length() - 0.5).abs() < 0.02);
}

#[test]
fn the_thinking_form_rests_at_rest_and_under_reduce_motion() {
    assert!(
        !Thinking::wants_frame(false, false),
        "not thinking: no frame"
    );
    assert!(!Thinking::wants_frame(false, true));
    assert!(
        !Thinking::wants_frame(true, true),
        "Reduce Motion: no frame"
    );
    assert!(Thinking::wants_frame(true, false), "thinking: frames");
    let form = Thinking::new();
    assert_eq!(form.len(), 7);
    let still = form.at(0.0, false);
    for t in [0.1, 0.9, 3.3, 100.0] {
        assert_eq!(
            form.at(t, true),
            still,
            "Reduce Motion holds the first shape at {t}"
        );
    }
    let first = Morph::new(&shapes::soft_burst(), &shapes::cookie9());
    assert_eq!(
        still,
        (first.start().to_vec(), 0.0),
        "at rest: the first shape, unturned"
    );
}

#[test]
fn the_thinking_form_lands_on_each_shape_on_the_step() {
    let form = Thinking::new();
    let all = shapes::all();
    for (k, shape) in all.iter().enumerate() {
        let (outline, _) = form.at(k as f32 * STEP + 1e-4, false);
        assert!(
            traces(&outline, shape.cubics(), 4e-3),
            "step {k} shows shape {k}"
        );
        let (mid, _) = form.at((k as f32 + 0.5) * STEP, false);
        assert!(
            !traces(&mid, shape.cubics(), 4e-3),
            "between steps it is between shapes"
        );
    }
    // The ring wraps: seven steps on is the first shape again.
    let (again, _) = form.at(7.0 * STEP + 1e-4, false);
    assert!(traces(&again, all[0].cubics(), 4e-3));
}

#[test]
fn the_wavy_line_waves_between_its_ends_and_the_bar_sweeps() {
    let line = wavy(200.0, 0.25, 0.75, 3.0, 40.0, 0.0, 2.0);
    assert!((line[0].x - 50.0).abs() < 1e-4 && (line.last().unwrap().x - 150.0).abs() < 1e-4);
    assert!(line.iter().all(|p| p.y.abs() <= 3.0 + 1e-4));
    assert!(
        line.iter().any(|p| p.y > 2.9) && line.iter().any(|p| p.y < -2.9),
        "a full wave fits"
    );
    assert!(
        wavy(200.0, 0.6, 0.4, 3.0, 40.0, 0.0, 2.0).is_empty(),
        "an empty span draws nothing"
    );
    let bar = Indeterminate::default();
    let (a, b) = bar.segment(0.0, false);
    assert!(a <= b);
    let (m0, m1) = bar.segment(bar.period * 0.5, false);
    assert!(
        m1 - m0 > 0.3,
        "the segment stretches across the middle: {m0}..{m1}"
    );
    assert_eq!(
        bar.segment(12.3, true),
        (0.3, 0.7),
        "Reduce Motion: a still segment"
    );
    assert_eq!(Indeterminate::phase(4.2, true), 0.0);
}

#[test]
fn a_host_outline_with_a_sliver_cubic_still_morphs_closed_cubic_for_cubic() {
    // A cubic far shorter than EPS of the outline merges two cuts; the counts must still match.
    let square = Shape::rounded_polygon(
        &[
            Point::new(0.1, 0.1),
            Point::new(0.9, 0.1),
            Point::new(0.9, 0.9),
            Point::new(0.1, 0.9),
        ],
        0.0,
    );
    let mut cubics = square.cubics().to_vec();
    let (a, b) = cubics[0].split(1e-6);
    cubics[0] = a;
    cubics.insert(1, b);
    let host = Shape::from_cubics(cubics);
    for (from, to) in [(&host, &shapes::pentagon()), (&shapes::oval(), &host)] {
        let morph = Morph::new(from, to);
        assert_eq!(morph.start().len(), morph.end().len());
        assert!(closed(&morph.at(0.5)), "closed mid-morph");
        assert!(traces(morph.start(), from.cubics(), 2e-3));
        assert!(traces(morph.end(), to.cubics(), 2e-3));
    }
    let empty = Shape::from_cubics(Vec::new());
    let still = Morph::new(&empty, &shapes::pill());
    assert_eq!(
        still.at(0.0),
        still.at(1.0),
        "an empty outline takes the other's: no motion"
    );
}

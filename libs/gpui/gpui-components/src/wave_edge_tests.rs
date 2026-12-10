//! The edge's geometry, without a window: the outline hugs its shape, the edge is the exact shape at rest, a voice
//! pushes it out within its depth and it settles back to the exact shape.

use super::*;
use vulpine_gpui_motion::ripple::Voice;

const FRAME: f32 = 1. / 60.;

fn bounds() -> Bounds<Pixels> {
    Bounds {
        origin: point(px(10.), px(20.)),
        size: size(px(200.), px(80.)),
    }
}

fn rest_outline(bounds: Bounds<Pixels>, shape: Perimeter) -> Vec<Point<Pixels>> {
    outline(bounds, shape, 96, SAMPLE_SPACING)
        .into_iter()
        .map(|(at, _, _)| point(px(at.x), px(at.y)))
        .collect()
}

#[test]
fn the_outline_hugs_the_rounded_box_and_walks_the_ring_once() {
    let r = 24.;
    let points = outline(bounds(), Perimeter::Rounded(r), 96, SAMPLE_SPACING);
    let (first, _, node) = points[0];
    assert_eq!((first.x, first.y, node), (10. + r, 20., 0.));
    for (at, normal, node) in &points {
        assert!((normal.x.hypot(normal.y) - 1.).abs() < 1e-4);
        let nearest = point(at.x.clamp(10. + r, 210. - r), at.y.clamp(20. + r, 100. - r));
        let from_centre = (at.x - nearest.x).hypot(at.y - nearest.y);
        assert!((from_centre - r).abs() < 1e-2, "{at:?} off the box");
        assert!((0. ..96.).contains(node));
    }
    assert!(points.windows(2).all(|w| w[0].2 < w[1].2));
    // Samples about 1.5 px apart all the way round, the closing gap too.
    let gap = |a: &Point<f32>, b: &Point<f32>| (a.x - b.x).hypot(a.y - b.y);
    for w in points.windows(2) {
        assert!(gap(&w[0].0, &w[1].0) < 2. * SAMPLE_SPACING, "{:?}", w);
    }
    assert!(gap(&points[0].0, &points[points.len() - 1].0) < 2. * SAMPLE_SPACING);
}

#[test]
fn the_circle_is_the_largest_one_centred_in_the_bounds() {
    let points = outline(bounds(), Perimeter::Circle, 64, SAMPLE_SPACING);
    let centre = (110., 60.);
    for (at, normal, _) in &points {
        let d = (at.x - centre.0).hypot(at.y - centre.1);
        assert!((d - 40.).abs() < 1e-2, "{at:?}");
        // The normal points out from the centre.
        assert!(((at.x - centre.0) / d - normal.x).abs() < 1e-3);
    }
    let top = points[0].0;
    assert!(
        (top.x - 110.).abs() < 1e-3 && (top.y - 20.).abs() < 1e-3,
        "starts at the top: {top:?}"
    );
}

/// Talking: syllables at 4.5 Hz.
#[allow(clippy::cast_precision_loss)]
fn talk(frame: usize) -> f32 {
    let t = frame as f32 * FRAME;
    (TAU * 4.5 * t).sin().max(0.) * (0.5 + 0.5 * (1.3 * t).sin()).max(0.3)
}

#[test]
fn speech_ripples_the_edge_within_its_depth_then_settles_to_the_exact_shape() {
    for shape in [Perimeter::Rounded(24.), Perimeter::Pill, Perimeter::Circle] {
        assert_eq!(
            wave_outline(bounds(), shape, &Edge::rest()),
            rest_outline(bounds(), shape)
        );
        let mut voice = Voice::new(96, 4);
        let (mut speaking, mut furthest) = (0_f32, 0_f32);
        for frame in 0..120 {
            voice.advance(FRAME, Some(if frame % 40 > 30 { 1. } else { talk(frame) }));
            let edge = Edge::of(voice.ring(), Depth::EARWIG);
            speaking = speaking.max(edge.reach());
            let rest = rest_outline(bounds(), shape);
            for (p, q) in wave_outline(bounds(), shape, &edge).iter().zip(&rest) {
                let d = (f32::from(p.x) - f32::from(q.x)).hypot(f32::from(p.y) - f32::from(q.y));
                furthest = furthest.max(d);
            }
        }
        assert!(
            speaking > 2.,
            "{shape:?}: speech moves the edge: {speaking}"
        );
        assert!(
            furthest <= Depth::EARWIG.depth + 1e-3,
            "{shape:?}: within its depth: {furthest}"
        );
        let settled = (0..240)
            .position(|_| {
                voice.advance(FRAME, None);
                Edge::of(voice.ring(), Depth::EARWIG).at_rest()
            })
            .expect("settles");
        assert!(settled <= 150, "{shape:?}: settles after {settled} frames");
        let edge = Edge::of(voice.ring(), Depth::EARWIG);
        assert_eq!(
            wave_outline(bounds(), shape, &edge),
            rest_outline(bounds(), shape)
        );
    }
}

#[test]
fn troughs_dip_less_than_crests_rise_and_the_curve_meets_every_node() {
    let mut voice = Voice::new(48, 2);
    for frame in 0..20 {
        voice.advance(FRAME, Some(talk(frame + 3)));
    }
    let edge = Edge::of(voice.ring(), Depth::EARWIG);
    assert!(edge
        .offsets
        .iter()
        .all(|&o| o >= -Depth::EARWIG.depth * Depth::EARWIG.trough - 1e-4));
    #[allow(clippy::cast_precision_loss)]
    for (i, o) in edge.offsets.iter().enumerate() {
        assert!((edge.offset(i as f32) - o).abs() < 1e-4, "node {i}");
    }
    assert_eq!(edge.offset(f32::NAN), 0.);
    assert_eq!(Edge::rest().offset(3.5), 0.);
    let half = edge.scaled(0.5);
    assert!((half.reach() - edge.reach() / 2.).abs() < 1e-5);
}

#[test]
fn degenerate_bounds_draw_nothing_rather_than_panic() {
    let empty = Bounds {
        origin: point(px(0.), px(0.)),
        size: size(px(0.), px(0.)),
    };
    assert!(outline(empty, Perimeter::Circle, 96, SAMPLE_SPACING).is_empty());
    let line = Bounds {
        origin: point(px(0.), px(0.)),
        size: size(px(40.), px(0.)),
    };
    assert!(outline(line, Perimeter::Pill, 96, f32::NAN).len() >= 4);
}

/// The rim at rest is the quad's border, drawn inside the bounds, so its middle runs half its width in from the shape;
/// while the water moves it is a stroke centred on the rippled outline. The stroke rides that same middle line, or the
/// rim jumps out by half its width (1 px for the Halo's 2 px rim) every time the voice starts and again when it
/// settles.
#[test]
fn the_rippling_rim_rides_the_resting_borders_middle_line() {
    let width = 2.;
    // A ring that is not at rest yet whose nodes all sit at zero: the first frame of a kick.
    let still_water = Edge {
        offsets: vec![0.; 64],
        reach: 1.,
        inward: 0.,
    };
    assert!(!still_water.at_rest());
    let centre = (110., 60.);
    for p in rim_outline(bounds(), Perimeter::Circle, &still_water, width) {
        let d = (f32::from(p.x) - centre.0).hypot(f32::from(p.y) - centre.1);
        assert!(
            (d - (40. - width / 2.)).abs() < 1e-2,
            "the rim's middle is {d} from the centre, the border's is {}",
            40. - width / 2.
        );
    }
    // The rounded box's too: half the width in from every side.
    let r = 24.;
    for p in rim_outline(bounds(), Perimeter::Rounded(r), &still_water, width) {
        let (x, y) = (f32::from(p.x), f32::from(p.y));
        let nearest = (x.clamp(10. + r, 210. - r), y.clamp(20. + r, 100. - r));
        let from_corner = (x - nearest.0).hypot(y - nearest.1);
        assert!((from_corner - (r - width / 2.)).abs() < 1e-2, "({x}, {y})");
    }
    // A zero or broken width strokes the outline itself.
    assert_eq!(
        rim_outline(bounds(), Perimeter::Circle, &still_water, f32::NAN),
        wave_outline(bounds(), Perimeter::Circle, &still_water)
    );
}

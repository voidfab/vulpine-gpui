//! Throw-to-glide, after ginga's Coast (MIT OR Apache-2.0): a value let go with a speed slows by the same share every
//! instant and rests `velocity x time constant` on; to stop on a snap point or inside a limit it hands over to a spring
//! that keeps its speed, so the release never jolts.

use vulpine_gpui_motion::coast::{Coast, CoastError, Throw};
use vulpine_gpui_motion::trace::Trace;
use vulpine_gpui_motion::SpringConfig;

#[test]
fn a_value_let_go_rests_a_time_constant_of_its_speed_on() {
    assert_eq!(Coast::QUICK.rest(0.0, 1_000.0), 100.0);
    assert_eq!(Coast::SLOW.rest(0.0, 1_000.0), 500.0);
    assert_eq!(Coast::new(0.25).unwrap().rest(10.0, -100.0), -15.0);
    assert_eq!(Coast::new(0.0).unwrap_err(), CoastError::Zero);
    assert!(Coast::new(f64::NAN).is_err());
}

#[test]
fn a_glide_slows_by_the_same_share_each_instant_and_settles_where_rest_says() {
    let card = Coast::QUICK.release(0.0, 1_000.0, 0.0);
    assert_eq!(card.position(0.0), 0.0);
    assert!((card.velocity(0.0) - 1_000.0).abs() < 1e-9);
    let e = std::f64::consts::E;
    assert!((card.position(0.1) - 100.0 * (1.0 - 1.0 / e)).abs() < 1e-9);
    assert!((card.velocity(0.1) - 1_000.0 / e).abs() < 1e-9);
    assert_eq!(card.target(), 100.0);
    let at = card.settles_at();
    assert!(card.is_settled(at) && !card.is_settled(at - 0.01));
    assert_eq!(card.position(at), 100.0, "it lands exactly on its rest");
}

#[test]
fn a_glide_shows_in_a_trace() {
    let card = Coast::QUICK.release(0.0, 1_000.0, 0.0);
    assert_eq!(
        Trace::of(&card, 0.0, 0.2).to_string(),
        "\
ms           value
0            0.000
200         86.466
400         98.168
600         99.752
800         99.966
1000       100.000  settled
"
    );
}

#[test]
fn a_throw_toward_a_snap_point_springs_onto_the_nearest_keeping_its_speed() {
    let points = [0.0, 80.0, 200.0];
    let card = Coast::QUICK.release_to_nearest(0.0, 1_000.0, &points, 0.0);
    assert!(matches!(card, Throw::Snap(_)));
    assert_eq!(card.target(), 80.0);
    assert!(
        (card.velocity(0.0) - 1_000.0).abs() < 1e-6,
        "no jolt at release"
    );
    assert_eq!(card.position(card.settles_at()), 80.0);
    // Thrown harder, it reaches the next one.
    assert_eq!(
        Coast::QUICK
            .release_to_nearest(0.0, 1_600.0, &points, 0.0)
            .target(),
        200.0
    );
    // No points: it glides free.
    let free = Coast::QUICK.release_to_nearest(0.0, 1_000.0, &[], 0.0);
    assert!(matches!(free, Throw::Glide(_)));
    assert_eq!(free.target(), 100.0);
}

#[test]
fn a_throw_past_a_limit_springs_back_to_it_and_inside_its_limits_glides() {
    let knob = Coast::QUICK.release_within(0.0, 3_000.0, 0.0, 50.0, 0.0);
    assert_eq!(knob.target(), 50.0);
    assert!((knob.velocity(0.0) - 3_000.0).abs() < 1e-6);
    let farthest = (0..1_000)
        .map(|f| knob.position(f as f64 / 1_000.0))
        .fold(f64::MIN, f64::max);
    assert!(
        farthest > 50.0,
        "thrown hard it passes the limit: {farthest}"
    );
    let inside = Coast::QUICK.release_within(0.0, 300.0, 50.0, 0.0, 0.0);
    assert!(matches!(inside, Throw::Glide(_)), "limits in either order");
    assert_eq!(inside.target(), 30.0);
}

#[test]
fn a_speed_that_is_not_finite_is_no_speed() {
    for speed in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        let card = Coast::QUICK.release(5.0, speed, 0.0);
        assert_eq!(card.position(0.0), 5.0);
        assert!(card.is_settled(0.0));
    }
}

#[test]
fn its_own_spring_takes_a_value_back_from_a_limit() {
    let farthest = |coast: Coast| {
        let knob = coast.release_within(0.0, 3_000.0, 0.0, 50.0, 0.0);
        (0..1_000)
            .map(|f| knob.position(f as f64 / 1_000.0))
            .fold(f64::MIN, f64::max)
    };
    let bouncy = Coast::QUICK.spring(SpringConfig::WOBBLY);
    assert!(farthest(bouncy) > farthest(Coast::QUICK));
}

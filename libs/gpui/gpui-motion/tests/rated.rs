//! A value a puppeteer sent with a rate is extrapolated between its decisions, value + rate × (now − at), held inside
//! its bounds and for at most its horizon, so a 2 to 5 Hz decision drives every frame and the host stops asking for
//! frames once the value can no longer move.

use vulpine_gpui_motion::Rated;

const EPS: f64 = 1e-9;

#[test]
fn a_value_with_a_rate_extrapolates_from_its_decision_time() {
    // 0.2 at t = 10 s, rising 0.5 a second.
    let rated = Rated::new(0.2, 0.5, 10.0).bounded(0.0, 1.0).horizon(1.0);
    assert!((rated.value(10.0) - 0.2).abs() < EPS);
    assert!(
        (rated.value(10.4) - 0.4).abs() < EPS,
        "{}",
        rated.value(10.4)
    );
    assert!(rated.moving(10.4));
    // Before its decision the value is the decision's (a skewed clock never runs it backwards).
    assert!((rated.value(9.0) - 0.2).abs() < EPS);
    // The horizon holds it: one second on, it stays where it reached.
    assert!((rated.value(11.0) - 0.7).abs() < EPS);
    assert!((rated.value(30.0) - 0.7).abs() < EPS);
    assert!(!rated.moving(11.0));
    assert!((rated.settles_at() - 11.0).abs() < EPS);
}

#[test]
fn a_bound_stops_it_before_the_horizon() {
    let rated = Rated::new(0.9, 0.5, 0.0).bounded(0.0, 1.0).horizon(1.0);
    assert!((rated.value(0.1) - 0.95).abs() < EPS);
    assert!((rated.value(0.5) - 1.0).abs() < EPS);
    assert!((rated.value(0.9) - 1.0).abs() < EPS);
    assert!(
        (rated.settles_at() - 0.2).abs() < EPS,
        "{}",
        rated.settles_at()
    );
    assert!(!rated.moving(0.2));

    let falling = Rated::new(-0.5, -2.0, 0.0).bounded(-1.0, 1.0).horizon(1.0);
    assert!((falling.value(1.0) + 1.0).abs() < EPS);
    assert!((falling.settles_at() - 0.25).abs() < EPS);
}

#[test]
fn no_rate_is_a_held_value_that_never_asks_for_a_frame() {
    let held = Rated::new(0.6, 0.0, 3.0).bounded(0.0, 1.0);
    assert!((held.value(100.0) - 0.6).abs() < EPS);
    assert!(!held.moving(3.0));
    assert!((held.settles_at() - 3.0).abs() < EPS);
    // A value outside its bounds is brought in at once.
    let outside = Rated::new(1.4, 0.0, 0.0).bounded(0.0, 1.0);
    assert!((outside.value(0.0) - 1.0).abs() < EPS);
    // A rate that is not a number is no rate.
    let broken = Rated::new(0.5, f64::NAN, 0.0)
        .bounded(0.0, 1.0)
        .horizon(1.0);
    assert!((broken.value(0.5) - 0.5).abs() < EPS);
    assert!(!broken.moving(0.0));
}

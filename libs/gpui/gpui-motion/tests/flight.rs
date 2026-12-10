//! Shared-element flights, after fibo's sidebar flight (MIT): a card flies from the seat it was drawn in to the seat it
//! will be drawn in, its chrome showing only in the air, then the place it lands glows once.

use vulpine_gpui_motion::flight::{Flight, Rect};

const FROM: Rect = Rect::new(30.0, 200.0, 120.0, 40.0);
const TO: Rect = Rect::new(60.0, 700.0, 240.0, 80.0);

#[test]
fn two_rects_and_a_time_give_the_rect_the_chrome_and_the_glow() {
    let f = Flight::new(FROM, TO, 0.0);
    // It starts exactly on the seat it left and lands exactly on the new one.
    assert_eq!(f.at(0.0), FROM);
    assert_eq!(f.at(f.fly_secs()), TO);
    // Halfway (eased in and out) it is halfway.
    let mid = f.at(f.fly_secs() / 2.0);
    assert!(
        (mid.y - 450.0).abs() < 1e-9 && (mid.w - 180.0).abs() < 1e-9,
        "{mid:?}"
    );
    // Its top only ever moves toward the new seat.
    let tops: Vec<f64> = (0..=42).map(|i| f.at(i as f64 * 0.01).y).collect();
    assert!(tops.windows(2).all(|w| w[1] >= w[0]), "{tops:?}");
    // Chrome: none at either end, whole in the air.
    assert_eq!(f.chrome(0.0), 0.0);
    assert_eq!(f.chrome(f.fly_secs() / 2.0), 1.0);
    assert_eq!(f.chrome(f.fly_secs()), 0.0);
    // The seat it lands on comes up only as it lands, then glows once and stops.
    assert_eq!(f.landed(f.fly_secs() - 0.04), 0.0, "it would read double");
    assert_eq!(f.landed(f.fly_secs()), 1.0);
    assert_eq!(f.glow(f.fly_secs() - 0.01), 0.0, "no glow mid-flight");
    assert_eq!(f.glow(f.fly_secs()), 1.0);
    assert_eq!(f.glow(f.total_secs()), 0.0);
}

#[test]
fn a_landed_flight_requests_no_frame() {
    let f = Flight::new(FROM, TO, 1.0);
    assert!(f.needs_frame(1.0) && f.needs_frame(1.0 + f.fly_secs()));
    assert!(!f.needs_frame(1.0 + f.total_secs()), "t >= 1 asks nothing");
    assert!(f.ended(1.0 + f.total_secs()));
    assert_eq!(f.at(5.0), TO);
    // Without the glow it ends when it lands.
    let quiet = Flight::new(FROM, TO, 0.0).without_glow();
    assert!(!quiet.needs_frame(quiet.fly_secs()));
}

#[test]
fn a_flight_turned_back_midway_starts_from_where_it_is() {
    let mut f = Flight::new(FROM, TO, 0.0);
    let here = f.at(0.2);
    f.turn(FROM, 0.2);
    assert_eq!(f.at(0.2), here, "nothing jumps");
    assert_eq!(f.at(0.2 + f.fly_secs()), FROM);
}

#[test]
fn reduce_motion_lands_at_once() {
    let f = Flight::new(FROM, TO, 0.0).reduced(true);
    assert_eq!(f.at(0.0), TO);
    assert_eq!((f.chrome(0.0), f.glow(0.0), f.landed(0.0)), (0.0, 0.0, 1.0));
    assert!(!f.needs_frame(0.0));
}

#[test]
fn a_flight_to_where_it_already_is_does_not_fly() {
    let f = Flight::new(TO, TO, 0.0);
    assert!(!f.needs_frame(0.0));
    assert_eq!(f.glow(0.0), 0.0);
}

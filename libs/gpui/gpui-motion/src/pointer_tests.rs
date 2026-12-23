//! The membrane bulges the near side toward the cursor and leaves the far side put.

use super::*;

#[test]
fn director_pointer_distance_hold_and_expiry_are_on_the_hosts_clock() {
    use std::time::Duration;
    let ms = Duration::from_millis;
    let from = [0., 0.];
    assert_eq!(travel(from, from), ms(320));
    assert_eq!(travel(from, [300., 400.]), ms(410));
    assert_eq!(travel(from, [2000., 0.]), ms(560));
    let mut pen = GhostPointer::default();
    assert_eq!(pen.sample(ms(0)).wake, crate::Wake::Idle);
    pen.go(ms(100), from, [300., 400.], false);
    assert_eq!(pen.sample(ms(509)).phase, FlightStage::Travel);
    let at = pen.sample(ms(510));
    assert_eq!(at.phase, FlightStage::Arrived);
    assert_eq!(at.point, [300., 400.]);
    assert_eq!(at.wake, crate::Wake::Frame);
    assert!(pen.sample(ms(600)).pulse > 0.99);
    let resting = pen.sample(ms(690));
    assert_eq!(resting.pulse, 0.);
    assert_eq!(resting.wake, crate::Wake::At(5.950));
    assert_eq!(pen.sample(ms(5949)).phase, FlightStage::Arrived);
    assert_eq!(pen.sample(ms(5950)).phase, FlightStage::Hidden);
    assert_eq!(pen.sample(ms(5950)).wake, crate::Wake::Idle);
}

#[test]
fn director_pointer_batch_uses_short_hops_and_retarget_does_not_teleport() {
    use std::time::Duration;
    let ms = Duration::from_millis;
    let mut pen = GhostPointer::default();
    let from = [20., 50.];
    let a = [120., 50.];
    let b = [1220., 50.];
    pen.batch(ms(0), from, &[a, b], false);
    assert_eq!(pen.sample(ms(141)).phase, FlightStage::Travel);
    assert_eq!(pen.sample(ms(142)).point, a);
    assert_eq!(pen.sample(ms(182)).pulse, 1.);
    assert_eq!(pen.sample(ms(222)).index, 1);
    assert_eq!(pen.sample(ms(441)).phase, FlightStage::Travel);
    assert_eq!(pen.sample(ms(442)).point, b);
    assert_eq!(pen.sample(ms(522)).wake, crate::Wake::At(0.722));
    assert_eq!(pen.sample(ms(722)).phase, FlightStage::Hidden);
    let mid = pen.sample(ms(300));
    pen.go(ms(300), from, [40., 95.], false);
    assert_eq!(pen.sample(ms(300)).point, mid.point);
    pen.fail(ms(360), false);
    assert_eq!(pen.sample(ms(360)).phase, FlightStage::Error);
    assert_eq!(pen.sample(ms(540)).wake, crate::Wake::At(5.54));
    assert_eq!(pen.sample(ms(5540)).phase, FlightStage::Hidden);
}

#[test]
fn director_pointer_reduction_has_no_intermediate_frame_or_pulse() {
    use std::time::Duration;
    let now = Duration::ZERO;
    let mut pen = GhostPointer::default();
    let row = [10., 20., 400., 32.];
    assert_eq!(TargetKind::Field.aim(row), Some([38., 36.]));
    assert_eq!(TargetKind::Field.aim([0., 0., 50., 20.]), Some([9., 10.]));
    assert_eq!(TargetKind::Control.aim(row), Some([210., 36.]));
    assert_eq!(TargetKind::Field.aim([0.; 4]), None);
    pen.batch(now, [0.; 2], &[[12., 12.], [30., 50.]], true);
    let still = pen.sample(now);
    assert_eq!(still.phase, FlightStage::Arrived);
    assert_eq!(still.point, [30., 50.]);
    assert_eq!(still.index, 1);
    assert_eq!(still.pulse, 0.);
    assert!(matches!(still.wake, crate::Wake::At(_)));
    pen.fail(now, true);
    assert_eq!(pen.sample(now).phase, FlightStage::Error);
    assert_ne!(pen.sample(now).wake, crate::Wake::Frame);
    pen.batch(now, [0.; 2], &[], false);
    assert_eq!(pen.sample(now).phase, FlightStage::Hidden);
    pen.go(now, [0.; 2], [f32::NAN, 0.], false);
    assert_eq!(pen.sample(now).phase, FlightStage::Hidden);
}

#[allow(clippy::cast_precision_loss)]
fn ring(n: usize, r: f32) -> Vec<[f32; 2]> {
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            [r * a.cos(), r * a.sin()]
        })
        .collect()
}

#[test]
fn the_near_side_bulges_toward_the_pointer_and_the_far_side_stays_put() {
    let r = 100.0;
    let pointer = [130.0, 0.0];
    let pts = ring(360, r);
    let near = membrane(pts[0], pointer, r, 1.0);
    assert!(
        near[0] > 20.0 && near[1].abs() < 1e-4,
        "the near point moves out toward the pointer: {near:?}"
    );
    assert!(
        near[0] <= PULL * 30.0 + 1e-4,
        "never more than {PULL} of the way: {near:?}"
    );
    let far = membrane(pts[180], pointer, r, 1.0);
    assert!(
        far[0].hypot(far[1]) < 1e-3 * r,
        "the far side moves: {far:?}"
    );
    // the bend falls off smoothly round the ring: monotone from the near point to the far one
    let pull: Vec<f32> = pts[..=180]
        .iter()
        .map(|p| {
            let o = membrane(*p, pointer, r, 1.0);
            o[0].hypot(o[1])
        })
        .collect();
    let peak = pull.iter().copied().fold(0.0, f32::max);
    let at = pull.iter().position(|v| *v == peak).unwrap();
    assert!(
        at < 30,
        "the strongest pull is near the pointer (point {at})"
    );
    assert!(
        pull[at..].windows(2).all(|w| w[1] <= w[0] + 1e-5),
        "the pull falls off past its peak"
    );
}

#[test]
fn no_amount_no_bend_and_the_amount_scales_it() {
    let p = [100.0, 0.0];
    assert_eq!(membrane(p, [120.0, 10.0], 100.0, 0.0), [0.0, 0.0]);
    let half = membrane(p, [120.0, 10.0], 100.0, 0.5);
    let full = membrane(p, [120.0, 10.0], 100.0, 1.0);
    assert!((full[0] - 2.0 * half[0]).abs() < 1e-5 && (full[1] - 2.0 * half[1]).abs() < 1e-5);
    assert_eq!(
        membrane(p, [120.0, 10.0], 100.0, 3.0),
        full,
        "the amount is clamped to 1"
    );
}

#[test]
fn the_reach_is_nothing_past_eight_tenths_out_and_all_from_two_tenths() {
    let r = 100.0;
    assert_eq!(reach(80.0, r), 0.0);
    assert_eq!(reach(200.0, r), 0.0);
    assert!(
        (reach(20.0, r) - 1.0).abs() < 1e-6,
        "all of it at two tenths out"
    );
    assert_eq!(reach(-50.0, r), 1.0);
    assert!((reach(50.0, r) - 0.5).abs() < 1e-6);
}

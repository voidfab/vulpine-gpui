//! The membrane bulges the near side toward the cursor and leaves the far side put.

use super::*;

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

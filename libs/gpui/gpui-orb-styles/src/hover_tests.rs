//! The hover bend's follower eases in near the rim, never while a voice moves the face or under Reduce Motion, follows
//! the pointer, comes home to exact 0 and settles.

use super::*;

fn run(h: &mut Hover, frames: usize, quiet: bool, reduced: bool) {
    for _ in 0..frames {
        h.step(1.0 / 60.0, 0.69, quiet, reduced);
    }
}

fn amount(h: &Hover) -> f32 {
    h.pins()[2].1
}

#[test]
fn the_bend_eases_in_near_the_rim_and_comes_home_to_exact_0() {
    let mut h = Hover::default();
    run(&mut h, 30, true, false);
    assert_eq!(amount(&h), 0.0, "no pointer, no bend");
    assert!(h.at_rest());
    h.point(Some([0.8, 0.0]));
    h.step(1.0 / 60.0, 0.69, true, false);
    assert!(
        amount(&h) > 0.0 && amount(&h) < 0.2 * STRENGTH,
        "eases in: {}",
        amount(&h)
    );
    assert_eq!(h.pins()[0].1, 0.8, "a fresh approach starts at the pointer");
    run(&mut h, 120, true, false);
    assert!(
        (amount(&h) - STRENGTH).abs() < 1e-3,
        "near the rim, full: {}",
        amount(&h)
    );
    run(&mut h, 2, true, false);
    assert!(h.at_rest(), "a pointer held still settles");
    h.point(Some([0.8, 0.3]));
    h.step(1.0 / 60.0, 0.69, true, false);
    assert!(!h.at_rest());
    let y = h.pins()[1].1;
    assert!(y > 0.0 && y < 0.3, "the pointer is followed, eased: {y}");
    h.point(Some([3.0, 0.0]));
    run(&mut h, 120, true, false);
    assert_eq!(amount(&h), 0.0, "far outside: none");
    run(&mut h, 2, true, false);
    assert!(h.at_rest());
}

#[test]
fn no_bend_while_a_voice_moves_it_or_under_reduce_motion() {
    for (quiet, reduced) in [(false, false), (true, true), (false, true)] {
        let mut h = Hover::default();
        h.point(Some([0.7, 0.0]));
        run(&mut h, 60, quiet, reduced);
        assert_eq!(amount(&h), 0.0, "quiet {quiet}, reduced {reduced}");
    }
    let mut h = Hover::default();
    h.point(Some([0.7, 0.0]));
    run(&mut h, 60, true, false);
    run(&mut h, 1, true, true);
    assert_eq!(amount(&h), 0.0, "Reduce Motion takes the bend away at once");
}

#[test]
fn a_pointer_that_is_not_a_number_is_none() {
    let mut h = Hover::default();
    h.point(Some([f32::NAN, 0.0]));
    run(&mut h, 30, true, false);
    assert_eq!(h.pins(), [(X, 0.0), (Y, 0.0), (AMOUNT, 0.0)]);
}

/// A pointer that cannot bend the ring (out of reach, the bend at 0) is not followed, so it asks no frame: the
/// follower is at rest on its first step.
#[test]
fn a_pointer_out_of_reach_with_no_bend_asks_no_frame() {
    let mut h = Hover::default();
    run(&mut h, 2, true, false);
    for at in [[1.3, 1.3], [-1.4, 0.2], [0.0, 1.5]] {
        h.point(Some(at));
        h.step(1.0 / 60.0, 0.69, true, false);
        assert!(h.at_rest(), "{at:?}: out of reach, nothing moved");
        assert_eq!(h.pins(), [(X, 0.0), (Y, 0.0), (AMOUNT, 0.0)], "{at:?}");
    }
    // nor under Reduce Motion, wherever it is
    let mut h = Hover::default();
    h.point(Some([0.7, 0.0]));
    h.step(1.0 / 60.0, 0.69, true, true);
    assert!(h.at_rest(), "Reduce Motion: nothing moved");
}

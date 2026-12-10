//! The phosphor's rule.

use super::*;

#[test]
fn a_still_picture_is_itself() {
    let g = Ghost::DEFAULT;
    let px = [0.2, 0.5, 0.9, 1.0];
    assert_eq!(
        g.pixel(px, px, 1.0 / 60.0),
        px,
        "the larger of a value and itself faded is itself"
    );
}

#[test]
fn a_moved_light_leaves_a_fading_trail() {
    let g = Ghost::DEFAULT;
    let lit = [1.0, 1.0, 1.0, 1.0];
    let dark = [0.0, 0.0, 0.0, 1.0];
    let one = g.pixel(lit, dark, 1.0 / 60.0);
    assert!((one[0] - 0.85).abs() < 1e-6, "one frame on: {one:?}");
    let two = g.pixel(one, dark, 1.0 / 60.0);
    assert!(
        (two[0] - 0.85 * 0.85).abs() < 1e-6,
        "two frames on: {two:?}"
    );
    assert_eq!(two[3], 1.0, "the ground stays opaque");
}

#[test]
fn the_fade_reads_time_not_frames() {
    let g = Ghost::DEFAULT;
    let sixty = g.fade(1.0 / 60.0);
    let one_twenty = g.fade(1.0 / 120.0);
    assert!(
        (one_twenty * one_twenty - sixty).abs() < 1e-6,
        "two 120 Hz frames fade as one 60 Hz frame"
    );
    assert_eq!(
        g.fade(5.0),
        g.fade(MAX_DT),
        "a stall is read as the longest gap"
    );
}

#[test]
fn off_is_no_trail_and_settles_at_once() {
    assert!(!Ghost::OFF.on());
    assert_eq!(Ghost::OFF.fade(1.0 / 60.0), 0.0);
    assert_eq!(Ghost::OFF.settle_seconds(), 0.0);
    assert_eq!(Ghost::new(f32::NAN), Ghost::OFF);
    assert_eq!(Ghost::new(2.0).persistence, MAX_PERSISTENCE);
}

#[test]
fn the_settle_bound_covers_the_brightest_trail() {
    for g in [Ghost::SHORT, Ghost::DEFAULT, Ghost::LONG] {
        let s = g.settle_seconds();
        let frames = (s * 60.0).round() as i32;
        let left = g.persistence.powi(frames);
        assert!(left < SETTLED, "{g:?}: {left} left after {s} s");
        let before = g.persistence.powi(frames - 1);
        assert!(before >= SETTLED, "{g:?}: the bound is tight");
    }
    assert!(
        Ghost::DEFAULT.settle_seconds() < 1.0,
        "the default rests within a second"
    );
}

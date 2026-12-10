//! The mouth from the PLAYED audio (`Command::Mouth`), on plain data.
//!
//! Without `Command::Mouth` a portrait's mouth would move only by a lip track, timed from the reply's words (the
//! syllable estimate), whatever the player actually played.

use super::*;

const DT: f64 = 1.0 / 60.0;
const AA: [f32; 5] = [0.8, 0.0, 0.0, 0.0, 0.0];
const OU: [f32; 5] = [0.0, 0.0, 0.3, 0.0, 0.0];

/// Steps `ease` from `from` to `to` (seconds) a display frame at a time; returns the last step's `moving`.
fn run(ease: &mut Ease, from: f64, to: f64) -> bool {
    let mut t = from;
    let mut moving = false;
    while t <= to + 1e-9 {
        moving = ease.step(t).0;
        t += DT;
    }
    moving
}

#[test]
fn red_a_played_reading_opens_the_mouth_quickly_and_shuts_it_more_slowly() {
    let mut ease = Ease::default();
    ease.step(0.0);
    ease.take(Command::Mouth(AA), 0.0);
    // the attack: within three display frames (50 ms) the mouth is most of the way open
    run(&mut ease, DT, 3.0 * DT);
    let opened = ease.drawn(Expression::Aa);
    assert!(opened > 0.5 && opened <= 0.8, "{opened}");
    run(&mut ease, 4.0 * DT, 0.3);
    assert!((ease.drawn(Expression::Aa) - 0.8).abs() < 0.01);
    // the release: the same three frames after a shut reading leave it further from shut than the attack left it
    // from open
    ease.take(Command::Mouth([0.0; 5]), 0.3);
    run(&mut ease, 0.3 + DT, 0.3 + 3.0 * DT);
    let closing = ease.drawn(Expression::Aa);
    assert!(
        0.8 - closing < opened,
        "shut {:.3} of the way, opened {opened:.3}",
        0.8 - closing
    );
    assert!(!run(&mut ease, 0.4, 1.0), "shut, the scene rests");
    assert_eq!(ease.drawn(Expression::Aa), 0.0);
}

#[test]
fn a_reading_that_is_not_renewed_shuts_the_mouth_and_the_scene_wakes_for_it() {
    let mut ease = Ease::default();
    ease.step(0.0);
    ease.take(Command::Mouth(AA), 0.0);
    // settled open: nothing moves, but the stale moment is the scene's next wake
    let moving = run(&mut ease, DT, 0.3);
    assert!(!moving, "an open mouth at its reading rests");
    let wake = ease
        .next_release()
        .expect("the stale moment wakes the scene");
    assert!((wake - MOUTH_STALE_S).abs() < 1e-9, "{wake}");
    // no reading since: the player stopped, or its host went away; the mouth shuts on its own
    run(&mut ease, 0.3 + DT, MOUTH_STALE_S + 1.0);
    assert_eq!(ease.drawn(Expression::Aa), 0.0);
    assert_eq!(ease.next_release(), None, "a shut mouth needs no wake");
}

#[test]
fn the_played_mouth_meets_the_lip_track_by_max_and_a_reading_is_clamped() {
    let mut ease = Ease::default();
    ease.step(0.0);
    ease.take(Command::Speak(LipTrack::new([(0, OU), (500, OU)])), 0.0);
    ease.take(Command::Mouth([0.4, 2.0, -1.0, f32::NAN, 0.0]), 0.0);
    run(&mut ease, DT, 0.2);
    assert!((ease.drawn(Expression::Aa) - 0.4).abs() < 0.01);
    assert!(
        (ease.drawn(Expression::Ih) - 1.0).abs() < 0.01,
        "clamped to 1"
    );
    assert_eq!(ease.drawn(Expression::Oh), 0.0, "NaN is 0");
    // the track's ou is there by max (its own cue still plays), the played ou was clamped to 0
    assert!((ease.drawn(Expression::Ou) - 0.3).abs() < 0.01);
}

#[test]
fn a_played_mouth_engages_the_director_so_the_eyes_blink_while_it_speaks() {
    let mut ease = Ease::default();
    ease.step(0.0);
    let mut blinked = false;
    let mut t = 0.0;
    while t < 12.0 {
        // a reading every 33 ms, as the Glyph's sampler sends them
        if (t * 1000.0) as u64 % 33 < 17 {
            ease.take(Command::Mouth(AA), t);
        }
        ease.step(t);
        blinked |= ease.drawn(Expression::Blink) > 0.5;
        t += DT;
    }
    assert!(blinked, "no blink in 12 s of played speech");
}

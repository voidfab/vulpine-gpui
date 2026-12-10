//! A clip on the played-audio clock freezes with a pause and lands with a seek.

use super::*;

#[test]
fn a_paused_reply_freezes_the_pose() {
    // the voice has played 1.25 s, then pauses: frames go on (dt), the clock does not
    let play = Play::At { seconds: 1.25 };
    let before = clip_time(play, 0.0, 0.016, 3.0);
    let mut t = before;
    for _ in 0..120 {
        t = clip_time(play, t, 0.016, 3.0);
    }
    assert_eq!(
        t.to_bits(),
        before.to_bits(),
        "the sampled time is identical after a pause"
    );
    assert_eq!(before, 1.25);
    // a dt-driven clip would have moved on
    assert!(clip_time(Play::Loop, 1.25, 0.5, 3.0) > 1.25);
}

#[test]
fn a_seek_lands_the_clip_exactly_and_wraps_by_its_length() {
    assert_eq!(clip_time(Play::At { seconds: 2.5 }, 0.3, 0.0, 3.0), 2.5);
    assert_eq!(clip_time(Play::At { seconds: 7.0 }, 0.0, 0.0, 3.0), 1.0);
    // Before the voice has started (a negative time) the clip is at its start, not its end
    assert_eq!(clip_time(Play::At { seconds: -0.5 }, 0.0, 0.0, 3.0), 0.0);
    assert_eq!(
        clip_time(Play::At { seconds: f32::NAN }, 1.0, 0.0, 3.0),
        0.0
    );
    assert_eq!(clip_time(Play::At { seconds: 1.0 }, 1.0, 0.0, 0.0), 0.0);
    // the old rules, unchanged
    assert_eq!(clip_time(Play::Once, 2.9, 0.5, 3.0), 3.0);
    assert_eq!(clip_time(Play::Loop, 2.9, 0.5, 3.0), (2.9f32 + 0.5) % 3.0);
    assert_eq!(clip_time(Play::Hold, 1.7, 0.5, 3.0), 1.7);
    assert_eq!(clip_time(Play::Loop, 1.0, 0.5, 0.0), 0.0);
    assert_eq!(clip_time(Play::Once, 1.0, f32::NAN, 3.0), 1.0);
}

#[test]
fn the_hop_is_anchored_to_its_onset() {
    let hop = Hop {
        height: 0.2,
        seconds: 0.3,
    };
    assert_eq!(hop.lift(1.0, 0.9), 0.0, "before the onset");
    assert_eq!(hop.lift(1.0, 1.0), 0.0);
    assert!((hop.lift(1.0, 1.15) - 0.2).abs() < 1e-6, "its top half way");
    assert_eq!(hop.lift(1.0, 1.31), 0.0, "after it");
    // the same clock value gives the same lift, however the frames fell
    assert_eq!(hop.lift(1.0, 1.1).to_bits(), hop.lift(1.0, 1.1).to_bits());
    // the latest onset at or before now leads
    let onsets = [0.5, 1.0, 2.0];
    assert_eq!(hop.lift_from(&onsets, 0.4), 0.0);
    assert!((hop.lift_from(&onsets, 1.15) - 0.2).abs() < 1e-6);
    assert_eq!(hop.lift_from(&onsets, 1.6), 0.0, "between hops");
    assert_eq!(
        Hop {
            height: 1.0,
            seconds: 0.0
        }
        .lift(0.0, 0.0),
        0.0
    );
}

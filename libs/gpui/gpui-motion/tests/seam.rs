//! The loop seam gate, after takumi-motion's checkLoopSeam (MIT, elcoosp): a loop is seamless when every track's value
//! at t = 0 is its value at t = end (strict), or when a wrap fade hides the seam (wrapped).

use vulpine_gpui_motion::seam::{self, Strictness, Timeline};
use vulpine_gpui_motion::{Easing, Keyframes, Repeat, Stop};

fn breathe(period: f64) -> Keyframes {
    Keyframes::new(
        [
            Stop::eased(0.0, 1.0, Easing::EaseInOut),
            Stop::eased(0.5, 1.04, Easing::EaseInOut),
            Stop::new(1.0, 1.0),
        ],
        period,
    )
    .repeat(Repeat::Forever)
}

#[test]
fn a_track_that_returns_to_its_start_is_seamless() {
    let tl = Timeline::new(2.0)
        .track("orb/scale", breathe(1.0))
        .track("orb/glow", breathe(2.0));
    let report = seam::check(&tl, 60.0);
    assert!(report.seamless, "{report:?}");
    assert_eq!(report.mode, Strictness::Strict);
    assert!(report.diffs.is_empty() && report.notes.is_empty());
}

#[test]
fn a_track_that_does_not_return_is_named_with_its_diff_and_a_fix() {
    // An entrance: 0 to 1 and held, so the loop's last frame is 1 and its first is 0.
    let enter = Keyframes::new(
        [
            Stop::new(0.0, 0.0),
            Stop::new(0.2, 1.0),
            Stop::new(1.0, 1.0),
        ],
        3.0,
    );
    let tl = Timeline::new(3.0)
        .track("card/opacity", enter)
        .track("orb/scale", breathe(1.5));
    let report = seam::check(&tl, 60.0);
    assert!(!report.seamless);
    assert_eq!(report.diffs.len(), 1, "{report:?}");
    let diff = &report.diffs[0];
    assert_eq!(diff.track, "card/opacity");
    assert_eq!((diff.at_start, diff.at_end), (0.0, 1.0));
    assert_eq!(diff.delta, 1.0);
    assert!(
        report.notes.iter().any(|n| n.contains("wrap")),
        "{:?}",
        report.notes
    );
}

#[test]
fn a_breath_whose_period_does_not_divide_the_loop_breaks_the_seam() {
    let tl = Timeline::new(2.0).track("orb/scale", breathe(0.75));
    let report = seam::check(&tl, 60.0);
    assert!(!report.seamless, "0.75 s does not divide 2 s");
}

#[test]
fn a_wrap_fade_hides_the_seam_and_must_be_dark_at_both_ends() {
    let enter = Keyframes::new(
        [
            Stop::new(0.0, 0.0),
            Stop::new(0.2, 1.0),
            Stop::new(1.0, 1.0),
        ],
        3.0,
    );
    let tl = Timeline::new(3.0)
        .track("card/opacity", enter.clone())
        .wrapped("root/opacity", 0.3, 0.3);
    let report = seam::check(&tl, 60.0);
    assert_eq!(report.mode, Strictness::Wrapped);
    assert!(report.seamless, "{report:?}");
    // A wrap too short to reach 0 at the end (a 0 s fade out is refused: it would cut, not fade).
    let cut = Timeline::new(3.0)
        .track("card/opacity", enter)
        .wrapped("root/opacity", 0.3, 0.0);
    assert!(!seam::check(&cut, 60.0).seamless);
}

#[test]
fn a_loop_off_the_frame_grid_is_not_seamless() {
    // 1.01 s at 60 fps is 60.6 frames: the player would show a part frame at the seam.
    let tl = Timeline::new(1.01).track("orb/scale", breathe(1.01));
    let report = seam::check(&tl, 60.0);
    assert!(!report.seamless);
    assert!(
        report.notes.iter().any(|n| n.contains("frame")),
        "{:?}",
        report.notes
    );
}

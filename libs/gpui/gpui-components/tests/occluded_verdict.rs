//! Draw_occluded's verdict, judged without a window. The rows are a window opened under a lock screen (the kit's
//! tier): the window opened already occluded (bits 0x2000, no visible bit) and drew 128 frames a second
//! ordered front and ordered out, so the order-out made no occlusion change.
//!
//! That run is no longer BLOCKED. A window that never read the visible bit is a window nobody can see (under the lock
//! screen, or off every screen): once ordered out it must draw nothing, whatever the screen, and drawing on is the
//! defect, a FAIL. The orb's measured stretches are judged here too: at rest, hidden or never visible, nothing drawn;
//! moving where someone can see it, the display's rate.

#[path = "support/screen.rs"]
mod screen;

#[path = "support/occluded.rs"]
mod occluded;

use occluded::{judge, judge_stretch, Rows, Stretch, Switch};
use screen::ScreenState;

const SEEN: ScreenState = ScreenState {
    session: true,
    locked: false,
    asleep: false,
};
const LOCKED: ScreenState = ScreenState {
    session: true,
    locked: true,
    asleep: false,
};
const OFF: Switch = Switch {
    requested: false,
    built: false,
};
/// 0x2000 with and without the visible bit (0x2), as the probe read them.
const VISIBLE_BITS: usize = 8194;
const HIDDEN_BITS: usize = 8192;

#[test]
fn a_window_that_opened_under_the_lock_screen_and_drew_on_ordered_out_fails() {
    // The rows of a window opened under a lock screen: the defect, a FAIL and never BLOCKED.
    let rows = Rows {
        front: 128,
        front_bits: HIDDEN_BITS,
        occluded: 128,
        occluded_bits: HIDDEN_BITS,
    };
    let (code, why) = judge(rows, OFF, LOCKED);
    assert_eq!(code, 1, "{why}");
    assert!(why.starts_with("FAIL"), "{why}");
    assert!(why.contains("visible bit"), "{why}");
    assert!(why.contains("locked"), "{why}");
    assert!(why.contains("8192"), "{why}");
}

#[test]
fn a_window_that_never_read_the_visible_bit_must_stop_on_a_seen_screen_too() {
    // off every screen, an unlocked screen leaves the same bits: the same rule
    let rows = Rows {
        front: 60,
        front_bits: HIDDEN_BITS,
        occluded: 60,
        occluded_bits: HIDDEN_BITS,
    };
    let (code, why) = judge(rows, OFF, SEEN);
    assert_eq!(code, 1, "{why}");
    assert!(why.contains("visible bit"), "{why}");
}

#[test]
fn a_window_that_opened_under_the_lock_screen_and_stopped_ordered_out_passes() {
    // the show intent's grace lets it draw a few frames front; ordered out it draws nothing
    let rows = Rows {
        front: 24,
        front_bits: HIDDEN_BITS,
        occluded: 0,
        occluded_bits: HIDDEN_BITS,
    };
    let (code, why) = judge(rows, OFF, LOCKED);
    assert_eq!(code, 0, "{why}");
    assert!(why.starts_with("PASS"), "{why}");
}

#[test]
fn a_window_that_drew_nothing_on_a_locked_screen_names_the_lock() {
    let rows = Rows {
        front: 1,
        front_bits: HIDDEN_BITS,
        occluded: 0,
        occluded_bits: HIDDEN_BITS,
    };
    let (code, why) = judge(rows, OFF, LOCKED);
    assert_eq!(code, 3, "{why}");
    assert!(why.contains("locked"), "{why}");
}

#[test]
fn on_a_seen_screen_the_switch_off_passes_only_when_the_hidden_window_stops() {
    let stops = Rows {
        front: 128,
        front_bits: VISIBLE_BITS,
        occluded: 0,
        occluded_bits: HIDDEN_BITS,
    };
    assert_eq!(judge(stops, OFF, SEEN).0, 0);
    let keeps_drawing = Rows {
        occluded: 128,
        ..stops
    };
    let (code, why) = judge(keeps_drawing, OFF, SEEN);
    assert_eq!(code, 1, "{why}");
    assert!(why.starts_with("FAIL"), "{why}");
}

#[test]
fn the_switch_on_under_the_lock_screen_is_still_the_live_proof() {
    // Run while the session is locked with the switch on, both rows draw: PASS, not BLOCKED.
    let rows = Rows {
        front: 120,
        front_bits: HIDDEN_BITS,
        occluded: 120,
        occluded_bits: HIDDEN_BITS,
    };
    let on = Switch {
        requested: true,
        built: true,
    };
    assert_eq!(judge(rows, on, LOCKED).0, 0);
    let unbuilt = Switch {
        requested: true,
        built: false,
    };
    assert_eq!(judge(rows, unbuilt, LOCKED).0, 1);
}

// The orb's stretches, 10 s each; `frames` is what the face drew (the surface's and GPUI's).

fn stretch(shown: bool, moving: bool, on_screen: bool, frames: u64) -> Stretch {
    Stretch {
        case: "thinking".into(),
        seconds: 10.0,
        frames,
        shown,
        moving,
        on_screen,
    }
}

#[test]
fn a_locked_launch_that_draws_at_the_display_rate_fails() {
    // The window in the orb's terms: shown and moving, but nobody can see it
    let (code, why) = judge_stretch(&stretch(true, true, true, 1_280), LOCKED);
    assert_eq!(code, 1, "{why}");
    assert!(why.contains("locked"), "{why}");
    assert!(why.contains("128"), "{why}");
}

#[test]
fn at_rest_or_hidden_nothing_is_drawn_whatever_the_screen() {
    for screen in [SEEN, LOCKED] {
        for (shown, moving) in [(true, false), (false, true), (false, false)] {
            assert_eq!(judge_stretch(&stretch(shown, moving, true, 0), screen).0, 0);
            assert_eq!(
                judge_stretch(&stretch(shown, moving, true, 1), screen).0,
                0,
                "one frame in flight"
            );
            let (code, why) = judge_stretch(&stretch(shown, moving, true, 40), screen);
            assert_eq!(code, 1, "{why}");
        }
    }
}

#[test]
fn off_every_screen_is_never_visible() {
    let (code, why) = judge_stretch(&stretch(true, true, false, 600), SEEN);
    assert_eq!(code, 1, "{why}");
    assert!(why.contains("off every screen"), "{why}");
    assert_eq!(judge_stretch(&stretch(true, true, false, 0), SEEN).0, 0);
}

#[test]
fn a_window_someone_can_see_must_animate() {
    // the rule the fix must hold: a visible window loses no frame (the orb animates the moment the screen unlocks)
    assert_eq!(judge_stretch(&stretch(true, true, true, 1_200), SEEN).0, 0);
    let (code, why) = judge_stretch(&stretch(true, true, true, 30), SEEN);
    assert_eq!(code, 1, "{why}");
    assert!(why.contains("3 frames a second"), "{why}");
}

#[test]
fn every_stretch_expects_frames_exactly_when_someone_can_see_it_move() {
    // the property over every combination: frames are expected iff shown, moving, on a screen and seen
    let asleep = ScreenState {
        session: true,
        locked: false,
        asleep: true,
    };
    for screen in [SEEN, LOCKED, asleep, ScreenState::default()] {
        for bits in 0..8u8 {
            let (shown, moving, on_screen) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
            let seen = screen.session && !screen.locked && !screen.asleep;
            let visible = shown && moving && on_screen && seen;
            let still = judge_stretch(&stretch(shown, moving, on_screen, 0), screen).0;
            let busy = judge_stretch(&stretch(shown, moving, on_screen, 1_200), screen).0;
            let want = if visible { (1, 0) } else { (0, 1) };
            assert_eq!(
                (still, busy),
                want,
                "shown {shown} moving {moving} on screen {on_screen} {screen:?}"
            );
        }
    }
}

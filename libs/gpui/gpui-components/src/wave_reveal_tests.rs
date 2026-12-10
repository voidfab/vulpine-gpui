//! The reveal's clock without a window. An opening draws the pane live from its first frame (no copy of a page left to
//! wait on), reveals it behind a ring from the source and rests; a closing is the opening run backwards and says once
//! that it has played; turned round mid-way it carries on from the progress on screen; Reduce Motion is a 0.3 s fade;
//! the pointer waits while what is seen is not where it is hit.

use super::*;
use crate::wave_stage::PaintStep;
use vulpine_gpui_motion::wavefront::Way;

const PANE: (f32, f32) = (440.0, 640.0);

/// The source just past the pane's right edge, half way down (the screen's edge a window slides from).
fn edge() -> Rect {
    Rect::new(452.0 - 12.0, 320.0 - 12.0, 24.0, 24.0)
}

fn reveal() -> Reveal {
    Reveal::new(Style::pane(Way::Center))
}

#[test]
fn at_rest_a_reveal_asks_for_nothing() {
    let mut r = reveal();
    assert!(!r.moving());
    assert!(r.frame(0.0, PANE).is_none());
    assert!(!r.take_closed());
}

#[test]
fn an_opening_draws_the_pane_live_from_its_first_frame_and_rests() {
    let mut r = reveal();
    r.open(edge(), false);
    let first = r.frame(10.0, PANE).expect("the first frame");
    assert_eq!(
        first.shot.mode(),
        PaintStep::Wave,
        "no capture frame: the first frame is already the wave over the pane drawn live"
    );
    assert_eq!(first.shot.empty(), Empty::Left, "the page left is nothing");
    assert_eq!(first.toward, Toward::Open);
    let d = r.duration(Toward::Open, false);
    let mut t = 10.0;
    let mut last = 0.0;
    let mut cleared_at = None;
    while t < 10.0 + d - 1.0 / 60.0 {
        t += 1.0 / 60.0;
        let f = r.frame(t, PANE).expect("a frame while it opens");
        assert!(f.progress >= last, "an opening never turns round");
        last = f.progress;
        let front = f.front.expect("a front");
        assert!(front.ring, "the wave's ring");
        if front.has_cleared && cleared_at.is_none() {
            cleared_at = Some(t - 10.0);
        }
    }
    let cleared = cleared_at.expect("the ring crosses the whole pane");
    assert!(
        cleared < d * 0.6,
        "the pane is whole well before the wave settles ({cleared:.3} s of {d:.3} s)"
    );
    assert!(r.frame(10.0 + d + 0.01, PANE).is_none(), "over: nothing");
    assert!(
        !r.moving() && !r.take_closed(),
        "an opening rests, it closes nothing"
    );
}

#[test]
fn a_closing_is_the_opening_run_backwards_and_says_so_once() {
    let mut r = reveal();
    r.close(edge(), false);
    let first = r.frame(0.0, PANE).expect("a frame");
    assert_eq!(
        first.shot.empty(),
        Empty::Come,
        "the page come to is nothing"
    );
    assert!(
        (first.progress - 1.0).abs() < 1e-9,
        "it starts where an opening ends"
    );
    let d = r.duration(Toward::Close, false);
    assert!(d < r.duration(Toward::Open, false), "a closing is quicker");
    let mut last = 1.0;
    for i in 1..60 {
        let f = r.frame(d * f64::from(i) / 60.0, PANE).expect("a frame");
        assert!(f.progress <= last + 1e-12, "a closing never turns round");
        last = f.progress;
    }
    assert!(r.frame(d + 0.01, PANE).is_none());
    assert!(r.take_closed(), "played: the host hides the pane now");
    assert!(!r.take_closed(), "said once");
}

#[test]
fn turned_round_mid_way_it_carries_on_from_where_it_is() {
    let mut r = reveal();
    r.open(edge(), false);
    let _ = r.frame(0.0, PANE);
    let at = r.frame(0.3, PANE).expect("opening").progress;
    r.close(edge(), false);
    let next = r.frame(0.3 + 1.0 / 60.0, PANE).expect("closing");
    assert_eq!(next.toward, Toward::Close);
    assert!(
        (next.progress - at).abs() < 0.03,
        "the closing starts at the opening's progress ({at:.3}), not from the whole pane ({:.3})",
        next.progress
    );
    let back = next.progress;
    r.open(edge(), false);
    let again = r.frame(0.3 + 2.0 / 60.0, PANE).expect("opening again");
    assert!(
        (again.progress - back).abs() < 0.03,
        "and an opening during a closing likewise ({back:.3} then {:.3})",
        again.progress
    );
    assert!(
        !r.take_closed(),
        "a closing turned round never says it closed"
    );
}

#[test]
fn reduce_motion_is_a_plain_fade_either_way() {
    let mut r = reveal();
    r.open(edge(), true);
    let first = r.frame(0.0, PANE).expect("the fade");
    assert!(matches!(first.shot.mode(), PaintStep::Fade(_)));
    assert!(first.front.is_none() && first.sparks.is_empty());
    let mid = r.frame(0.15, PANE).expect("the fade");
    assert_eq!(mid.shot.mode(), PaintStep::Fade(0.5));
    assert!(!mid.blocks_input(), "the fade never holds the pointer");
    assert!(r.frame(0.31, PANE).is_none(), "over in 0.3 s");
    r.close(edge(), true);
    let _ = r.frame(1.0, PANE);
    let out = r.frame(1.075, PANE).expect("the fade out");
    // a quarter of the way out: the fade is a quarter of the way from the pane drawn live to nothing
    assert_eq!(
        out.shot.mode(),
        PaintStep::Fade(0.25),
        "the pane drawn live goes"
    );
    assert!(
        (out.progress - 0.75).abs() < 1e-9,
        "three quarters still show"
    );
    assert!(r.frame(1.31, PANE).is_none());
    assert!(r.take_closed());
}

#[test]
fn the_pointer_waits_while_what_is_seen_is_not_where_it_is_hit() {
    let mut r = reveal();
    r.open(edge(), false);
    assert!(r.frame(0.0, PANE).expect("first").blocks_input());
    let d = r.duration(Toward::Open, false);
    let late = r.frame(d - 0.05, PANE).expect("settling");
    assert!(late.front.is_some_and(|f| f.has_cleared));
    assert!(
        !late.blocks_input(),
        "the ring has crossed: clicks reach the pane"
    );
    let mut c = reveal();
    c.close(edge(), false);
    let _ = c.frame(0.0, PANE);
    assert!(
        c.frame(0.05, PANE).expect("closing").blocks_input(),
        "a closing holds the pointer throughout"
    );
}

/// A closing asked before the opening drew a frame starts where the pane is (nothing shown yet), so the pane
/// never pops in whole to close again; an opening asked before a closing drew starts whole.
#[test]
fn turned_round_before_its_first_frame_it_starts_where_the_pane_is() {
    let mut r = reveal();
    r.open(edge(), false);
    r.close(edge(), false);
    assert!(
        r.frame(0.0, PANE).is_none(),
        "nothing of the pane was shown: the closing is over at once"
    );
    assert!(r.take_closed(), "and says so: the host hides the pane");
    let mut s = reveal();
    s.close(edge(), false);
    s.open(edge(), false);
    assert!(
        s.frame(0.0, PANE).is_none(),
        "the pane was whole: the opening is over at once and it stays whole"
    );
    assert!(!s.take_closed());
}

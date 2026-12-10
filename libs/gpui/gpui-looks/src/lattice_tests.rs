//! The lattice's rules: a new lattice rests, a turn
//! waits, calls a tool, streams and fades to rest, a stale turn rests, a new turn starts its counts again, a lattice
//! opened after a turn is still, and Reduce Motion draws one still frame per change.

use super::*;

fn r(work: Work, tools: u32, reply_bytes: u64, turn: u64) -> Reading {
    Reading {
        work,
        tools,
        reply_bytes,
        turn,
    }
}

#[test]
fn a_new_lattice_rests_and_draws_once() {
    let t = Observations::default();
    let (look, moving) = t.drive(5.0, Animating::Live);
    assert!(!moving, "nothing observed: at rest");
    assert_eq!((look.glow, look.activity, look.tokens), (0.0, 0.0, 0.0));
    assert!(look.tool < 0.0);
    assert!(t.drive(5.0, Animating::Canary).1);
}

#[test]
fn a_turn_waits_calls_a_tool_streams_and_fades_to_rest() {
    let mut t = Observations::default();
    assert!(t.observe(r(Work::Wait, 0, 0, 1), 10.0));
    assert!(
        !t.observe(r(Work::Wait, 0, 0, 1), 10.5),
        "the same reading changes nothing"
    );
    let (look, moving) = t.drive(11.0, Animating::Live);
    assert!(moving);
    assert_eq!((look.wait, look.glow), (1.0, 1.0));
    assert!(look.activity > 0.25 && look.activity < 0.45, "{look:?}");
    assert!(look.tool < 0.0);
    // a tool call rings from its start for TOOL_RING_S
    assert!(t.observe(r(Work::Tool, 1, 0, 1), 12.0));
    let (look, _) = t.drive(12.5, Animating::Live);
    assert!(
        (look.tool - 0.5).abs() < 1e-6 && look.wait == 0.0,
        "{look:?}"
    );
    assert!(t.drive(12.0 + TOOL_RING_S + 0.1, Animating::Live).0.tool < 0.0);
    // the reply: tokens while text arrives, as many as its rate
    assert!(t.observe(r(Work::Reply, 1, 40, 1), 13.0));
    assert!(t.observe(r(Work::Reply, 1, 240, 1), 13.5));
    let (look, moving) = t.drive(13.6, Animating::Live);
    assert!(moving);
    assert!(look.tokens > 0.3, "{look:?}");
    assert!(look.activity > 0.6);
    // no text for TOKEN_TAIL_S: the token lanes go quiet, the pulses go on
    assert_eq!(t.drive(13.5 + TOKEN_TAIL_S, Animating::Live).0.tokens, 0.0);
    // done: the fade, then rest; a second call just before the end: its rings go with the fade
    assert!(t.observe(r(Work::Tool, 2, 240, 1), 13.9));
    assert!(t.observe(r(Work::Rest, 2, 240, 1), 14.0));
    assert!(t.drive(14.0 + REST_FADE_S - 0.1, Animating::Live).0.tool >= 0.0);
    assert_eq!(t.drive(14.0 + REST_FADE_S, Animating::Live).0.tool, -1.0);
    let (look, moving) = t.drive(14.6, Animating::Live);
    assert!(moving);
    assert!(look.glow > 0.4 && look.glow < 0.6, "{look:?}");
    let (look, moving) = t.drive(14.0 + REST_FADE_S, Animating::Live);
    assert_eq!((moving, look.glow, look.activity), (false, 0.0, 0.0));
    assert!(!t.drive(100.0, Animating::Live).1);
}

#[test]
fn a_stale_turn_rests_so_a_lost_frame_never_keeps_the_gpu_busy() {
    let mut t = Observations::default();
    t.observe(r(Work::Wait, 0, 0, 1), 0.0);
    assert!(t.drive(STALE_S - 1.0, Animating::Live).1);
    let (look, moving) = t.drive(STALE_S + REST_FADE_S, Animating::Live);
    assert_eq!((moving, look.glow), (false, 0.0));
    // a new reading of the same turn wakes it again
    assert!(t.observe(r(Work::Tool, 1, 0, 1), STALE_S + 5.0));
    assert!(t.drive(STALE_S + 5.5, Animating::Live).1);
}

#[test]
fn a_new_turn_starts_its_counts_again() {
    let mut t = Observations::default();
    t.observe(r(Work::Reply, 2, 900, 1), 1.0);
    t.observe(r(Work::Rest, 2, 900, 1), 2.0);
    // turn 2: one tool call is a new call, though the count is below turn 1's
    assert!(t.observe(r(Work::Tool, 1, 0, 2), 9.0));
    let (look, _) = t.drive(9.2, Animating::Live);
    assert!((look.tool - 0.2).abs() < 1e-6, "{look:?}");
    assert!(
        look.time < 0.3,
        "the pulses' clock starts with the turn: {look:?}"
    );
}

#[test]
fn a_window_opened_after_a_turn_draws_a_still_lattice() {
    let mut t = Observations::default();
    assert!(t.observe(r(Work::Rest, 3, 800, 7), 0.5));
    let (look, moving) = t.drive(0.6, Animating::Live);
    assert!(!moving);
    assert_eq!(look.tool, -1.0, "no rings from a turn already done");
    assert_eq!((look.tokens, look.glow), (0.0, 0.0));
}

#[test]
fn reduce_motion_draws_one_still_frame_per_change() {
    let mut t = Observations::default();
    t.observe(r(Work::Reply, 0, 10, 1), 1.0);
    let (look, moving) = t.drive(1.1, Animating::Still);
    assert!(!moving);
    assert_eq!(
        (look.glow, look.tokens, look.wait, look.time),
        (1.0, 0.0, 0.0, 0.0)
    );
    assert!(look.tool < 0.0);
    t.observe(r(Work::Rest, 0, 10, 1), 2.0);
    assert_eq!(t.drive(2.0, Animating::Still).0, Drive::REST);
}

#[test]
fn the_colors_read_hex() {
    assert_eq!(LatticeColors::rgb(0xff8000), [1.0, 128.0 / 255.0, 0.0, 1.0]);
    assert_eq!(states()[0], ("rest", Drive::REST));
}

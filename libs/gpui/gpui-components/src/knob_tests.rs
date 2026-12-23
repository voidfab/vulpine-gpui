//! The knob's arithmetic and its state, without a window.

use std::time::{Duration, Instant};

use super::*;

const UNIT: Range = Range::new(0.0, 1.0, 0.0);

#[test]
fn magnetic_stop_is_optional_reversible_and_bypassed_in_fine_mode() {
    let range = Range::new(-12.0, 12.0, 0.5);
    let now = Instant::now();
    for direction in [-1.0, 1.0] {
        let mut s = KnobState::new();
        let start = -6.0 * f64::from(direction);
        s.press(0.0, start, &range, false);
        s.move_dial(-54.0 * direction, false, &range, now, true);
        assert_eq!(s.shown(start), 0.0);
        s.move_dial(-60.0 * direction, false, &range, now, true);
        assert_eq!(s.shown(start), f64::from(direction));
        assert_eq!(s.cancel(), Some(start));
        assert_eq!(s.release(), (None, None));

        s.press(0.0, start, &range, false);
        s.moved(-54.0 * direction, false, &range, now);
        let near = 0.5 * f64::from(direction);
        assert_eq!(s.shown(start), near, "ordinary knobs do not catch");
        s.release();
        s.press(0.0, 0.0, &range, true);
        s.move_dial(-42.0 * direction, true, &range, now, true);
        assert_eq!(s.shown(start), near);
        s.move_dial(-42.0 * direction, false, &range, now, true);
        s.move_dial(-42.5 * direction, false, &range, now, true);
        assert_eq!(s.shown(start), near, "do not pull backwards after Shift");
    }
}

#[test]
fn a_drag_of_200_px_sweeps_the_full_range_and_shift_gives_a_tenth() {
    assert_eq!(
        drag_position(0.0, 300.0, 100.0, false),
        1.0,
        "200 px up: the top"
    );
    assert_eq!(
        drag_position(1.0, 100.0, 300.0, false),
        0.0,
        "200 px down: the bottom"
    );
    let fine = drag_position(0.0, 300.0, 100.0, true);
    assert!((fine - 0.1).abs() < 1e-6, "Shift: a tenth, got {fine}");
    assert_eq!(
        drag_position(0.5, 0.0, -1000.0, false),
        1.0,
        "held to the ends"
    );
    let ms = Range::new(1_000.0, 3_600_000.0, 60_000.0);
    assert_eq!(ms.value(drag_position(0.0, 200.0, 0.0, false)), 3_600_000.0);
}

#[test]
fn the_range_snaps_to_its_step_and_holds_its_ends() {
    let r = Range::new(1_000.0, 3_600_000.0, 60_000.0);
    assert_eq!(r.position(1_000.0), 0.0);
    assert_eq!(r.position(3_600_000.0), 1.0);
    assert_eq!(
        r.snap(95_000.0),
        120_000.0,
        "the grid is the step's multiples"
    );
    assert_eq!(
        r.snap(300_000.0),
        300_000.0,
        "the gateway's default is on the grid"
    );
    assert_eq!(
        r.snap(20_000.0),
        1_000.0,
        "below the first multiple: the floor"
    );
    let bytes = Range::new(256.0, 1_048_576.0, 1024.0);
    assert_eq!(bytes.snap(8192.0), 8192.0);
    assert_eq!(r.snap(9e9), 3_600_000.0);
    assert_eq!(r.snap(-5.0), 1_000.0);
    assert_eq!(r.nudge(), 60_000.0);
    assert_eq!(UNIT.nudge(), 0.01, "no step: a hundredth of the range");
    assert_eq!(
        Range::new(2.0, 2.0, 0.0).position(9.0),
        0.0,
        "an empty range"
    );
}

#[test]
fn a_drag_tells_at_most_every_33_ms_and_never_the_same_value_twice() {
    let t0 = Instant::now();
    assert!(push_due(None, t0, 0.5));
    assert!(!push_due(
        Some((t0, 0.5)),
        t0 + Duration::from_millis(10),
        0.6
    ));
    assert!(push_due(Some((t0, 0.5)), t0 + PUSH_INTERVAL, 0.6));
    assert!(!push_due(Some((t0, 0.5)), t0 + Duration::from_secs(1), 0.5));
}

#[test]
fn one_drag_is_one_edit_and_the_release_tells_the_value_held_back() {
    let mut s = KnobState::new();
    let t0 = Instant::now();
    assert!(s.press(300.0, 0.0, &UNIT, false).is_none());
    assert!(s.dragging());
    let (v, due) = s.moved(280.0, false, &UNIT, t0).expect("it moved");
    assert!((v - 0.1).abs() < 1e-6 && due, "the first move is told");
    let (_, due) = s
        .moved(260.0, false, &UNIT, t0 + Duration::from_millis(5))
        .expect("it moved");
    assert!(!due, "held back: 5 ms after the last");
    assert!((s.shown(0.0) - 0.2).abs() < 1e-6, "the preview is drawn");
    let (flush, edit) = s.release();
    assert!(
        flush.is_some_and(|v| (v - 0.2).abs() < 1e-6),
        "the held-back value is told at the release"
    );
    let edit = edit.expect("one edit");
    assert_eq!(edit.from, 0.0);
    assert!((edit.to - 0.2).abs() < 1e-6);
    assert!(!s.dragging());
    assert_eq!(
        s.shown(0.7),
        0.7,
        "after the release the caller's value is drawn"
    );
    assert_eq!(s.release(), (None, None), "one release, one edit");
}

#[test]
fn a_lost_mouse_up_is_committed_by_the_next_press_exactly_once() {
    let mut s = KnobState::new();
    let t0 = Instant::now();
    s.press(300.0, 0.0, &UNIT, false);
    s.moved(250.0, false, &UNIT, t0);
    // No release: the mouse-up landed outside the window.
    let lost = s
        .press(100.0, 0.25, &UNIT, false)
        .expect("the lost drag's edit");
    assert_eq!(lost.from, 0.0);
    assert!((lost.to - 0.25).abs() < 1e-6);
    let (_, edit) = s.release();
    assert!(edit.is_none(), "the second press released where it started");
}

#[test]
fn escape_cancels_a_drag_back_to_its_start_and_records_nothing() {
    let mut s = KnobState::new();
    s.press(300.0, 0.4, &UNIT, false);
    s.moved(200.0, false, &UNIT, Instant::now());
    assert_eq!(s.cancel(), Some(0.4));
    assert!(!s.dragging());
    assert_eq!(s.shown(0.4), 0.4);
    assert_eq!(s.release(), (None, None));
}

#[test]
fn shift_mid_drag_keeps_the_value_and_scales_what_follows() {
    let mut s = KnobState::new();
    let t0 = Instant::now();
    s.press(300.0, 0.0, &UNIT, false);
    let (half, _) = s.moved(200.0, false, &UNIT, t0).unwrap();
    assert!((half - 0.5).abs() < 1e-6);
    assert!(
        s.moved(200.0, true, &UNIT, t0).is_none(),
        "pressing Shift moves nothing"
    );
    let (v, _) = s.moved(100.0, true, &UNIT, t0 + PUSH_INTERVAL).unwrap();
    assert!(
        (v - 0.55).abs() < 1e-6,
        "100 px with Shift: a twentieth, got {v}"
    );
}

#[test]
fn keys_step_and_reach_the_ends_each_as_one_edit() {
    let r = Range::new(0.0, 100.0, 5.0);
    let mut s = KnobState::new();
    let step = |s: &mut KnobState, key: &str, v: f64| {
        let act = key_act(key, None, &r, false).expect("a key the knob takes");
        s.key(act, v, &r, None)
    };
    assert_eq!(
        step(&mut s, "up", 50.0),
        Some(Edit {
            from: 50.0,
            to: 55.0
        })
    );
    assert_eq!(
        step(&mut s, "left", 50.0),
        Some(Edit {
            from: 50.0,
            to: 45.0
        })
    );
    assert_eq!(
        step(&mut s, "pageup", 50.0),
        Some(Edit {
            from: 50.0,
            to: 100.0
        })
    );
    assert_eq!(
        step(&mut s, "home", 50.0),
        Some(Edit {
            from: 50.0,
            to: 0.0
        })
    );
    assert_eq!(step(&mut s, "end", 100.0), None, "already there: no edit");
    assert_eq!(
        key_act("up", None, &r, true),
        None,
        "a held Cmd acts on nothing"
    );
}

#[test]
fn a_typed_value_is_read_by_the_parse_fn_and_a_bad_one_is_kept_refused() {
    let r = Range::new(0.0, 100.0, 1.0);
    let parse = |t: &str| t.parse::<f64>().ok();
    let mut s = KnobState::new();
    for c in ["4", "2"] {
        let act = key_act(c, Some(c), &r, false).unwrap();
        assert_eq!(s.key(act, 10.0, &r, Some(&parse)), None);
    }
    assert_eq!(s.typing(), Some("42"));
    assert_eq!(
        s.key(KeyAct::Steps(1.0), 10.0, &r, Some(&parse)),
        None,
        "arrows wait while typing"
    );
    assert_eq!(
        s.key(KeyAct::Send, 10.0, &r, Some(&parse)),
        Some(Edit {
            from: 10.0,
            to: 42.0
        })
    );
    assert_eq!(s.typing(), None);
    s.key(KeyAct::Type('-'), 10.0, &r, Some(&parse));
    assert_eq!(
        s.key(KeyAct::Send, 10.0, &r, Some(&parse)),
        None,
        "a lone minus is no number"
    );
    assert!(s.refused && s.typing() == Some("-"), "kept, marked refused");
    s.key(KeyAct::Erase, 10.0, &r, Some(&parse));
    assert!(!s.refused);
    s.key(KeyAct::Type('9'), 10.0, &r, Some(&parse));
    s.key(KeyAct::Type('9'), 10.0, &r, Some(&parse));
    s.key(KeyAct::Type('9'), 10.0, &r, Some(&parse));
    assert_eq!(
        s.key(KeyAct::Send, 10.0, &r, Some(&parse)),
        Some(Edit {
            from: 10.0,
            to: 100.0
        }),
        "held to the range"
    );
    assert_eq!(s.key(KeyAct::Type('1'), 10.0, &r, None), None);
    assert_eq!(s.typing(), None, "no parse fn: no typing");
    assert_eq!(
        key_act("m", Some("m"), &r, false),
        Some(KeyAct::Type('m')),
        "a unit's letters type"
    );
    assert_eq!(
        key_act("tab", None, &r, false),
        None,
        "a key with no character types nothing"
    );
}

#[test]
fn the_readout_shows_the_typed_text_with_a_caret() {
    let mut s = KnobState::new();
    let format: Format = Rc::new(|v| format!("{v:.0} ms").into());
    assert_eq!(readout_words(&s, 250.0, &format).as_ref(), "250 ms");
    s.typing = Some("3".into());
    assert_eq!(readout_words(&s, 250.0, &format).as_ref(), "3\u{258f}");
}

#[test]
fn a_typed_value_is_held_to_the_ends_but_never_moved_onto_the_grid() {
    let r = Range::new(0.0, 100.0, 5.0);
    let parse = |t: &str| t.parse::<f64>().ok();
    let mut s = KnobState::new();
    for c in ['4', '2'] {
        s.key(KeyAct::Type(c), 10.0, &r, Some(&parse));
    }
    assert_eq!(
        s.key(KeyAct::Send, 10.0, &r, Some(&parse)),
        Some(Edit {
            from: 10.0,
            to: 42.0
        }),
        "42, not 40"
    );
}

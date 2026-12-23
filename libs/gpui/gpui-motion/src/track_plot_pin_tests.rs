//! The pin's and the box lock's rules: a docked card never covers a tag; a box locks exactly the tracks inside it; a
//! pinned plot with its sweep paused asks for no frame; the sweep slows over a pinned track without jumping; a key steps
//! the pin clockwise.

use super::super::tests::{plot, twelve, DT, FRAME, TAG};
use super::*;

/// A card that once opened under its tag covered a neighbor's tag. Twelve tracks over 600 steps, the pin stepping on
/// every 50 steps: the docked card stands in the frame, at the foot of its track's column, and covers no tag, its own
/// included; the tags still never overlap.
#[test]
fn a_docked_card_never_covers_a_tag_with_twelve_tracks_and_a_pin_that_moves() {
    let mut p = plot(0.0);
    for (id, at) in twelve(0) {
        p.update(id, at, TAG, 0.0);
    }
    p.pin(Some(2), 0.0);
    for n in 0..600u32 {
        let now = f64::from(n) * DT;
        for (id, at) in twelve(n) {
            p.update(id, at, TAG, now);
        }
        if n % 50 == 49 {
            p.cycle_pin(now);
        }
        let pinned = p.pinned().expect("a pin");
        let dock = p.dock().expect("the pinned track's card docks");
        assert_eq!(dock.id, pinned, "step {n}: the dock holds the pin's card");
        assert_eq!(dock.card.w, p.spec.dock.0);
        assert_eq!(dock.card.h, p.spec.dock.1);
        assert!(
            FRAME.holds(&dock.card, p.tags.margin),
            "step {n}: the card leaves the frame: {:?}",
            dock.card
        );
        assert!(
            (dock.card.bottom() - (FRAME.bottom() - p.tags.margin)).abs() < 1e-3,
            "step {n}: the card docks at the column's foot: {:?}",
            dock.card
        );
        let tags = p.marks(now).tags;
        assert_eq!(tags.len(), 12, "step {n}: every track keeps its tag");
        let own = tags.iter().find(|t| t.id == pinned).expect("its own tag");
        assert_eq!(
            own.placed.side, dock.side,
            "step {n}: the card docks in its track's column"
        );
        for (a, ta) in tags.iter().enumerate() {
            assert!(
                !ta.placed.tag.overlaps(&dock.card),
                "step {n}: the card of {pinned} covers the tag of {}",
                ta.id
            );
            for tb in &tags[a + 1..] {
                assert!(
                    !ta.placed.tag.overlaps(&tb.placed.tag),
                    "step {n}: tags {} and {} overlap",
                    ta.id,
                    tb.id
                );
            }
        }
    }
    // unpinned, no card docks
    p.pin(None, 10.0);
    assert_eq!(p.dock(), None);
}

#[test]
fn a_box_locks_exactly_the_tracks_inside_it() {
    let mut p = plot(0.0);
    p.pause_sweep(0.0);
    // inside, on the box's edges, just outside each edge, and a lost track inside
    let places = [
        (1, (300.0, 200.0)),
        (2, (340.0, 240.0)),
        (3, (280.0, 180.0)),
        (4, (360.0, 260.0)),
        (5, (279.0, 200.0)),
        (6, (361.0, 200.0)),
        (7, (300.0, 179.0)),
        (8, (300.0, 261.0)),
        (9, (320.0, 220.0)),
        (10, (500.0, 400.0)),
    ];
    for (id, at) in places {
        p.update(id, at, TAG, 0.0);
    }
    p.lose(9, 0.5);
    // dragged from the bottom right up to the top left: the same box
    let area = drag_box((360.0, 260.0), (280.0, 180.0));
    assert_eq!(area, TagBox::new(280.0, 180.0, 80.0, 80.0));
    assert_eq!(p.inside(area), vec![1, 2, 3, 4]);
    let now = 3.0;
    assert_eq!(p.lock_box(area, now), vec![1, 2, 3, 4]);
    assert_eq!(p.box_locked(), vec![1, 2, 3, 4]);
    // the brackets close in on exactly those, then hold still and ask for nothing
    let closing = p.marks(now + 0.05).locks;
    let ids: Vec<u32> = closing.iter().map(|l| l.id).collect();
    assert_eq!(ids, vec![1, 2, 3, 4]);
    assert!(p.needs_frame(now + 0.05), "the brackets closing ask");
    let held = now + p.spec.lock_secs + 0.05;
    let shut = p.marks(held).locks;
    assert_eq!(shut.len(), 4);
    assert!(shut
        .iter()
        .all(|l| (l.half - p.spec.lock_half).abs() < 1e-3 && l.alpha == 1.0));
    assert_eq!(shut, p.marks(held + 5.0).locks, "held still");
    assert!(!p.needs_frame(held), "held locks ask for no frame");
    // a lost locked track drops out of the set
    p.lose(2, held + 1.0);
    assert_eq!(p.box_locked(), vec![1, 3, 4]);
    // a new box replaces the set; an empty one clears it
    assert_eq!(
        p.lock_box(drag_box((490.0, 390.0), (510.0, 410.0)), held + 2.0),
        vec![10]
    );
    assert_eq!(p.box_locked(), vec![10]);
    assert!(p
        .lock_box(drag_box((0.0, 0.0), (5.0, 5.0)), held + 3.0)
        .is_empty());
    assert!(p.box_locked().is_empty());
}

#[test]
fn a_pinned_plot_with_its_sweep_paused_asks_for_no_frame() {
    let mut p = plot(0.0);
    for (id, at) in twelve(0) {
        p.update(id, at, TAG, 0.0);
    }
    let settled = 5.0;
    p.pause_sweep(settled);
    assert!(!p.needs_frame(settled), "a still, paused plot asks nothing");
    p.pin(Some(4), settled);
    assert_eq!(p.pinned(), Some(4));
    assert!(
        p.needs_frame(settled + 0.01),
        "the pin eases the paused sweep toward its track"
    );
    let after = settled + p.spec.pin_ease + 0.01;
    assert_eq!(p.asks(after), Asks::default(), "then nothing asks");
    assert_eq!(
        p.marks(after),
        p.marks(after + 9.0),
        "a pinned, paused plot is a still picture"
    );
    assert!(p.marks(after).locks.iter().any(|l| l.id == 4));
    assert!(p.dock().is_some());
}

#[test]
fn the_sweep_slows_over_a_pinned_track_and_never_jumps() {
    let mut p = plot(0.0);
    let s = p.spec;
    // a track due right of the center: bearing a quarter turn
    p.update(1, (s.centre.0 + 100.0, s.centre.1), TAG, 0.0);
    let speed = |p: &TrackPlot, t: f64| {
        let d = (p.sweep_angle(t + DT) - p.sweep_angle(t)).rem_euclid(TAU);
        d / DT as f32
    };
    let base = TAU / s.sweep_secs as f32;
    // pinned at 0.0 with the sweep up; let the ease finish, then time a whole turn
    let mut last = p.sweep_angle(0.0);
    p.pin(Some(1), 0.0);
    let mut biggest = 0.0f32;
    let mut t = 0.0;
    while t < 0.8 {
        let a = p.sweep_angle(t);
        biggest = biggest.max((a - last).rem_euclid(TAU));
        last = a;
        t += DT;
    }
    assert!(
        // easing on, it runs at most a few times its speed for a moment (3.06 at the worst frame); a jump is a tenth
        // of a turn in one frame
        biggest < base * 4.0 * DT as f32,
        "pinning never jumps the sweep: {biggest}"
    );
    // over the track it crawls; on the far side it hurries
    let mut slowest = f32::INFINITY;
    let mut fastest = 0.0f32;
    let mut at_track = 0.0f32;
    let mut t = 1.0;
    while t < 1.0 + s.sweep_secs {
        let a = p.sweep_angle(t);
        let v = speed(&p, t);
        slowest = slowest.min(v);
        fastest = fastest.max(v);
        if (a - TAU / 4.0).abs() < 0.05 {
            at_track = v;
        }
        t += DT;
    }
    assert!(
        at_track > 0.0 && at_track < base * 0.4,
        "over its track: {at_track} of {base}"
    );
    assert!(fastest > base * 1.5, "far side: {fastest}");
    assert!(slowest > 0.0, "it never stops or turns back");
    // one turn still takes sweep_secs
    let turned = |from: f64| {
        let mut sum = 0.0f32;
        let mut t = from;
        while t < from + s.sweep_secs - 1e-9 {
            sum += (p.sweep_angle(t + DT) - p.sweep_angle(t)).rem_euclid(TAU);
            t += DT;
        }
        sum
    };
    assert!((turned(1.0) - TAU).abs() < 0.02, "{}", turned(1.0));
}

#[test]
fn a_key_steps_the_pin_clockwise_round_the_live_tracks() {
    let mut p = plot(0.0);
    let c = p.spec.centre;
    // at bearings 0 (up), a quarter, a half and three quarters
    p.update(10, (c.0, c.1 - 80.0), TAG, 0.0);
    p.update(11, (c.0 - 80.0, c.1), TAG, 0.0);
    p.update(12, (c.0, c.1 + 80.0), TAG, 0.0);
    p.update(13, (c.0 + 80.0, c.1), TAG, 0.0);
    p.pause_sweep(0.0);
    // from the sweep (paused at up): the track at it first
    assert_eq!(p.cycle_pin(1.0), Some(10));
    assert_eq!(p.cycle_pin(2.0), Some(13));
    assert_eq!(p.cycle_pin(3.0), Some(12));
    p.lose(11, 3.5);
    assert_eq!(p.cycle_pin(4.0), Some(10), "a lost track is skipped");
    assert_eq!(p.pinned(), Some(10));
}

//! The trail's first test: no frame once `t >= 1`, none for a move under 1.5 times the new box's shorter side; and the
//! blaze's shape (full width at the new box, a tenth at the old, its tail running in).

use super::*;

const A: Rect = Rect::new(20.0, 20.0, 40.0, 24.0);
const FAR: Rect = Rect::new(20.0, 220.0, 40.0, 24.0);
/// Overlapping `A`'s row, under 1.5 times its 24-point shorter side (36 points) away.
const NEAR: Rect = Rect::new(52.0, 20.0, 40.0, 24.0);
/// The next tile in a row of 40-point tiles 8 points apart: 48 points away, so it blazes.
const NEXT_TILE: Rect = Rect::new(68.0, 20.0, 40.0, 24.0);

#[test]
fn a_far_move_burns_for_half_a_second_then_asks_for_nothing() {
    let mut trail = Trail::new(false);
    assert!(!trail.focus(1, A, 0.0), "the first focus lights nothing");
    assert!(!trail.wants_frame(0.0));
    assert!(trail.focus(2, FAR, 1.0), "a Tab far down lights a blaze");
    assert!(trail.wants_frame(1.0));
    assert!(trail.wants_frame(1.0 + DURATION * 0.9));
    assert!(!trail.wants_frame(1.0 + DURATION), "t = 1: out");
    assert!(!trail.wants_frame(1.0 + 3.0 * DURATION));
    assert!(!trail.wants_frame(0.5), "before the move: nothing");
}

#[test]
fn a_move_under_one_and_a_half_boxes_lights_nothing() {
    let mut trail = Trail::new(false);
    trail.focus(1, A, 0.0);
    assert!(!trail.focus(2, NEAR, 0.1), "an overlapping neighbour");
    assert!(!trail.wants_frame(0.1));
    // Exactly at the threshold (1.5 × the new box's 24-point shorter side) still counts as near.
    let mut from_a = Trail::new(false);
    from_a.focus(1, A, 0.0);
    let edge = Rect::new(A.x, A.y + DRAW_THRESHOLD * 24.0, 40.0, 24.0);
    assert!(!from_a.focus(3, edge, 0.2));
}

#[test]
fn the_same_spot_moving_lights_nothing_and_reduce_motion_none() {
    let mut trail = Trail::new(false);
    trail.focus(1, A, 0.0);
    assert!(
        !trail.focus(1, FAR, 0.1),
        "a scroll moves the box, not the focus"
    );
    let mut still = Trail::new(true);
    still.focus(1, A, 0.0);
    assert!(!still.focus(2, FAR, 0.1), "Reduce Motion");
    assert!(!still.wants_frame(0.1));
    let mut burning = Trail::new(false);
    burning.focus(1, A, 0.0);
    burning.focus(2, FAR, 0.0);
    burning.set_reduce_motion(true);
    assert!(
        !burning.wants_frame(0.1),
        "Reduce Motion puts a burning blaze out"
    );
}

#[test]
fn the_blaze_is_full_at_the_new_box_tapered_at_the_old_and_runs_in() {
    let mut trail = Trail::new(false);
    trail.focus(1, A, 0.0);
    trail.focus(2, FAR, 0.0);
    let start = trail.blaze(0.0).expect("lit");
    let width = |p: (f32, f32), q: (f32, f32)| (p.0 - q.0).hypot(p.1 - q.1);
    let [a, b, c, d] = start.corners;
    // A vertical move: across it is the new box's width, held to its shorter side (40 wide, 24 tall).
    let head = FAR.w.min(FAR.h);
    assert!(
        (width(a, d) - head).abs() < 1e-3,
        "the head is the new box's shorter side"
    );
    assert!(
        (width(b, c) - head * TAPER).abs() < 1e-3,
        "the tail a tenth of it"
    );
    assert!((start.reach - 1.0).abs() < 1e-6 && (start.alpha - 1.0).abs() < 1e-6);
    let (tail_y, head_y) = ((b.1 + c.1) / 2.0, (a.1 + d.1) / 2.0);
    // From the new box's top edge to the old box's bottom edge: the boxes stay clear.
    assert!((tail_y - (A.y + A.h)).abs() < 1e-3 && (head_y - FAR.y).abs() < 1e-3);
    let later = trail.blaze(DURATION * 0.5).expect("still burning");
    assert!(later.reach < start.reach && later.alpha < start.alpha);
    let later_tail = (later.corners[1].1 + later.corners[2].1) / 2.0;
    assert!(
        later_tail > tail_y && later_tail < head_y,
        "the tail runs in towards the head"
    );
}

#[test]
fn leaving_the_spots_makes_the_next_spot_a_first_focus() {
    let mut trail = Trail::new(false);
    trail.focus(1, A, 0.0);
    trail.leave();
    assert!(
        !trail.focus(2, FAR, 0.1),
        "no blaze from a spot the focus left long ago"
    );
    // A burning blaze outlives a leave.
    let mut burning = Trail::new(false);
    burning.focus(1, A, 0.0);
    burning.focus(2, FAR, 0.0);
    burning.leave();
    assert!(burning.wants_frame(0.1));
}

#[test]
fn a_box_inside_the_old_ones_reach_burns_nothing() {
    // Far by centres, but the old box is tall enough to reach past the new one: no line between their edges.
    let mut trail = Trail::new(false);
    trail.focus(1, Rect::new(0.0, 0.0, 20.0, 400.0), 0.0);
    assert!(trail.focus(2, Rect::new(0.0, 330.0, 20.0, 20.0), 0.0));
    assert!(trail.blaze(0.1).is_none());
    assert!(!trail.wants_frame(0.1));
}

#[test]
fn the_next_tile_in_a_row_blazes() {
    // A control, not a text cell: the shorter side sets the threshold, so a step to the next tile lights a blaze.
    let mut trail = Trail::new(false);
    trail.focus(1, A, 0.0);
    assert!(trail.focus(2, NEXT_TILE, 0.1));
    assert!(trail.wants_frame(0.1));
}

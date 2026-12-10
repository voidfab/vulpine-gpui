//! The packer (polterware-ui's cases from its module doc), the kept layout (its version, its names, an unregistered
//! card dropping out), the moves, and the grid's motion (FLIP glides from the old places, the dropped card's flight, 0
//! frames at rest, Reduce Motion).

use std::collections::HashMap;

use vulpine_gpui_motion::character::Character;
use vulpine_gpui_motion::flight::Rect as Box2;

use super::*;

fn r(x: u16, y: u16, w: u16, h: u16) -> Rect {
    Rect { x, y, w, h }
}

#[test]
fn the_packer_places_cards_in_order_into_the_first_free_cell() {
    let cards = [
        ("a", 1, 1),
        ("b", 2, 1),
        ("c", 1, 1),
        ("d", 1, 2),
        ("e", 3, 1),
    ];
    let rects = pack(&cards, 3, &HashMap::new());
    assert_eq!(rects["a"], r(0, 0, 1, 1));
    assert_eq!(rects["b"], r(1, 0, 2, 1), "b fits beside a");
    assert_eq!(rects["c"], r(0, 1, 1, 1), "the next row's first cell");
    assert_eq!(rects["d"], r(1, 1, 1, 2));
    assert_eq!(rects["e"], r(0, 3, 3, 1), "a whole row under everything");
    assert_eq!(packed_rows(&rects), 4);
    // A card wider than the grid is clamped to it; one column stacks everything.
    let one = pack(&[("w", 5, 1), ("x", 1, 1)], 1, &HashMap::new());
    assert_eq!((one["w"], one["x"]), (r(0, 0, 1, 1), r(0, 1, 1, 1)));
}

#[test]
fn an_anchored_card_keeps_its_cell_while_it_is_free_and_flows_when_it_is_taken() {
    let cards = [("a", 1, 1), ("b", 1, 1), ("c", 1, 1)];
    let anchors = HashMap::from([("c", Cell { x: 2, y: 2 }), ("b", Cell { x: 2, y: 2 })]);
    let rects = pack(&cards, 3, &anchors);
    assert_eq!(
        rects["b"],
        r(2, 2, 1, 1),
        "the first anchored card takes the cell"
    );
    assert_eq!(
        rects["c"],
        r(1, 0, 1, 1),
        "the second finds it taken and flows"
    );
    assert_eq!(rects["a"], r(0, 0, 1, 1));
    // An anchor past the columns is clamped into them.
    let wide = pack(
        &[("a", 2, 1)],
        3,
        &HashMap::from([("a", Cell { x: 9, y: 0 })]),
    );
    assert_eq!(wide["a"], r(1, 0, 2, 1));
}

#[test]
fn a_layout_round_trips_through_its_kept_text() {
    let mut layout = DashboardLayout::new(["legs", "budget", "fleet", "gateway"]);
    layout.cells.insert("fleet".into(), Cell { x: 1, y: 2 });
    let text = layout.encode();
    assert_eq!(
        text,
        "version=1\norder=legs,budget,fleet,gateway\ncell=fleet:1,2\n"
    );
    assert_eq!(DashboardLayout::decode(&text), Some(layout));
    // Another version is not read: the default order stands.
    assert_eq!(DashboardLayout::decode("version=2\norder=b,a\n"), None);
    assert_eq!(DashboardLayout::decode("order=b,a\n"), None);
    // Names that cannot be kept, repeats and broken lines are skipped.
    let odd =
        DashboardLayout::decode("version=1\norder=a,a,b c,,d\ncell=x\ncell=y:1\nnoise\n").unwrap();
    assert_eq!(odd.order, ["a", "d"]);
    assert!(odd.cells.is_empty());
}

#[test]
fn an_unregistered_card_drops_out_and_a_new_one_joins_at_its_place() {
    let kept = DashboardLayout::new(["fleet", "community/heat", "budget"]);
    // The community panel is not installed here; "legs" is new since the layout was kept.
    let registered = ["budget", "legs", "gateway", "fleet"];
    assert_eq!(
        kept.resolve(&registered),
        ["fleet", "budget", "legs", "gateway"]
    );
    assert_eq!(DashboardLayout::default().resolve(&registered), registered);
}

#[test]
fn moves_steps_and_drops_reorder_by_name() {
    let reg = ["a", "b", "c", "d"];
    let base = DashboardLayout::default();
    assert_eq!(base.moved(&reg, "d", 0).resolve(&reg), ["d", "a", "b", "c"]);
    assert_eq!(base.step(&reg, "a", 1).resolve(&reg), ["b", "a", "c", "d"]);
    assert_eq!(
        base.step(&reg, "a", -1).resolve(&reg),
        reg,
        "held at the start"
    );
    assert_eq!(
        base.step(&reg, "d", 1).resolve(&reg),
        reg,
        "held at the end"
    );
    assert_eq!(
        base.dropped_on(&reg, "a", "c").resolve(&reg),
        ["b", "c", "a", "d"]
    );
    assert_eq!(
        base.dropped_on(&reg, "d", "b").resolve(&reg),
        ["a", "d", "b", "c"]
    );
    assert_eq!(base.dropped_on(&reg, "a", "a"), base);
    assert_eq!(base.dropped_on(&reg, "zz", "a"), base);
}

/// Four cells in a 2 x 2 wrap, 200 x 100 with a 10 gap.
fn seats() -> HashMap<String, Box2> {
    HashMap::from([
        ("a".to_string(), Box2::new(0.0, 0.0, 200.0, 100.0)),
        ("b".to_string(), Box2::new(210.0, 0.0, 200.0, 100.0)),
        ("c".to_string(), Box2::new(0.0, 110.0, 200.0, 100.0)),
        ("d".to_string(), Box2::new(210.0, 110.0, 200.0, 100.0)),
    ])
}

#[test]
fn a_reorder_starts_each_moved_card_exactly_at_its_old_place_and_glides_home() {
    let mut motion = GridMotion::new(Character::CALM, false);
    let (before, after) = (["a", "b", "c", "d"], ["b", "c", "a", "d"]);
    motion.reorder(&before, &after, &seats(), 1.0);
    // b now holds a's slot (0, 0): drawn at its old place (210, 0), so offset (210, 0).
    let b = motion.pose("b", 0, 4, 1.0);
    assert_eq!((b.dx, b.dy), (210.0, 0.0));
    // a now holds c's slot (0, 110): drawn at (0, 0), so offset (0, -110).
    let a = motion.pose("a", 2, 4, 1.0);
    assert_eq!((a.dx, a.dy), (0.0, -110.0));
    // d did not move: no glide.
    assert_eq!(motion.pose("d", 3, 4, 1.0), Pose::REST);
    assert!(motion.needs_frame(4, 1.05));
    // It settles home and asks for nothing more.
    let home = 1.0 + 2.0;
    assert_eq!(motion.pose("b", 0, 4, home), Pose::REST);
    assert!(!motion.needs_frame(4, home), "0 frames at rest");
    motion.settle(4, home);
    assert!(!motion.needs_frame(4, home));
}

#[test]
fn a_reorder_mid_glide_starts_from_where_the_card_is_drawn() {
    let mut motion = GridMotion::new(Character::SNAPPY, false);
    motion.reorder(&["a", "b", "c", "d"], &["b", "a", "c", "d"], &seats(), 0.0);
    let mid = motion.pose("a", 1, 4, 0.05);
    // Back again: seats are layout places; a holds slot 1 (210, 0) and now goes to slot 0 (0, 0).
    let mut moved = seats();
    moved.insert("a".into(), Box2::new(210.0, 0.0, 200.0, 100.0));
    moved.insert("b".into(), Box2::new(0.0, 0.0, 200.0, 100.0));
    motion.reorder(&["b", "a", "c", "d"], &["a", "b", "c", "d"], &moved, 0.05);
    let now = motion.pose("a", 0, 4, 0.05);
    assert!(
        (now.dx - (210.0 + mid.dx)).abs() < 1e-9,
        "no jump: {mid:?} then {now:?}"
    );
}

#[test]
fn the_dropped_card_flies_from_where_it_was_let_go_and_its_place_glows_once() {
    let mut motion = GridMotion::new(Character::CALM, false);
    let from = Box2::new(300.0, 250.0, 200.0, 100.0);
    let to = Box2::new(0.0, 110.0, 200.0, 100.0);
    motion.land("a", from, to, 0.0);
    let start = motion.pose("a", 2, 4, 0.0);
    assert_eq!((start.dx, start.dy), (300.0, 140.0));
    let fly = Character::CALM.enter_secs * 2.0;
    let landed = motion.pose("a", 2, 4, fly);
    assert_eq!((landed.dx, landed.dy, landed.glow), (0.0, 0.0, 1.0));
    assert!(motion.needs_frame(4, fly + 0.1));
    assert!(!motion.needs_frame(4, fly + 0.6));
}

#[test]
fn cards_enter_in_the_characters_stagger_and_rest_after() {
    let mut motion = GridMotion::new(Character::PLAYFUL, false);
    motion.enter(10.0);
    let first = motion.pose("a", 0, 4, 10.0 + Character::PLAYFUL.stagger(1, 4) * 0.5);
    let last = motion.pose("d", 3, 4, 10.0 + Character::PLAYFUL.stagger(1, 4) * 0.5);
    assert!(
        first.opacity > 0.0 && last.opacity == 0.0,
        "the first card leads"
    );
    let ends = 10.0 + Character::PLAYFUL.entrance_ends(4);
    assert!(motion.needs_frame(4, ends - 0.01) && !motion.needs_frame(4, ends));
    assert_eq!(motion.pose("d", 3, 4, ends), Pose::REST);
}

#[test]
fn reduce_motion_lands_reorders_and_drops_at_once_and_fades_the_entrance() {
    let mut motion = GridMotion::new(Character::PLAYFUL, true);
    motion.reorder(&["a", "b", "c", "d"], &["d", "c", "b", "a"], &seats(), 0.0);
    motion.land(
        "a",
        Box2::new(500.0, 500.0, 10.0, 10.0),
        Box2::new(0.0, 0.0, 10.0, 10.0),
        0.0,
    );
    for (i, k) in ["d", "c", "b", "a"].iter().enumerate() {
        assert_eq!(motion.pose(k, i, 4, 0.0), Pose::REST, "{k}");
    }
    assert!(!motion.needs_frame(4, 0.0));
    motion.enter(1.0);
    let mid = motion.pose("d", 3, 4, 1.05);
    assert!(
        mid.opacity > 0.0 && mid.opacity < 1.0 && mid.dy == 0.0,
        "a plain fade: {mid:?}"
    );
    // Turned on mid-glide, it lands at once.
    let mut live = GridMotion::new(Character::CALM, false);
    live.reorder(&["a", "b", "c", "d"], &["b", "a", "c", "d"], &seats(), 0.0);
    live.set(Character::CALM, true);
    assert_eq!(live.pose("a", 1, 4, 0.01), Pose::REST);
}

/// A move made while a card is missing (its read has not landed) keeps that card at its place, so it comes
/// back where the user put it. Before the fix: the move rebuilt the order from the drawn cards and dropped it.
#[test]
fn a_move_while_a_card_is_missing_keeps_it_at_its_place() {
    let all = ["budget", "legs", "gateway", "fleet"];
    let drawn = ["budget", "legs", "gateway"];
    let kept = DashboardLayout::new(["fleet", "budget", "legs", "gateway"]);
    let stepped = kept.step(&drawn, "legs", -1);
    assert_eq!(
        stepped.resolve(&all),
        ["fleet", "legs", "budget", "gateway"]
    );
    assert_eq!(stepped.resolve(&drawn), ["legs", "budget", "gateway"]);
    let dropped = kept.dropped_on(&drawn, "gateway", "budget");
    assert_eq!(
        dropped.resolve(&all),
        ["fleet", "gateway", "budget", "legs"]
    );
    let moved = kept.moved(&drawn, "budget", 9);
    assert_eq!(moved.resolve(&all), ["fleet", "legs", "gateway", "budget"]);
}

/// When the new place measures other than the slot the glide was aimed at (a row changed height), the glide
/// re-aims at the measured place without a jump and lands there.
#[test]
fn a_glide_re_aims_at_the_measured_place_without_a_jump() {
    let mut motion = GridMotion::new(Character::CALM, false);
    motion.reorder(&["a", "b", "c", "d"], &["c", "b", "a", "d"], &seats(), 0.0);
    // a was predicted at c's slot (0, 110); it measures at (0, 140) (the row above grew).
    let predicted = Box2::new(0.0, 110.0, 200.0, 100.0);
    let measured = Box2::new(0.0, 140.0, 200.0, 100.0);
    let before = motion.pose("a", 2, 4, 0.05);
    let drawn_before = predicted.y + before.dy;
    motion.correct("a", predicted, measured, 0.05);
    let after = motion.pose("a", 2, 4, 0.05);
    assert!(
        (measured.y + after.dy - drawn_before).abs() < 1e-9,
        "no jump"
    );
    assert_eq!(motion.pose("a", 2, 4, 3.0), Pose::REST);
    // A dropped card's flight lands on the measured place.
    motion.land("b", Box2::new(500.0, 500.0, 200.0, 100.0), predicted, 1.0);
    motion.correct("b", predicted, measured, 1.0);
    let landed = motion.pose("b", 1, 4, 1.0 + Character::CALM.enter_secs * 2.0);
    assert_eq!((landed.dx, landed.dy), (0.0, 0.0));
}

/// A card whose read lands after the run's entrance enters on its own; the others stay at rest.
#[test]
fn a_card_that_arrives_late_enters_on_its_own() {
    let mut motion = GridMotion::new(Character::CALM, false);
    motion.enter(0.0);
    motion.settle(3, 5.0);
    motion.enter_one("fleet", 5.0);
    let fleet = motion.pose("fleet", 3, 4, 5.05);
    assert!(fleet.opacity > 0.0 && fleet.opacity < 1.0, "{fleet:?}");
    assert_eq!(motion.pose("budget", 0, 4, 5.05), Pose::REST);
    assert!(motion.needs_frame(4, 5.05));
    assert!(!motion.needs_frame(4, 5.0 + Character::CALM.entrance_ends(1)));
    assert_eq!(motion.pose("fleet", 3, 4, 6.0), Pose::REST);
}

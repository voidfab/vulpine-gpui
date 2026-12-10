//! The goo's field, on the CPU: a box's distance, the bridge between two discs (they join when their gap is under k and
//! part when it is over 2k), a plain union at k 0, and the colour's layers.

use super::*;

fn ink() -> Rgba {
    Rgba {
        r: 0.9,
        g: 0.92,
        b: 0.95,
        a: 1.0,
    }
}

/// Two discs of radius `r` whose edges are `gap` px apart, side by side on y = 50.
fn pair(r: f32, gap: f32, k: f32) -> Goo {
    let a = GooItem::disc(50.0, 50.0, r);
    let b = GooItem::disc(50.0 + 2.0 * r + gap, 50.0, r);
    Goo::new([a, b], GooLook::new(ink(), k))
}

#[test]
fn a_box_s_distance_is_its_signed_edge_distance() {
    let item = GooItem::rect(10.0, 20.0, 40.0, 20.0, 0.0);
    assert!(
        (item.distance(30.0, 30.0) + 10.0).abs() < 1e-5,
        "centre: -half height"
    );
    assert!(
        (item.distance(55.0, 30.0) - 5.0).abs() < 1e-5,
        "5 px right of it"
    );
    let round = GooItem::rect(0.0, 0.0, 40.0, 40.0, 10.0);
    // the top-left corner's arc: 10 px out along the diagonal from the arc's centre is (√2·10 − 10) px out from (0, 0)
    let d = round.distance(0.0, 0.0);
    assert!((d - (10.0 * 2f32.sqrt() - 10.0)).abs() < 1e-4, "{d}");
    let disc = GooItem::disc(0.0, 0.0, 8.0);
    assert!((disc.distance(12.0, 0.0) - 4.0).abs() < 1e-4);
    // per-corner radii: a box square at the top and round at the bottom
    let flush = GooItem::rect(0.0, 0.0, 40.0, 20.0, 0.0).corners([0.0, 0.0, 10.0, 10.0]);
    assert!(flush.distance(0.5, 0.5) < 0.0, "the top corner is square");
    assert!(
        flush.distance(0.5, 19.5) > 0.0,
        "the bottom corner is round"
    );
}

#[test]
fn two_discs_bridge_under_k_and_part_over_2k() {
    let (r, k) = (12.0, 8.0);
    for gap in [0.5, 3.0, 6.0, 7.5] {
        let goo = pair(r, gap, k);
        let mid = 50.0 + r + gap / 2.0;
        assert!(goo.field(mid, 50.0) < 0.0, "gap {gap} < k {k}: bridged");
    }
    for gap in [16.5, 20.0, 40.0] {
        let goo = pair(r, gap, k);
        // apart all along the line between them, not only at the midpoint
        let samples = (1..100).map(|i| 50.0 + r + gap * i as f32 / 100.0);
        for x in samples {
            assert!(goo.field(x, 50.0) > 0.0, "gap {gap} > 2k: apart at x {x}");
        }
    }
}

#[test]
fn k_zero_is_a_plain_union_and_far_pieces_are_untouched() {
    let goo = pair(10.0, 4.0, 0.0);
    let mid = 50.0 + 10.0 + 2.0;
    assert!((goo.field(mid, 50.0) - 2.0).abs() < 1e-4);
    // Far from both pieces' reach the merge changes nothing: the nearer piece's own distance.
    let merged = pair(10.0, 30.0, 6.0);
    let only = GooItem::disc(50.0, 50.0, 10.0);
    assert_eq!(merged.field(20.0, 50.0), only.distance(20.0, 50.0));
}

#[test]
fn the_colour_is_the_fill_inside_nothing_outside_and_the_rim_and_shadow_follow_the_edge() {
    let rim = Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.5,
    };
    let dark = Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.4,
    };
    let look = GooLook::new(ink(), 6.0)
        .rim(Rim {
            width: 2.0,
            color: rim,
        })
        .shadow(Shadow {
            offset: [0.0, 4.0],
            blur: 6.0,
            color: dark,
        });
    let goo = Goo::new([GooItem::rect(20.0, 20.0, 60.0, 30.0, 10.0)], look);
    let size = [100.0, 80.0];
    let inside = goo.color(50.0, 35.0, size, 2.0);
    assert!(
        (inside[3] - 1.0).abs() < 1e-6 && (inside[0] - 0.9).abs() < 1e-6,
        "{inside:?}"
    );
    let edge = goo.color(50.0, 20.6, size, 2.0);
    assert!(
        edge[0] > inside[0],
        "the rim lightens just inside the edge: {edge:?}"
    );
    let below = goo.color(50.0, 52.0, size, 2.0);
    assert!(
        below[3] > 0.05 && below[0] < 0.01,
        "a shadow under the bottom edge: {below:?}"
    );
    let above = goo.color(50.0, 12.0, size, 2.0);
    assert!(
        above[3] < below[3],
        "less shadow above than below: {above:?} {below:?}"
    );
    let far = goo.color(5.0, 75.0, size, 2.0);
    assert_eq!(far, [0.0; 4], "nothing far away");
}

#[test]
fn the_tint_runs_the_fill_to_its_far_colour() {
    let to = Rgba {
        r: 0.1,
        g: 0.2,
        b: 0.9,
        a: 1.0,
    };
    let goo = Goo::new(
        [GooItem::rect(0.0, 0.0, 100.0, 40.0, 0.0)],
        GooLook::new(ink(), 0.0).tint(Tint { to, angle: 0.0 }),
    );
    let left = goo.color(1.0, 20.0, [100.0, 40.0], 1.0);
    let right = goo.color(99.0, 20.0, [100.0, 40.0], 1.0);
    assert!(left[0] > 0.85 && right[0] < 0.15, "{left:?} -> {right:?}");
}

#[test]
fn params_and_packing_hold_the_group() {
    let goo = Goo::new(
        (0..40).map(|i| GooItem::disc(i as f32, 0.0, 2.0)),
        GooLook::new(ink(), 4.0),
    );
    assert_eq!(goo.items.len(), MAX_ITEMS);
    let p = goo.params([10.0, 20.0], [200.0, 100.0], 2.0, 1.0, 1);
    assert_eq!(p.count as usize, MAX_ITEMS);
    assert_eq!(p.look[0], 4.0);
    assert_eq!(goo.packed().len(), MAX_ITEMS);
    assert_eq!(std::mem::size_of::<Params>(), 8 * 4 + 7 * 16);
    assert!(Goo::new([], GooLook::new(ink(), 4.0)).is_empty());
}

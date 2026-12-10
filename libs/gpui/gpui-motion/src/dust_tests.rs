//! The dust's numbers: the front crosses the row once, a grain is loose only behind it, the grains drift right and
//! fade, the row's height closes only once the dust has gone, a frame never sheds more than the ceiling, and the store
//! of rows leaving and gone gives them back in the order they went.

use super::*;

const ROW: (f32, f32) = (560.0, 56.0);

/// A grain is one quad, two triangles.
const TRIANGLES_PER_GRAIN: usize = 2;
/// The design's draw ceiling for one row's dust in a frame.
const TRIANGLE_BUDGET: usize = 1_800;

fn grains_at(dust: &Dust, size: (f32, f32), t: f32) -> Vec<Speck> {
    let mut out = Vec::new();
    dust.grains(size, t, &mut out);
    out
}

#[test]
fn at_the_start_nothing_is_loose_and_at_the_end_nothing_is_left() {
    let dust = Dust::ROW;
    let start = dust.frame(0.0);
    assert_eq!(start.hidden, 0.0);
    assert_eq!(start.height, 1.0);
    assert!(grains_at(&dust, ROW, 0.0).is_empty());
    let end = dust.frame(1.0);
    assert_eq!(end.hidden, 1.0);
    assert_eq!(end.height, 0.0);
    assert!(grains_at(&dust, ROW, 1.0).is_empty());
    assert!(dust.at_rest(1.0) && !dust.at_rest(0.5));
}

#[test]
fn the_front_crosses_once_and_the_grains_come_loose_behind_it() {
    let dust = Dust::ROW;
    let mut last = 0.0;
    let mut shed = 0;
    for i in 0..=100 {
        let t = i as f32 / 100.0;
        let f = dust.frame(t);
        assert!(f.hidden >= last, "the front never goes back: {t}");
        last = f.hidden;
        let grains = grains_at(&dust, ROW, t);
        shed = shed.max(grains.len());
        // A grain is loose only behind the front: where it came loose from is left of the front, give or take the
        // ragged lean (a share of the row's width) and its own place in its cell.
        let reach = (f.hidden + dust.ragged) * ROW.0 + dust.pitch_for(ROW);
        for g in &grains {
            assert!(
                g.from.0 <= reach,
                "t {t}: a grain from {} past the front {reach}",
                g.from.0
            );
        }
    }
    assert!(shed > 40, "the row sheds a cloud, not a few specks: {shed}");
    assert_eq!(
        dust.frame(dust.sweep).hidden,
        1.0,
        "the row is gone once the front has crossed"
    );
}

#[test]
fn the_grains_drift_right_and_fade() {
    let dust = Dust::ROW;
    let early = grains_at(&dust, ROW, dust.sweep * 0.5);
    assert!(!early.is_empty());
    let moved: f32 = early.iter().map(|g| g.x - g.from.0).sum::<f32>() / early.len() as f32;
    assert!(moved > 2.0, "the dust goes right: {moved}");
    for t in [0.1, 0.3, 0.5, 0.7] {
        for g in grains_at(&dust, ROW, t) {
            assert!((0.0..=1.0).contains(&g.alpha), "{t}: alpha {}", g.alpha);
            assert!(g.size >= 1.0 && g.size <= 3.0, "{t}: size {}", g.size);
            assert!(
                (g.y - g.from.1).abs() <= dust.drift.1 + 0.01,
                "{t}: it drifts, it does not fly"
            );
        }
    }
    let light = |t: f32| {
        grains_at(&dust, ROW, t)
            .iter()
            .map(|g| g.alpha)
            .sum::<f32>()
    };
    let last_out = dust.sweep + dust.life;
    assert!(
        light(last_out - 0.02) < light(dust.sweep),
        "the cloud thins as it goes"
    );
    assert!(
        grains_at(&dust, ROW, last_out + 0.001).is_empty(),
        "every grain is out by sweep + life"
    );
}

#[test]
fn the_rows_space_closes_only_once_the_dust_has_gone() {
    let dust = Dust::ROW;
    let mut last = 1.0;
    for i in 0..=200 {
        let t = i as f32 / 200.0;
        let h = dust.frame(t).height;
        assert!(h <= last, "the space never opens again: {t}");
        last = h;
        if !grains_at(&dust, ROW, t).is_empty() {
            assert_eq!(h, 1.0, "{t}: the space closed under the dust");
        }
    }
    assert!(dust.frame(0.9).height < 1.0 && dust.frame(0.9).height > 0.0);
}

#[test]
fn a_frame_never_sheds_more_than_the_ceiling() {
    // Of: a cost test carries a ceiling on what a frame draws. A grain is one quad (two triangles).
    let dust = Dust::ROW;
    for size in [
        (120.0, 24.0),
        ROW,
        (1280.0, 72.0),
        (2400.0, 400.0),
        (6000.0, 2000.0),
    ] {
        assert!(
            dust.sites(size) <= MAX_GRAINS * 3,
            "{size:?}: {} sites",
            dust.sites(size)
        );
        for i in 0..=40 {
            let t = i as f32 / 40.0;
            let n = grains_at(&dust, size, t).len();
            assert!(n <= MAX_GRAINS, "{size:?} at {t}: {n} grains");
            assert!(
                n * TRIANGLES_PER_GRAIN <= TRIANGLE_BUDGET,
                "{size:?} at {t}: {} triangles",
                n * TRIANGLES_PER_GRAIN
            );
        }
    }
}

#[test]
fn the_same_row_sheds_the_same_dust_and_a_box_of_no_size_sheds_none() {
    let dust = Dust::ROW;
    assert_eq!(grains_at(&dust, ROW, 0.31), grains_at(&dust, ROW, 0.31));
    for size in [
        (0.0, 56.0),
        (560.0, 0.0),
        (f32::NAN, 56.0),
        (-4.0, -4.0),
        (f32::INFINITY, 40.0),
    ] {
        for t in [0.0, 0.2, 0.5, 1.0, f32::NAN] {
            assert!(grains_at(&dust, size, t).is_empty(), "{size:?} at {t}");
        }
    }
    let f = dust.frame(f32::NAN);
    assert_eq!(
        (f.hidden, f.height),
        (0.0, 1.0),
        "a progress that is not a number is the start"
    );
}

#[test]
fn leaving_rows_go_then_come_back_in_the_order_they_went() {
    let mut rows: Leaving<&str> = Leaving::new(1.4);
    assert_eq!(rows.removed(), 0);
    assert!(!rows.moving());
    rows.remove("edge", 10.0, false);
    assert!(rows.moving());
    assert!(rows.hides(&"edge"));
    assert_eq!(rows.progress(&"edge", 10.7), Some(0.5));
    assert_eq!(rows.progress(&"vault", 10.7), None);
    rows.remove("edge", 10.5, false);
    assert_eq!(
        rows.progress(&"edge", 10.7),
        Some(0.5),
        "a second press restarts nothing"
    );
    rows.remove("vault", 11.0, false);
    assert_eq!(rows.removed(), 2);
    rows.settle(11.5);
    assert!(rows.is_gone(&"edge"), "edge's run is over");
    assert!(!rows.is_gone(&"vault") && rows.moving());
    rows.settle(12.5);
    assert!(!rows.moving(), "nothing moves once both have gone");
    assert_eq!(rows.restore(), vec!["edge", "vault"]);
    assert_eq!(rows.removed(), 0);
    assert!(!rows.hides(&"edge"));
}

#[test]
fn a_still_window_lets_a_row_go_at_once_and_restore_takes_back_one_mid_run() {
    let mut rows: Leaving<u32> = Leaving::new(1.4);
    rows.remove(1, 0.0, true);
    assert!(
        rows.is_gone(&1) && !rows.moving(),
        "Reduce Motion: gone at once, no run"
    );
    rows.remove(2, 0.0, false);
    assert_eq!(rows.restore(), vec![1, 2], "a row mid-run comes back too");
    assert!(!rows.moving());
}

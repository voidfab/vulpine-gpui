//! The look hand-overs' rules, with no window: the Feistel order is a permutation, the dissolve reaches every cell
//! exactly once, every kind hides the whole box at the middle and nothing at either end, the clock rests (0 frames)
//! after its duration, and Reduce Motion draws the new look at rest at once.

use std::collections::HashSet;

use super::*;

const BOX: (f32, f32) = (1280.0, 800.0);

fn rgba(r: f32, g: f32, b: f32) -> Rgba {
    Rgba { r, g, b, a: 1.0 }
}

fn palette() -> CoverColors {
    CoverColors {
        from: rgba(0.06, 0.09, 0.16),
        to: rgba(0.97, 0.96, 0.94),
        ink: rgba(0.9, 0.9, 0.9),
    }
}

fn frame(kind: Kind, progress: f32, tick: u32) -> Crossing {
    Crossing {
        kind,
        progress,
        tick,
        pass: Pass::Even,
    }
}

fn area(rects: &[Rect]) -> f32 {
    rects.iter().map(|r| r.w * r.h).sum()
}

/// The square-cell covers (their frames are rectangles).
const MOVING: [Kind; 3] = [Kind::Dissolve, Kind::Pixelize, Kind::Static];
/// Every kind that draws a cover: the square cells and the hexagons.
const COVERS: [Kind; 4] = [Kind::Dissolve, Kind::Pixelize, Kind::Static, Kind::Hexagons];

#[test]
fn the_feistel_order_is_a_permutation_for_any_count() {
    for n in [
        1u32,
        2,
        3,
        5,
        16,
        17,
        255,
        256,
        257,
        1000,
        12_345,
        160 * 100,
    ] {
        for seed in [0u32, 1, SEED] {
            let seen: HashSet<u32> = (0..n).map(|i| feistel(i, n, seed)).collect();
            assert_eq!(
                seen.len(),
                n as usize,
                "n {n} seed {seed}: a place is taken twice"
            );
            assert!(seen.iter().all(|v| *v < n), "n {n}: a place outside 0..n");
        }
    }
    // Not the identity, and not the same order under another seed.
    let a: Vec<u32> = (0..1000).map(|i| feistel(i, 1000, 1)).collect();
    let b: Vec<u32> = (0..1000).map(|i| feistel(i, 1000, 2)).collect();
    assert!(
        a.iter()
            .enumerate()
            .filter(|(i, v)| *i as u32 == **v)
            .count()
            < 20
    );
    assert_ne!(a, b);
}

#[test]
fn the_dissolve_covers_every_cell_exactly_once_and_clears_it() {
    for (size, cell) in [
        (BOX, 8.0),
        (BOX, 4.0),
        ((333.0, 217.0), 8.0),
        ((7.0, 5.0), 8.0),
    ] {
        let plan = Plan::new(Kind::Dissolve, size, cell);
        let (cols, rows) = plan.grid();
        let n = cols * rows;
        const STEPS: u32 = 400;
        for index in (0..n).step_by(if n > 4000 { 7 } else { 1 }) {
            // one stretch of covered frames per cell: it is covered once, stays, and is cleared once
            let covered: Vec<bool> = (0..=STEPS)
                .map(|s| plan.dissolved(index, s as f32 / STEPS as f32))
                .collect();
            let edges = covered.windows(2).filter(|w| w[0] != w[1]).count();
            assert!(
                !covered[0] && !covered[STEPS as usize],
                "cell {index}: covered at an end"
            );
            assert_eq!(
                edges, 2,
                "cell {index} of {n}: covered more than once, or never"
            );
            assert!(
                covered[(STEPS / 2) as usize],
                "cell {index}: not covered at the middle"
            );
        }
        // the share covered is the cover's share, to a cell
        for p in [0.1f32, 0.25, 0.4, 0.6, 0.9] {
            let f = frame(Kind::Dissolve, p, 0);
            let count = (0..n).filter(|i| plan.dissolved(*i, p)).count() as f32;
            assert!(
                (count - f.cover() * n as f32).abs() <= 1.0,
                "{size:?} at {p}: {count} of {n}"
            );
        }
    }
}

#[test]
fn every_kind_hides_the_whole_box_at_the_middle_and_nothing_at_the_ends() {
    let palette = palette();
    for kind in MOVING {
        for cell in kind.cells() {
            for size in [BOX, (1001.0, 643.0), (320.0, 200.0)] {
                let plan = Plan::new(kind, size, cell);
                let mid = plan.rects(&frame(kind, 0.5, 3), &palette);
                assert!(
                    mid.iter().all(|r| r.color.a >= 0.999),
                    "{kind:?}: a see-through cell at the middle"
                );
                // every point of the box is under a rectangle: the rows tile it edge to edge
                let (cols, rows) = plan.grid();
                assert!(
                    area(&mid) >= cols as f32 * rows as f32 * plan.cell() * plan.cell() - 0.5,
                    "{kind:?} {cell} {size:?}"
                );
                let left = mid.iter().map(|r| r.x).fold(f32::MAX, f32::min);
                let right = mid.iter().map(|r| r.x + r.w).fold(f32::MIN, f32::max);
                let top = mid.iter().map(|r| r.y).fold(f32::MAX, f32::min);
                let bottom = mid.iter().map(|r| r.y + r.h).fold(f32::MIN, f32::max);
                assert!(
                    left <= 0.0 && top <= 0.0 && right >= size.0 && bottom >= size.1,
                    "{kind:?} {size:?}"
                );
                // For a cell look: the grid is centred on its box, never laid from the corner
                assert!(
                    ((0.0 - left) - (right - size.0)).abs() <= 1.0,
                    "{kind:?} {size:?}: {left} {right}"
                );
            }
        }
        let plan = Plan::new(kind, BOX, kind.cells()[0]);
        if kind == Kind::Dissolve {
            assert!(plan.rects(&frame(kind, 0.0, 0), &palette).is_empty());
            assert!(plan.rects(&frame(kind, 1.0, 9), &palette).is_empty());
        }
        // little is hidden at the first and the last frame of a 60 Hz run
        for p in [0.02f32, 0.98] {
            let hidden: f32 = plan
                .rects(&frame(kind, p, 1), &palette)
                .iter()
                .map(|r| r.w * r.h * r.color.a)
                .sum();
            assert!(
                hidden < 0.2 * BOX.0 * BOX.1,
                "{kind:?} at {p}: {hidden} px hidden"
            );
        }
    }
    assert!(Plan::new(Kind::None, BOX, 8.0)
        .rects(&frame(Kind::None, 0.5, 0), &palette)
        .is_empty());
}

#[test]
fn the_pixelize_is_twelve_steps_the_same_out_as_in() {
    let steps: Vec<(u32, f32)> = (0..PIXELIZE_STEPS)
        .map(|s| pixelize_step((s as f32 + 0.5) / PIXELIZE_STEPS as f32))
        .collect();
    assert_eq!(steps.len(), 12);
    for s in 0..6 {
        assert_eq!(steps[s], steps[11 - s], "step {s} is not its mirror");
    }
    assert!(
        steps
            .windows(2)
            .take(5)
            .all(|w| w[1].0 >= w[0].0 && w[1].1 > w[0].1),
        "{steps:?}"
    );
    assert_eq!(steps[0].0, 0, "the first blocks are one cell");
    assert_eq!(
        steps[5],
        (3, 1.0),
        "the middle blocks are eight cells, opaque"
    );
    // within a step nothing moves: two frames of one step are the same rectangles
    let plan = Plan::new(Kind::Pixelize, BOX, 8.0);
    let a = plan.rects(&frame(Kind::Pixelize, 0.26, 0), &palette());
    let b = plan.rects(&frame(Kind::Pixelize, 0.30, 5), &palette());
    assert_eq!(a.len(), b.len());
    assert!(a
        .iter()
        .zip(&b)
        .all(|(x, y)| (x.x, x.y, x.w, x.h) == (y.x, y.y, y.w, y.h)));
}

#[test]
fn the_static_redraws_its_grain_by_the_tick_and_only_then() {
    let plan = Plan::new(Kind::Static, BOX, 8.0);
    let palette = palette();
    let a = plan.rects(&frame(Kind::Static, 0.3, 4), &palette);
    assert_eq!(
        a,
        plan.rects(&frame(Kind::Static, 0.3, 4), &palette),
        "one tick, one grain"
    );
    assert_ne!(
        a,
        plan.rects(&frame(Kind::Static, 0.3, 5), &palette),
        "the next tick redraws it"
    );
    // four grey levels between the ground and the ink, no more
    let greys: HashSet<[u32; 3]> = a
        .iter()
        .map(|r| [r.color.r, r.color.g, r.color.b].map(f32::to_bits))
        .collect();
    assert!(
        greys.len() > 1 && greys.len() <= 4,
        "{} levels",
        greys.len()
    );
}

#[test]
fn the_ground_is_the_look_left_then_the_look_shown_with_no_jump_between() {
    let p = palette();
    assert_eq!(ground(&p, 0.0), p.from);
    assert_eq!(
        ground(&p, 0.5),
        p.from,
        "the look left's ground while it is underneath"
    );
    assert_eq!(ground(&p, 0.7), p.to);
    assert_eq!(ground(&p, 1.0), p.to);
    let mut last = ground(&p, 0.5).r;
    for s in 1..=24 {
        let now = ground(&p, 0.5 + 0.2 * s as f32 / 24.0).r;
        assert!(
            now >= last && now - last < 0.08,
            "a jump of {} at step {s}",
            now - last
        );
        last = now;
    }
}

#[test]
fn a_frame_stays_inside_its_budget_of_rectangles() {
    // The cost a frame can have at most: its rectangles (one quad each). 1280 x 800 is the Admin's window.
    let palette = palette();
    for kind in MOVING {
        let plan = Plan::new(kind, BOX, kind.cells()[0]);
        let worst = (0..=60u32)
            .map(|s| {
                plan.rects(&frame(kind, s as f32 / 60.0, s / 2), &palette)
                    .len()
            })
            .max()
            .unwrap_or(0);
        assert!(worst > 0, "{kind:?} drew nothing");
        assert!(worst <= 16_000, "{kind:?}: {worst} rectangles in one frame");
    }
}

#[test]
fn the_first_look_is_drawn_at_rest_and_asks_no_frame() {
    for kind in Kind::ALL {
        let mut h = Handover::new(kind, false);
        assert_eq!(h.drawn(), None);
        h.show(&"flat", 10.0);
        assert_eq!(h.step(10.0), Wake::Idle, "{kind:?}");
        assert_eq!(
            (h.drawn(), h.frame(), h.moving()),
            (Some(&"flat"), None, false)
        );
    }
}

#[test]
fn a_change_covers_the_look_left_swaps_at_the_middle_then_rests_at_0_frames() {
    for kind in COVERS {
        let d = kind.duration();
        // the square cells are under 400 ms; the hexagons' way in and way out are 400 ms each
        let most = if kind == Kind::Hexagons { 0.9 } else { 0.4 };
        assert!(d > 0.1 && d < most, "{kind:?} takes {d} s");
        let mut h = Handover::new(kind, false);
        h.show(&"flat", 0.0);
        h.step(0.0);
        h.show(&"pixel", 1.0);
        assert_eq!(h.step(1.0), Wake::Frame);
        assert_eq!(
            h.drawn(),
            Some(&"flat"),
            "{kind:?}: the look left is under the growing cover"
        );
        let early = h.frame().expect("a frame while it runs");
        assert!(
            early.progress < 0.05 && early.outgoing() && early.cover() < 0.1,
            "{early:?}"
        );
        assert_eq!(h.step(1.0 + d * 0.49), Wake::Frame);
        assert_eq!(h.drawn(), Some(&"flat"));
        assert_eq!(h.step(1.0 + d * 0.51), Wake::Frame);
        assert_eq!(
            h.drawn(),
            Some(&"pixel"),
            "{kind:?}: the new look from the middle on"
        );
        let late = h.frame().expect("a frame while it runs");
        assert!(!late.outgoing() && late.cover() > 0.9, "{late:?}");
        assert!(late.tick >= early.tick);
        // Done: the new look, no cover, and no frame asked from then on.
        assert_eq!(h.step(1.0 + d + 0.001), Wake::Idle);
        assert_eq!(
            (h.drawn(), h.frame(), h.progress()),
            (Some(&"pixel"), None, 1.0)
        );
        for i in 0..60 {
            assert_eq!(h.step(2.0 + f64::from(i) / 60.0), Wake::Idle);
        }
        // The same look again starts nothing.
        h.show(&"pixel", 3.0);
        assert_eq!(h.step(3.0), Wake::Idle);
    }
}

#[test]
fn reduced_motion_draws_the_new_look_at_rest_at_once() {
    for kind in COVERS {
        // Asked for under Reduce Motion: no cover, no frame, the new look.
        let mut h = Handover::new(kind, true);
        h.show(&"flat", 0.0);
        h.show(&"pixel", 1.0);
        assert_eq!(
            h.step(1.0),
            Wake::Idle,
            "{kind:?}: a frame is asked under Reduce Motion"
        );
        assert_eq!(
            (h.drawn(), h.frame(), h.moving()),
            (Some(&"pixel"), None, false),
            "{kind:?}"
        );
        // Turned on while one runs (before the middle, the look left still under the cover): it ends at once.
        let mut h = Handover::new(kind, false);
        h.show(&"flat", 0.0);
        h.show(&"pixel", 1.0);
        h.step(1.0 + kind.duration() * 0.25);
        assert!(h.moving() && h.drawn() == Some(&"flat"));
        h.set_reduce_motion(true);
        assert_eq!(h.step(1.0 + kind.duration() * 0.3), Wake::Idle, "{kind:?}");
        assert_eq!((h.drawn(), h.frame()), (Some(&"pixel"), None), "{kind:?}");
    }
}

#[test]
fn picking_another_kind_mid_flight_ends_the_one_that_runs() {
    let mut h = Handover::new(Kind::Static, false);
    h.show(&"flat", 0.0);
    h.show(&"pixel", 1.0);
    h.step(1.1);
    assert!(h.moving());
    h.set_kind(Kind::None);
    assert_eq!(h.step(1.11), Wake::Idle);
    assert_eq!(h.drawn(), Some(&"pixel"));
}

#[test]
fn a_change_during_a_change_never_shows_a_look_nobody_saw() {
    let kind = Kind::Dissolve;
    let d = kind.duration();
    // While the cover grows: the target is renamed, the clock and the look underneath stay.
    let mut h = Handover::new(kind, false);
    h.show(&"flat", 0.0);
    h.show(&"pixel", 1.0);
    h.step(1.0 + d * 0.3);
    let before = h.progress();
    h.show(&"ascii", 1.0 + d * 0.3);
    h.step(1.0 + d * 0.3);
    assert_eq!((h.drawn(), h.progress()), (Some(&"flat"), before));
    h.step(1.0 + d + 0.001);
    assert_eq!((h.drawn(), h.moving()), (Some(&"ascii"), false));
    // While it withdraws: it turns around from the coverage it has, over the look it was showing.
    let mut h = Handover::new(kind, false);
    h.show(&"flat", 0.0);
    h.show(&"pixel", 1.0);
    h.step(1.0 + d * 0.8);
    let cover = h.frame().expect("running").cover();
    h.show(&"ascii", 1.0 + d * 0.8);
    h.step(1.0 + d * 0.8);
    let turned = h.frame().expect("running");
    assert!(
        (turned.cover() - cover).abs() < 0.01,
        "{cover} then {}",
        turned.cover()
    );
    assert_eq!(h.drawn(), Some(&"pixel"));
    assert_eq!(h.step(1.0 + d * 0.8 + d), Wake::Idle);
    assert_eq!(h.drawn(), Some(&"ascii"));
}

#[test]
fn a_kind_has_a_word_a_key_and_two_cell_sizes() {
    for kind in Kind::ALL {
        assert_eq!(Kind::from_key(kind.key()), Some(kind));
        assert!(!kind.word().is_empty());
    }
    assert_eq!(
        Kind::default().key(),
        "none",
        "a look change is an instant swap until another is picked"
    );
    assert_eq!(Kind::from_key("wipe"), None);
    for kind in Kind::ALL {
        assert_eq!(
            kind.covers(),
            COVERS.contains(&kind),
            "{kind:?}: none draws no cover"
        );
    }
    for kind in COVERS {
        let [first, second] = kind.cells();
        assert!(first >= 4.0 && second >= 4.0 && first != second);
    }
}

#[test]
fn a_cover_keeps_its_plan_until_the_box_the_kind_or_the_cell_changes() {
    let mut cover = Cover::default();
    let p = palette();
    let f = frame(Kind::Dissolve, 0.3, 0);
    let a = cover.rects(&f, BOX, 8.0, &p);
    assert_eq!(a, cover.rects(&f, BOX, 8.0, &p));
    assert_ne!(a.len(), cover.rects(&f, BOX, 4.0, &p).len());
    assert!(!cover
        .rects(&frame(Kind::Static, 0.3, 0), BOX, 8.0, &p)
        .is_empty());
    cover.clear();
    assert_eq!(a, cover.rects(&f, BOX, 8.0, &p));
}

/// A kind by its key (a key no build knows fails the test that asks for it).
fn kind(key: &str) -> Kind {
    Kind::from_key(key).unwrap_or_else(|| panic!("no kind is keyed {key:?}"))
}

#[test]
fn none_is_the_default_and_swaps_the_look_at_once() {
    // A window nobody picked a look change for swaps at once: no cover, no fade, no frame.
    let none = kind("none");
    assert_eq!(Kind::default(), none);
    assert_eq!(
        Kind::ALL[0],
        none,
        "the picker leads with what a window does unasked"
    );
    assert_eq!(none.duration(), 0.0);
    let mut h = Handover::new(Kind::default(), false);
    h.show(&"flat", 0.0);
    assert_eq!(h.step(0.0), Wake::Idle);
    h.show(&"pixel", 1.0);
    assert_eq!(h.step(1.0), Wake::Idle, "an instant swap asks no frame");
    assert_eq!(
        (h.drawn(), h.frame(), h.moving()),
        (Some(&"pixel"), None, false)
    );
    // The fade is no longer a pick; a key kept by an older build is no kind (the host reads it as none), and the picker
    // offers five.
    assert_eq!(Kind::from_key("fade"), None);
    assert_eq!(Kind::ALL.len(), 5);
}

#[test]
fn hexagons_is_a_pick_on_the_same_clock() {
    let hexagons = kind("hexagons");
    let d = hexagons.duration();
    assert!((0.25..=0.9).contains(&d), "the hexagons take {d} s");
    let mut h = Handover::new(hexagons, false);
    h.show(&"flat", 0.0);
    assert_eq!(h.step(0.0), Wake::Idle);
    h.show(&"pixel", 1.0);
    assert_eq!(h.step(1.0), Wake::Frame);
    assert_eq!(h.step(1.0 + d * 0.49), Wake::Frame);
    assert_eq!(
        h.drawn(),
        Some(&"flat"),
        "the look left is under the growing cover"
    );
    assert_eq!(h.step(1.0 + d * 0.51), Wake::Frame);
    assert_eq!(h.drawn(), Some(&"pixel"));
    assert_eq!(h.step(1.0 + d + 0.001), Wake::Idle);
    assert_eq!((h.drawn(), h.frame()), (Some(&"pixel"), None));
    for i in 0..60 {
        assert_eq!(h.step(2.0 + f64::from(i) / 60.0), Wake::Idle);
    }
    // Reduce Motion: the new look at rest at once.
    let mut h = Handover::new(hexagons, true);
    h.show(&"flat", 0.0);
    h.show(&"pixel", 1.0);
    assert_eq!(h.step(1.0), Wake::Idle);
    assert_eq!((h.drawn(), h.frame()), (Some(&"pixel"), None));
}

fn hex_cells(size: (f32, f32), cell: f32) -> usize {
    crate::hex_cover::plan(size, cell, None).cells().len()
}

#[test]
fn the_hexagons_hide_the_whole_box_through_the_middle_and_nothing_at_the_ends() {
    let palette = palette();
    for cell in Kind::Hexagons.cells() {
        for size in [BOX, (1001.0, 643.0), (320.0, 200.0)] {
            let n = hex_cells(size, cell);
            let mut cover = Cover::default();
            let mut at = |p: f32| cover.drawn(&frame(Kind::Hexagons, p, 0), size, cell, &palette);
            // Whole at the middle and for the hold either side of it: every cell a ground hexagon (a fan of four
            // triangles), opaque, no marks. Two frames at 60 Hz fit inside the hold.
            for p in [0.5 - HEX_HOLD * 0.9, 0.48, 0.5, 0.52, 0.5 + HEX_HOLD * 0.9] {
                let mid = at(p);
                assert!(mid.rects.is_empty());
                assert_eq!(mid.tris[0].triangles(), n * 4, "{size:?} at {p}");
                assert_eq!(
                    mid.tris[1].triangles(),
                    0,
                    "marks under a whole cover at {p}"
                );
                assert!(mid.tris[0].fills.values().all(|(c, _)| c.a >= 0.999));
            }
            assert!(
                f64::from(HEX_HOLD) * Kind::Hexagons.duration() >= 2.0 / 60.0,
                "the hold is shorter than two frames"
            );
            // Nothing at either end, and the cover only grows to the middle and only shrinks after it.
            assert!(at(0.0).is_empty() && at(1.0).is_empty());
            let covered: Vec<usize> = (0..=40)
                .map(|s| at(s as f32 / 40.0).tris[0].triangles())
                .collect();
            assert!(
                covered[..=20].windows(2).all(|w| w[0] <= w[1]),
                "{covered:?}"
            );
            assert!(
                covered[20..].windows(2).all(|w| w[0] >= w[1]),
                "{covered:?}"
            );
            // The boundary carries the setup window's marks while the cover moves.
            assert!(at(0.25).tris[1].triangles() > 0 && at(0.75).tris[1].triangles() > 0);
        }
    }
}

#[test]
fn the_hexagons_are_the_setup_windows_cover() {
    // One implementation: the frame the hand-over draws is hex_cover's, cell for cell.
    let (palette, size) = (palette(), BOX);
    let cell = Kind::Hexagons.cells()[0];
    assert_eq!(cell, crate::hex_cover::CELL, "the setup window's cell");
    let plan = crate::hex_cover::plan(size, cell, None);
    let mut cover = Cover::default();
    for p in [0.2f32, 0.4, 0.6, 0.85] {
        let (shown, direction) = hexagons_step(p);
        let want = crate::hex_cover::cells(
            &plan,
            &crate::hex_cover::frame_at(&plan, shown, direction, Ease::Linear),
            ground(&palette, p),
        );
        let got = cover.drawn(&frame(Kind::Hexagons, p, 0), size, cell, &palette);
        assert_eq!(got.tris, vec![want.cover, want.marks], "at {p}");
    }
    assert_eq!(hexagons_step(0.0), (1.0, Direction::Hide));
    assert_eq!(hexagons_step(1.0), (1.0, Direction::Reveal));
    assert_eq!(hexagons_step(0.5).0, 0.0);
}

#[test]
fn a_hexagon_frame_stays_inside_its_budget() {
    // What a frame can cost at most: its triangles and its draws (a path per color). 1280 x 800 is the Admin's
    // window.
    let palette = palette();
    for cell in Kind::Hexagons.cells() {
        let mut cover = Cover::default();
        let (mut triangles, mut draws) = (0, 0);
        for s in 0..=60u32 {
            let d = cover.drawn(
                &frame(Kind::Hexagons, s as f32 / 60.0, 0),
                BOX,
                cell,
                &palette,
            );
            triangles = triangles.max(d.triangles());
            draws = draws.max(d.draws());
        }
        assert!(triangles > 0, "the hexagons drew nothing");
        assert!(
            triangles <= 64_000,
            "{cell}: {triangles} triangles in one frame"
        );
        assert!(draws <= 96, "{cell}: {draws} draws in one frame");
    }
}

#[test]
fn a_cover_draws_rectangles_or_hexagons_never_both() {
    let p = palette();
    let mut cover = Cover::default();
    let squares = cover.drawn(&frame(Kind::Dissolve, 0.3, 0), BOX, 8.0, &p);
    assert!(!squares.rects.is_empty() && squares.tris.is_empty());
    assert_eq!(squares.draws(), squares.rects.len());
    let hexagons = cover.drawn(&frame(Kind::Hexagons, 0.3, 0), BOX, 22.0, &p);
    assert!(hexagons.rects.is_empty() && hexagons.triangles() > 0);
    assert!(cover
        .rects(&frame(Kind::Hexagons, 0.3, 0), BOX, 22.0, &p)
        .is_empty());
    assert!(cover
        .drawn(&frame(Kind::None, 0.5, 0), BOX, 8.0, &p)
        .is_empty());
}

/// The dissolve's order is a cellfx shape; unasked it is the Feistel order it always was.
#[test]
fn the_dissolve_keeps_its_feistel_order_unless_a_shape_is_picked() {
    use vulpine_gpui_motion::cellfx::Spread;
    for (size, cell) in [(BOX, 8.0), ((333.0, 217.0), 8.0), ((7.0, 5.0), 8.0)] {
        let plan = Plan::new(Kind::Dissolve, size, cell);
        let (cols, rows) = plan.grid();
        let n = cols * rows;
        let feistel_ranks: Vec<u32> = (0..n).map(|i| feistel(i, n, SEED)).collect();
        assert_eq!(
            plan.ranks, feistel_ranks,
            "{size:?}: the look order, unchanged"
        );
        assert_eq!(plan.order(), DISSOLVE_ORDER);
        // a radial dissolve: still every cell exactly once, the middle before a corner
        let radial = Plan::ordered(Kind::Dissolve, Pass::Even, size, cell, Spread::radial());
        let seen: HashSet<u32> = radial.ranks.iter().copied().collect();
        assert_eq!(seen.len(), n as usize, "{size:?}: a permutation");
        let middle = (rows / 2) * cols + cols / 2;
        if n > 4 {
            assert!(radial.ranks[middle as usize] < radial.ranks[0], "{size:?}");
            assert_ne!(radial.ranks, feistel_ranks);
        }
    }
    // the directed passes lean the picked order as they lean the Feistel one
    let forward = Plan::for_pass(Kind::Dissolve, Pass::Forward, BOX, 8.0);
    let spiral = Plan::ordered(Kind::Dissolve, Pass::Forward, BOX, 8.0, Spread::spiral());
    assert_eq!(forward.order(), DISSOLVE_ORDER);
    assert_ne!(forward.ranks, spiral.ranks);
}

#[test]
fn a_cover_redraws_its_plan_when_its_order_changes() {
    use vulpine_gpui_motion::cellfx::Spread;
    let mut cover = Cover::default();
    let f = frame(Kind::Dissolve, 0.3, 0);
    let shuffled = cover.rects(&f, BOX, 8.0, &palette());
    assert_eq!(cover.order(), DISSOLVE_ORDER);
    cover.set_order(Spread::diamond());
    let diamond = cover.rects(&f, BOX, 8.0, &palette());
    assert_ne!(shuffled, diamond, "the diamond order covers other cells");
    // the same share of the box either way, to a row of cells
    assert!((area(&shuffled) - area(&diamond)).abs() <= 8.0 * BOX.0);
}

/// The datamosh is a sixth kind for a host that holds its picture: named, on the same clock, and drawn by
/// vulpine-gpui-looks' pass, never as a cover here. A host without the texture offers the five it always did.
#[test]
fn the_datamosh_is_a_kind_for_a_host_that_holds_its_picture() {
    assert_eq!(Kind::ALL.len(), 5, "the cell covers' picker is unchanged");
    assert!(!Kind::ALL.contains(&Kind::Mosh));
    assert_eq!(&Kind::WITH_PICTURE[..5], &Kind::ALL[..]);
    assert_eq!(Kind::WITH_PICTURE[5], Kind::Mosh);
    assert_eq!(Kind::from_key("mosh"), Some(Kind::Mosh));
    assert_eq!(Kind::Mosh.word(), "Datamosh");
    for kind in Kind::WITH_PICTURE {
        assert_eq!(kind.reads_picture(), kind == Kind::Mosh, "{kind:?}");
        assert_eq!(kind.mosh(16.0).is_some(), kind == Kind::Mosh, "{kind:?}");
    }
    assert_eq!(
        Kind::Mosh.mosh(Kind::Mosh.cells()[0]),
        Some(vulpine_gpui_looks::mosh::Mosh::HANDOVER)
    );
    assert_eq!(Kind::Mosh.mosh(8.0).map(|m| m.block), Some(8));
    let d = Kind::Mosh.duration();
    assert_eq!(d, vulpine_gpui_looks::mosh::DURATION);
    let mut h = Handover::new(Kind::Mosh, false);
    h.show(&"flat", 0.0);
    h.show(&"pixel", 1.0);
    assert_eq!(h.step(1.0 + d * 0.5), Wake::Frame, "the clock runs");
    let f = h.frame().expect("a frame in flight");
    let mut cover = Cover::default();
    assert!(
        cover
            .drawn(&f, BOX, Kind::Mosh.cells()[0], &palette())
            .is_empty(),
        "no cover: the host's pass draws the mosh"
    );
    assert_eq!(
        h.step(1.0 + d + 0.01),
        Wake::Idle,
        "and rests after its duration"
    );
}

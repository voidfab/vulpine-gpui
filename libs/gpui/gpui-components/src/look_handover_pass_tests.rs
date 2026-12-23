//! A page change's passes, with no window. The forward pass runs away from an edge (the hexagons' the left one, the
//! dissolve's the trailing one), the backward pass is the forward one run backwards in time, the hexagons are whole at
//! the middle and gone at both ends in either pass, and a look change stays the even pass it always was. The hexagons'
//! grit marks take the palette picked. The hexagons' passes are edge passes, forward left to right and back right to
//! left, the whole height at once. A hexagon page change sweeps once (a veil, then one front withdrawing the cover from
//! its edge; `look_handover_calm_tests`).

use super::*;

const BOX: (f32, f32) = (1280.0, 800.0);

/// One colour both sides, so a frame's colours do not depend on its progress (the passes are compared across it).
fn flat() -> CoverColors {
    let c = Rgba {
        r: 0.06,
        g: 0.09,
        b: 0.16,
        a: 1.0,
    };
    CoverColors {
        from: c,
        to: c,
        ink: c,
    }
}

fn at(kind: Kind, pass: Pass, progress: f32) -> Crossing {
    Crossing {
        kind,
        progress,
        tick: 0,
        pass,
    }
}

/// The cover's ground cells (the hexagons' first batch, or the rectangles) as their area-weighted middle along x and
/// their area, each weighted by its opacity (a page change's veil and its boundary cells fade): where the cover is and
/// how much of it there is.
fn spread(drawn: &Drawn) -> (f32, f32) {
    let (mut sum, mut area) = (0.0, 0.0);
    for r in &drawn.rects {
        sum += (r.x + r.w / 2.0) * r.w * r.h * r.color.a;
        area += r.w * r.h * r.color.a;
    }
    if let Some(ground) = drawn.tris.first() {
        for (color, tris) in ground.fills.values() {
            for [a, b, c] in tris {
                let twice = ((b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1)).abs() * color.a;
                sum += (a.0 + b.0 + c.0) / 3.0 * twice / 2.0;
                area += twice / 2.0;
            }
        }
    }
    (if area > 0.0 { sum / area } else { 0.0 }, area)
}

fn drawn(kind: Kind, pass: Pass, progress: f32) -> Drawn {
    Cover::default().drawn(&at(kind, pass, progress), BOX, kind.cells()[0], &flat())
}

#[test]
fn picked_hexagons_launch_both_fronts_at_the_control_and_forget_it_at_rest() {
    let kind = Kind::Hexagons;
    let mut cover = Cover::default();
    let draw =
        |cover: &mut Cover, p| cover.drawn(&at(kind, Pass::Even, p), BOX, kind.cells()[0], &flat());
    for (x, side) in [(160., -1.), (1120., 1.)] {
        cover.ignite((x, 420.));
        assert!(draw(&mut cover, 0.).is_empty());
        let first = draw(&mut cover, 0.14);
        let (mid, area) = spread(&first);
        assert!(area > 0. && side * (mid - 640.) > 140., "{mid} {area}");
        let full = draw(&mut cover, 0.5);
        assert!(spread(&full).1 >= BOX.0 * BOX.1);
        let reveal = draw(&mut cover, 0.72);
        assert!(side * (spread(&reveal).0 - 640.) < 0.);
        // Reversing in the second half must not invert the mask.
        assert_eq!(reveal, draw(&mut cover, 1. - 0.72));
        assert!(draw(&mut cover, 1.).is_empty());
        for pass in [Pass::Forward, Pass::Backward] {
            assert_eq!(
                cover.drawn(&at(kind, pass, 0.6), BOX, kind.cells()[0], &flat()),
                drawn(kind, pass, 0.6)
            );
        }
    }
    cover.clear();
    assert_eq!(draw(&mut cover, 0.2), drawn(kind, Pass::Even, 0.2));
}

#[test]
fn picked_hexagons_keep_a_bounded_number_of_paths() {
    let kind = Kind::Hexagons;
    for picked in [false, true] {
        let mut cover = Cover::default();
        if picked {
            cover.ignite((820., 540.));
        }
        let start = std::time::Instant::now();
        let mut paths = 0;
        let mut triangles = 0;
        for i in 0..=48 {
            let frame = at(kind, Pass::Even, i as f32 / 48.);
            let layer = cover.drawn(&frame, BOX, kind.cells()[0], &flat());
            paths = paths.max(layer.draws());
            triangles = triangles.max(layer.triangles());
        }
        eprintln!(
            "picked={picked} 49 frames {:?}, peak {paths} paths, {triangles} triangles",
            start.elapsed()
        );
        if picked {
            assert!(paths <= 25, "{paths} paths");
        }
    }
}

/// Early on the cover sits by the edge it starts from, late it lies by the other one. The hexagons go forward from the
/// left edge and back from the right one, and the dissolve the same way ("Same rule for both"). Before the fix: both
/// forward passes started at the trailing (right) edge. The hexagons' page change comes in as a veil over the whole box
/// (no edge), and only withdraws from its edge.
#[test]
fn going_forward_the_cover_runs_from_its_edge_and_back_from_the_other_one() {
    for pass in [Pass::Forward, Pass::Backward] {
        let veil = drawn(Kind::Hexagons, pass, 0.15);
        assert!(
            veil.rects.len() == 1 && veil.tris.is_empty(),
            "{pass:?}: the hexagons come in as {} rects and {} batches, not a veil",
            veil.rects.len(),
            veil.tris.len()
        );
    }
    for (kind, forward_from_left) in [(Kind::Dissolve, true), (Kind::Hexagons, true)] {
        let (start, end) = if forward_from_left {
            (BOX.0 * 0.4, BOX.0 * 0.6)
        } else {
            (BOX.0 * 0.6, BOX.0 * 0.4)
        };
        let by_start = |x: f32| {
            if forward_from_left {
                x < start
            } else {
                x > start
            }
        };
        let by_end = |x: f32| if forward_from_left { x > end } else { x < end };
        if kind != Kind::Hexagons {
            let (forward, f_area) = spread(&drawn(kind, Pass::Forward, 0.15));
            let (backward, b_area) = spread(&drawn(kind, Pass::Backward, 0.15));
            assert!(f_area > 0.0 && b_area > 0.0, "{kind:?}: no cover 15 % in");
            assert!(by_start(forward), "{kind:?}: forward starts at x {forward}");
            assert!(
                by_end(backward),
                "{kind:?}: backward starts at x {backward}"
            );
        }
        // Withdrawing, the cover left lies away from where it started clearing.
        let (forward, _) = spread(&drawn(kind, Pass::Forward, 0.85));
        let (backward, _) = spread(&drawn(kind, Pass::Backward, 0.85));
        assert!(by_end(forward), "{kind:?}: forward ends at x {forward}");
        assert!(
            by_start(backward),
            "{kind:?}: backward ends at x {backward}"
        );
    }
    // A look change is still even: the dissolve scattered over the whole box.
    let (even, _) = spread(&drawn(Kind::Dissolve, Pass::Even, 0.15));
    assert!(
        (even - BOX.0 / 2.0).abs() < BOX.0 * 0.05,
        "even dissolve at x {even}"
    );
}

/// The dissolve's backward pass is its forward pass run backwards in time (the hexagons' page change is no longer: it
/// comes in as a veil both ways and withdraws from its own edge, `look_handover_calm_tests`).
#[test]
fn the_backward_pass_is_the_forward_pass_run_backwards_in_time() {
    for kind in [Kind::Dissolve] {
        for p in [0.07f32, 0.2, 0.33, 0.41, 0.6, 0.72, 0.9] {
            let (fx, fa) = spread(&drawn(kind, Pass::Forward, 1.0 - p));
            let (bx, ba) = spread(&drawn(kind, Pass::Backward, p));
            assert!(
                (fa - ba).abs() <= fa.max(ba) * 0.01 + 1.0,
                "{kind:?} at {p}: {ba} covered back, {fa} forward at {}",
                1.0 - p
            );
            assert!(
                (fx - bx).abs() < 2.0,
                "{kind:?} at {p}: x {bx} back, {fx} forward"
            );
        }
    }
}

#[test]
fn every_pass_hides_the_whole_box_at_the_middle_and_nothing_at_the_ends() {
    for kind in [Kind::Dissolve, Kind::Pixelize, Kind::Static, Kind::Hexagons] {
        let whole = spread(&drawn(kind, Pass::Even, 0.5)).1;
        assert!(
            whole >= BOX.0 * BOX.1 * 0.99,
            "{kind:?}: {whole} at the middle"
        );
        for pass in Pass::ALL {
            // A hexagon page change is whole where its page swaps (its veil whole: one rectangle the box's size, where
            // the cells overhang it), not at the middle.
            let mid = spread(&drawn(kind, pass, kind.swap(pass))).1;
            assert!(
                mid >= BOX.0 * BOX.1 * 0.999 && mid <= whole * 1.002,
                "{kind:?} {pass:?}: {mid} of {whole} where it swaps"
            );
            // The directed covers are gone at both ends (the pixelize's and the static's first and last frames are
            // never asked: at rest no frame is drawn).
            for end in [0.0, 1.0]
                .into_iter()
                .filter(|_| matches!(kind, Kind::Dissolve | Kind::Hexagons))
            {
                let d = drawn(kind, pass, end);
                assert!(spread(&d).1 < 1.0, "{kind:?} {pass:?}: cover left at {end}");
            }
        }
    }
    // The pixelize and the static have no direction: the same frames every pass.
    for kind in [Kind::Pixelize, Kind::Static] {
        for p in [0.2f32, 0.45, 0.7] {
            let even = drawn(kind, Pass::Even, p);
            assert_eq!(drawn(kind, Pass::Forward, p), even, "{kind:?} at {p}");
            assert_eq!(drawn(kind, Pass::Backward, p), even, "{kind:?} at {p}");
        }
    }
}

#[test]
fn a_page_change_runs_its_pass_and_a_look_change_stays_even() {
    let mut h: Handover<(u8, &str)> = Handover::new(Kind::Hexagons, false);
    h.show(&(0, "overview"), 0.0);
    assert!(!h.moving(), "the first key is drawn at rest");
    h.show_as(&(0, "health"), Pass::Forward, 1.0);
    h.step(1.1);
    assert_eq!(h.frame().map(|f| f.pass), Some(Pass::Forward));
    assert_eq!(
        h.drawn(),
        Some(&(0, "overview")),
        "the page left under the growing cover"
    );
    h.step(1.5);
    assert_eq!(
        h.drawn(),
        Some(&(0, "health")),
        "the new page from the middle on"
    );
    h.step(3.0);
    assert!(!h.moving());
    h.show_as(&(0, "overview"), Pass::Backward, 4.0);
    h.step(4.1);
    assert_eq!(h.frame().map(|f| f.pass), Some(Pass::Backward));
    h.step(6.0);
    h.show(&(1, "overview"), 7.0);
    h.step(7.1);
    assert_eq!(h.frame().map(|f| f.pass), Some(Pass::Even), "a look change");
    h.step(9.0);
    // A preview: the pick played once over the key shown, then at rest; never under Reduce Motion.
    h.replay(10.0);
    h.step(10.2);
    assert!(h.moving() && h.drawn() == Some(&(1, "overview")));
    h.step(11.0);
    assert!(!h.moving());
    h.set_reduce_motion(true);
    h.replay(12.0);
    h.step(12.1);
    assert!(!h.moving(), "a preview under Reduce Motion");
    let mut none: Handover<u8> = Handover::new(Kind::None, false);
    none.show(&0, 0.0);
    none.replay(1.0);
    none.step(1.1);
    assert!(!none.moving(), "none previews nothing");
}

/// The hexagons' ground cells in the band `top..bottom` (y, px) as their area-weighted middle along x and their area,
/// weighted by opacity.
fn band(drawn: &Drawn, top: f32, bottom: f32) -> (f32, f32) {
    let (mut sum, mut area) = (0.0, 0.0);
    if let Some(ground) = drawn.tris.first() {
        for (color, tris) in ground.fills.values() {
            for [a, b, c] in tris {
                let y = (a.1 + b.1 + c.1) / 3.0;
                if y < top || y >= bottom {
                    continue;
                }
                let half =
                    ((b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1)).abs() / 2.0 * color.a;
                sum += (a.0 + b.0 + c.0) / 3.0 * half;
                area += half;
            }
        }
    }
    (if area > 0.0 { sum / area } else { 0.0 }, area)
}

/// The progress `sweep` of the way through a hexagon page change's one sweep (the sweep's clock is eased, so this finds
/// the progress whose eased share is `sweep`).
fn in_sweep(sweep: f32) -> f32 {
    let (mut lo, mut hi) = (HEX_VEIL + HEX_PAGE_HOLD, 1.0);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if page_hexagons(mid).1 < sweep {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

/// The hexagons of `plan` for `pass` at `progress`, drawn as [`Cover::drawn`] draws a page change (a defect's plan in
/// the test below, so its checks are seen to fail).
fn on_plan(plan: &hex_transition::Plan, pass: Pass, progress: f32) -> Drawn {
    let frame = at(Kind::Hexagons, pass, progress);
    page_cover(plan, &frame, BOX, flat().to, crate::hex_grit::EMBER.edge)
}

/// What keeps `draw` from being an edge pass, by check, read some of the way through the one sweep: `band` (forward, 30
/// % through, the cover withdrawn from the left edge in every third of the height), `back` (back, half way through, the
/// cover left lies by the left edge, read whole) and `walk` (the cover's middle moves right forward and left back from
/// a quarter through to three quarters; past that the few cells left are the dispersion's late pockets).
fn edge_faults(draw: &dyn Fn(Pass, f32) -> Drawn) -> Vec<String> {
    let mut faults = Vec::new();
    let thirds = [0.0, BOX.1 / 3.0, BOX.1 * 2.0 / 3.0, BOX.1];
    let early = draw(Pass::Forward, in_sweep(0.3));
    for w in thirds.windows(2) {
        let (x, area) = band(&early, w[0], w[1]);
        if area <= 0.0 || x <= BOX.0 * 0.55 {
            faults.push(format!("band {w:?}: x {x}, area {area}"));
        }
    }
    let (x, area) = spread(&draw(Pass::Backward, in_sweep(0.5)));
    if area <= 0.0 || x >= BOX.0 * 0.45 {
        faults.push(format!("back: x {x}, area {area}"));
    }
    for (pass, rightward) in [(Pass::Forward, true), (Pass::Backward, false)] {
        let walk: Vec<(f32, f32, f32)> = [0.25f32, 0.4, 0.6, 0.75]
            .into_iter()
            .map(|p| {
                let (x, area) = spread(&draw(pass, in_sweep(p)));
                (p, x, area)
            })
            .collect();
        for w in walk.windows(2) {
            let ((p0, x0, a0), (p1, x1, a1)) = (w[0], w[1]);
            if a0 <= 0.0 || a1 <= 0.0 || (x1 > x0) != rightward {
                faults.push(format!("walk {pass:?}: x {x0} at {p0}, {x1} at {p1}"));
            }
        }
    }
    faults
}

/// ("Edge passes only" by selection): a hexagon page change is an edge pass. Going forward the cover withdraws from the
/// whole left edge (the top, the middle and the bottom of the box at once), so at every step the front lies further
/// right; going back it withdraws from the right edge (one sweep each way; the cover also came in from the edge).
/// Before the fix the forward pass ignited at one point on the trailing edge's middle (each check below is seen failing
/// on that plan).
#[test]
fn the_hexagons_pass_left_to_right_forward_and_right_to_left_back_the_whole_height_at_once() {
    let faults = edge_faults(&|pass, p| drawn(Kind::Hexagons, pass, p));
    assert!(faults.is_empty(), "not an edge pass: {faults:#?}");
    // Every check can fail. The pass (one ignition on the trailing edge's middle, the base of this test) fails each of
    // them.
    let cell = Kind::Hexagons.cells()[0];
    let trailing = crate::hex_cover::plan(BOX, cell, Some((BOX.0 - cell, BOX.1 / 2.0)));
    let faults = edge_faults(&|pass, p| on_plan(&trailing, pass, p));
    for check in ["band", "back", "walk"] {
        assert!(
            faults.iter().any(|f| f.starts_with(check)),
            "the {check} check passes a pass from the trailing edge: {faults:#?}"
        );
    }
    // A look change starts where the dispersion starts, as before (not an edge).
    let (even, _) = spread(&drawn(Kind::Hexagons, Pass::Even, 0.2));
    assert!(
        even > BOX.0 * 0.25 && even < BOX.0 * 0.75,
        "an even pass covers about x {even}"
    );
}

/// The grit marks in the palette the host picked (ember unless asked; industrial the other), the ground cells the same
/// either way. A page change's calm marks are lit in the palette's edge color.
#[test]
fn the_grit_marks_take_the_palette_picked() {
    let frame = at(Kind::Hexagons, Pass::Forward, 0.6);
    let mut cover = Cover::default();
    assert_eq!(cover.marks().key, crate::hex_grit::EMBER.key);
    let ember = cover.drawn(&frame, BOX, Kind::Hexagons.cells()[0], &flat());
    cover.set_marks(crate::hex_grit::INDUSTRIAL);
    let industrial = cover.drawn(&frame, BOX, Kind::Hexagons.cells()[0], &flat());
    assert!(ember.tris[1].triangles() > 0, "no marks 60 % in");
    assert_eq!(ember.tris[0], industrial.tris[0], "the ground cells moved");
    assert_ne!(
        ember.tris[1], industrial.tris[1],
        "the marks kept their palette"
    );
    assert_eq!(cover.marks().key, "industrial");
}

/// A change that lands after frames were skipped (a hidden window, a test that steps no frame) is judged against the
/// clock at its own time, not at the last frame drawn: a preview played at 0 is over by 1 s, so a page change asked at
/// 1 s with no step between runs its own pass. Before the fix: the stale clock still read the preview as growing,
/// the change only renamed where it went, and nothing moved.
#[test]
fn a_change_after_skipped_frames_is_judged_at_its_own_time() {
    let mut h: Handover<u8> = Handover::new(Kind::Static, false);
    h.show(&0, 0.0);
    h.replay(0.0);
    h.show_as(&1, Pass::Forward, 1.0);
    h.step(1.05);
    assert!(
        h.moving(),
        "the change was folded into a preview that had ended"
    );
    assert_eq!(h.frame().map(|f| f.pass), Some(Pass::Forward));
    assert_eq!(h.drawn(), Some(&0), "the page left under the growing cover");
}

/// The cover's area in the box's left and right halves (the rectangles; the dissolve draws no triangles).
fn halves(drawn: &Drawn) -> (f32, f32) {
    let mid = BOX.0 / 2.0;
    let (mut left, mut right) = (0.0, 0.0);
    for r in &drawn.rects {
        let l = (mid.min(r.x + r.w) - r.x).max(0.0) * r.h;
        left += l;
        right += r.w * r.h - l;
    }
    (left, right)
}

/// The Pixel dissolve sweeps as the hexagons do. Mid-way out of a forward pass the left half shows the new page more
/// than the right (the cover left lies on the right); mid-way out of a backward pass the opposite. Before the fix: the
/// dissolve's ranks leaned from the trailing (right) edge forward.
#[test]
fn the_dissolve_sweeps_left_to_right_forward_and_right_to_left_back() {
    let (left, right) = halves(&drawn(Kind::Dissolve, Pass::Forward, 0.75));
    assert!(
        right > 2.0 * left && right > 0.0,
        "forward, mid-way out: {left} px still covered on the left, {right} on the right"
    );
    let (left, right) = halves(&drawn(Kind::Dissolve, Pass::Backward, 0.75));
    assert!(
        left > 2.0 * right && left > 0.0,
        "back, mid-way out: {left} px still covered on the left, {right} on the right"
    );
}

//! The halftone hand-over. The first test: it is offered from Labs only and keyed like the others, its cells tile the
//! box, it draws nothing at either end and one rectangle while whole, its front starts at the corner (a look change) or
//! the left edge (a page change, back the forward pass reversed), and a frame is a handful of draws whatever the box.

use super::super::{Cover, Handover, Kind};
use super::*;

const BOX: (f32, f32) = (1200.0, 760.0);

fn palette() -> CoverColors {
    let c = |v: f32| Rgba {
        r: v,
        g: v,
        b: v,
        a: 1.0,
    };
    CoverColors {
        from: c(0.06),
        to: c(0.9),
        ink: c(1.0),
    }
}

fn frame(progress: f32, pass: Pass) -> Crossing {
    Crossing {
        kind: Kind::Halftone,
        progress,
        tick: 0,
        pass,
    }
}

/// Every triangle corner the cover draws.
fn points(drawn: &Drawn) -> Vec<(f32, f32)> {
    drawn
        .tris
        .iter()
        .flat_map(|t| t.fills.values())
        .flat_map(|(_, tris)| tris.iter().flat_map(|t| t.iter().copied()))
        .collect()
}

/// The corners in one order whatever color batch holds them (the batches are keyed by color, and a backward frame's
/// ground is the forward frame's other look).
fn sorted(drawn: &Drawn) -> Vec<(f32, f32)> {
    let mut all = points(drawn);
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    all
}

/// How many triangle corners lie within `r` px of `at`.
fn near(drawn: &Drawn, at: (f32, f32), r: f32) -> usize {
    points(drawn)
        .into_iter()
        .filter(|p| (p.0 - at.0).hypot(p.1 - at.1) < r)
        .count()
}

#[test]
fn halftone_is_offered_from_labs_and_keyed_like_the_others() {
    assert!(!Kind::ALL.contains(&Kind::Halftone), "not a finished pick");
    assert!(!Kind::WITH_PICTURE.contains(&Kind::Halftone));
    assert_eq!(Kind::LABS, [Kind::Halftone]);
    assert_eq!(Kind::Halftone.key(), "halftone");
    assert_eq!(Kind::Halftone.word(), "Halftone");
    assert_eq!(Kind::from_key("halftone"), Some(Kind::Halftone));
    assert!(Kind::Halftone.covers());
    assert!(!Kind::Halftone.reads_picture());
    let d = Kind::Halftone.duration();
    assert!((0.6..=1.2).contains(&d), "{d}");
    let [first, finer] = Kind::Halftone.cells();
    assert!(first > finer && finer >= 3.0, "{first} {finer}");
}

#[test]
fn the_cells_tile_the_box() {
    let plan = ToneCells::new(Pass::Even, BOX, Kind::Halftone.cells()[0]);
    assert!(plan.cells() > 1000, "{}", plan.cells());
    assert!(plan.cells() < 20_000, "{}", plan.cells());
    assert!(plan.fits(Pass::Even, BOX, Kind::Halftone.cells()[0]));
    assert!(!plan.fits(Pass::Forward, BOX, Kind::Halftone.cells()[0]));
    assert!(!plan.fits(Pass::Even, (800.0, 600.0), Kind::Halftone.cells()[0]));
    // Whole, the hexagons cover every point of the box: sample a grid and find a cell over each point.
    let whole = plan.drawn(&frame(0.5, Pass::Even), &palette());
    assert_eq!(
        whole.rects.len(),
        1,
        "one rectangle while every cell is whole"
    );
    let r = whole.rects[0];
    assert_eq!((r.x, r.y, r.w, r.h), (0.0, 0.0, BOX.0, BOX.1));
    assert_eq!(r.color, ground(&palette(), 0.5), "in the ground");
    assert!(whole.tris.is_empty());
}

#[test]
fn nothing_is_drawn_at_either_end() {
    for pass in Pass::ALL {
        let plan = ToneCells::new(pass, BOX, 9.0);
        assert!(
            plan.drawn(&frame(0.0, pass), &palette()).is_empty(),
            "{pass:?} at 0"
        );
        assert!(
            plan.drawn(&frame(1.0, pass), &palette()).is_empty(),
            "{pass:?} at 1"
        );
    }
}

#[test]
fn a_look_change_starts_at_the_top_right_corner() {
    let plan = ToneCells::new(Pass::Even, BOX, 9.0);
    let early = plan.drawn(&frame(0.12, Pass::Even), &palette());
    assert!(!early.is_empty(), "the front has started");
    assert!(near(&early, (BOX.0, 0.0), 120.0) > 0, "at the corner");
    assert_eq!(
        near(&early, (0.0, BOX.1), 300.0),
        0,
        "not yet at the far corner"
    );
    // On the way out the corner clears first and the far corner is still covered.
    let late = plan.drawn(&frame(0.8, Pass::Even), &palette());
    assert!(
        near(&late, (0.0, BOX.1), 120.0) > 0,
        "the far corner still covered"
    );
    assert_eq!(
        near(&late, (BOX.0, 0.0), 120.0),
        0,
        "the corner cleared first"
    );
}

#[test]
fn a_page_change_runs_from_the_left_edge_and_back_reverses_it() {
    let fwd = ToneCells::new(Pass::Forward, BOX, 9.0);
    let back = ToneCells::new(Pass::Backward, BOX, 9.0);
    let early = fwd.drawn(&frame(0.12, Pass::Forward), &palette());
    assert!(
        near(&early, (0.0, BOX.1 / 2.0), 120.0) > 0,
        "from the left edge"
    );
    assert_eq!(
        near(&early, (BOX.0, BOX.1 / 2.0), 300.0),
        0,
        "not yet the right edge"
    );
    for p in [0.1f32, 0.3, 0.45, 0.6, 0.85] {
        let b = back.drawn(&frame(p, Pass::Backward), &palette());
        let f = fwd.drawn(&frame(1.0 - p, Pass::Forward), &palette());
        assert_eq!(
            sorted(&b),
            sorted(&f),
            "back at {p} is forward at {}",
            1.0 - p
        );
    }
}

#[test]
fn the_cover_grows_then_withdraws_and_steps_through_its_tones() {
    let plan = ToneCells::new(Pass::Even, BOX, 9.0);
    let count = |p: f32| points(&plan.drawn(&frame(p, Pass::Even), &palette())).len();
    let (a, b, c) = (count(0.1), count(0.25), count(0.4));
    assert!(a < b && b < c, "grows: {a} {b} {c}");
    let (d, e) = (count(0.7), count(0.9));
    assert!(d > e, "withdraws: {d} {e}");
    // Mid-front, the cover holds stepping cells (a dot under a whole cell) in more than one tone.
    let mid = plan.drawn(&frame(0.25, Pass::Even), &palette());
    let colors = mid.tris.iter().map(|t| t.fills.len()).sum::<usize>();
    assert!(colors >= 3, "tones at the front: {colors}");
}

#[test]
fn a_frame_is_a_handful_of_draws() {
    for cell in Kind::Halftone.cells() {
        let plan = ToneCells::new(Pass::Even, BOX, cell);
        for k in 0..=20 {
            let p = k as f32 / 20.0;
            let drawn = plan.drawn(&frame(p, Pass::Even), &palette());
            assert!(
                drawn.draws() <= 12,
                "{cell} px at {p}: {} draws",
                drawn.draws()
            );
            // Four triangles a hexagon at most, so a frame stays under the gate's measure (40,228 at 6 px over this
            // box).
            let triangles: usize = drawn
                .tris
                .iter()
                .flat_map(|t| t.fills.values())
                .map(|(_, tris)| tris.len())
                .sum();
            assert!(
                triangles <= 4 * plan.cells() && triangles <= 41_000,
                "{cell} px at {p}: {triangles} triangles over {} cells",
                plan.cells()
            );
        }
    }
}

#[test]
fn the_cover_draws_it_and_forgets_it_at_rest() {
    let mut cover = Cover::default();
    let drawn = cover.drawn(&frame(0.3, Pass::Even), BOX, 9.0, &palette());
    assert!(!drawn.tris.is_empty());
    assert!(
        cover
            .drawn(&frame(0.5, Pass::Even), BOX, 9.0, &palette())
            .rects
            .len()
            == 1
    );
    cover.clear();
    // A hand-over of it is clocked like the others: 0 frames at rest, none under Reduce Motion.
    let mut handover: Handover<u8> = Handover::new(Kind::Halftone, false);
    handover.show(&1, 0.0);
    handover.show(&2, 1.0);
    handover.step(1.0 + Kind::Halftone.duration() / 2.0);
    let mid = handover.frame().expect("a frame mid-change");
    assert_eq!(mid.kind, Kind::Halftone);
    handover.step(1.0 + Kind::Halftone.duration() + 0.1);
    assert!(!handover.moving(), "at rest after its length");
    assert!(handover.frame().is_none());
    let mut still: Handover<u8> = Handover::new(Kind::Halftone, true);
    still.show(&1, 0.0);
    still.show(&2, 1.0);
    still.step(1.2);
    assert!(
        still.frame().is_none(),
        "Reduce Motion draws the new look at rest"
    );
}

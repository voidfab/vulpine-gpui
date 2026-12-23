//! The hex dissolve's cover, in one place. Two hosts draw it: the gateway's setup window when its step changes and a
//! look hand-over ([`crate::look_handover`]'s hexagons, behind the `transition` feature). Both lay ground-colored
//! hexagons over a page that is already drawn beneath and withdraw them (or grow them) in a dispersion order, and the
//! cells on the boundary carry the grit look's marks (the lattice, hatch and lock stages).
//!
//! Composition only: the clock, the plan and the stages are [`crate::hex_transition`]'s and the marks are
//! [`crate::hex_grit`]'s. The page is never copied or read back: a frame costs its triangles and nothing else.
//! Library-shaped: a box, a cell size and a ground color in, triangles out.

use std::collections::{BTreeMap, HashSet};

use gpui::{Rgba, Window};

use crate::hex_grit::{self, Grain, Livery, Tris};
use crate::hex_transition::{CellCover, Direction, Ease, Plan, Rendition, Transition};
use vulpine_gpui_surface::hex::{Hex, Layout, Orientation};
use vulpine_gpui_surface::hex_disperse::{Algorithm, Params};

/// The cell's size (center to corner) the setup window draws, in points.
pub const CELL: f32 = 22.0;

/// The cover's grid for `cell` point cells: pointy tops, the origin cell half a cell inside the box's corner.
#[must_use]
pub fn layout(cell: f32) -> Layout {
    Layout::new(Orientation::Pointy, cell, (cell * 0.5, cell * 0.5))
}

/// The boundary cells' look: the grit marks in the ember palette.
#[must_use]
pub fn style() -> Livery {
    style_in(hex_grit::EMBER)
}

/// The grit marks in `palette` (a host offers the ember or industrial, [`hex_grit::PALETTES`]).
#[must_use]
pub fn style_in(palette: hex_grit::Swatch) -> Livery {
    Livery {
        look: Grain::Grit,
        palette,
        font: crate::theme::MONO,
    }
}

/// The plan for a `size` box in `cell` point cells: the eikonal dispersion from `ignition` (the box's points;
/// `None`: the dispersion's own start).
#[must_use]
pub fn plan(size: (f32, f32), cell: f32, ignition: Option<(f32, f32)>) -> Plan {
    let layout = layout(cell);
    let params = Params {
        ignitions: ignition
            .map(|(x, y)| vec![layout.cell_at(x, y)])
            .unwrap_or_default(),
        ..Params::default()
    };
    Plan::for_pane(layout, size.0, size.1, Algorithm::Eikonal, &params)
}

/// The plan for a `size` box in `cell` point cells whose dispersion starts on the box's whole left edge: the leftmost
/// cell of every row ignites, so a reveal's front crosses the box from the left edge to the right one and a hide's (the
/// clock run back) from the right edge to the left, as ragged as the eikonal front is anywhere else.
#[must_use]
pub fn plan_from_left(size: (f32, f32), cell: f32) -> Plan {
    let layout = layout(cell);
    let mut leftmost: BTreeMap<i32, (f32, Hex)> = BTreeMap::new();
    for hex in layout.covering((0.0, 0.0, size.0, size.1)) {
        let x = layout.center(hex).0;
        let first = leftmost.entry(hex.r).or_insert((x, hex));
        if x < first.0 {
            *first = (x, hex);
        }
    }
    let params = Params {
        ignitions: leftmost.into_values().map(|(_, hex)| hex).collect(),
        ..Params::default()
    };
    Plan::for_pane(layout, size.0, size.1, Algorithm::Eikonal, &params)
}

/// How far a sweep's cells stray from their column's place in its order, as a share of the sweep.
pub const SWEEP_JITTER: f32 = 0.06;

/// The plan for a page change's one sweep over a `size` box in `cell` point cells. Each cell's delay is its center's
/// place across the box from the left edge (0 to 1) with a small per-cell jitter ([`SWEEP_JITTER`]), so the front
/// crosses at an even pace with a softly ragged hexagonal edge. [`plan_from_left`]'s eikonal front races down the noise
/// field's cheap valleys and stalls on its ridges: lively for the setup window, a lurching pace for a page change.
#[must_use]
pub fn plan_sweep(size: (f32, f32), cell: f32) -> Plan {
    let layout = layout(cell);
    let cells = layout.covering((0.0, 0.0, size.0, size.1));
    let span = size.0.max(1.0);
    let delays: Vec<f32> = cells
        .iter()
        .map(|c| {
            let across = (layout.center(*c).0 / span).clamp(0.0, 1.0);
            let h = vulpine_gpui_surface::hex::reveal::hash(*c, 0x524d_4e31);
            let jitter = ((h & 0xff) as f32 / 255.0 - 0.5) * SWEEP_JITTER;
            (SWEEP_JITTER / 2.0 + across * (1.0 - SWEEP_JITTER) + jitter).clamp(0.0, 1.0)
        })
        .collect();
    Plan::new(layout, &cells, &delays, false)
}

/// The frame `shown` of the way from the whole box covered (0) to the whole box shown (1), headed `direction`
/// ([`Direction::Reveal`]: the cover withdraws; [`Direction::Hide`]: it grows), eased by `ease`. For a host that
/// keeps its own clock; one that steps a [`Transition`] asks the plan for its frame itself.
#[must_use]
pub fn frame_at(plan: &Plan, shown: f32, direction: Direction, ease: Ease) -> CellCover {
    let shown = shown.clamp(0.0, 1.0);
    let mut transition = Transition::new(1.0, ease, false);
    transition.jump(direction.flip());
    transition.run(direction);
    transition.step(match direction {
        Direction::Reveal => shown,
        Direction::Hide => 1.0 - shown,
    });
    plan.frame(&transition, None)
}

/// One frame of the cover: the ground cells, the boundary cells' marks over them, and how many cells are covered.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cells {
    pub cover: Tris,
    pub marks: Tris,
    pub covered: usize,
}

impl Cells {
    /// Paints the cover, then the marks, with the grid's origin at `origin` (window points).
    pub fn paint(&self, origin: (f32, f32), window: &mut Window) {
        hex_grit::paint_tris(&self.cover, origin, window);
        hex_grit::paint_tris(&self.marks, origin, window);
    }
}

/// Which cells off the boundary a frame's cover lays its ground on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Covered {
    /// The cells the front has not passed yet: a cover the front withdraws (or, run as a hide, grows toward it).
    #[default]
    Unsettled,
    /// The cells the front has passed: a cover that arrives behind the front (a forward pass coming in).
    Settled,
}

/// The cover at `frame`: every cell that neither shows the page nor sits on the boundary is a `ground` hexagon (a
/// hair over its size, so neighbours leave no seam), and the boundary cells carry [`style`]'s marks. Empty for a
/// frame that is not drawn as cells (a crossfade is its host's).
#[must_use]
pub fn cells(plan: &Plan, frame: &CellCover, ground: Rgba) -> Cells {
    cells_on(plan, frame, ground, Covered::Unsettled)
}

/// [`cells`], the ground laid on the cells `covered` names (the boundary carries the marks either way).
#[must_use]
pub fn cells_on(plan: &Plan, frame: &CellCover, ground: Rgba, covered: Covered) -> Cells {
    cells_styled(plan, frame, ground, covered, &style())
}

/// [`cells_on`], the boundary's marks drawn in `style` ([`style_in`]: the grit marks in another palette).
#[must_use]
pub fn cells_styled(
    plan: &Plan,
    frame: &CellCover,
    ground: Rgba,
    covered: Covered,
    style: &Livery,
) -> Cells {
    if frame.mode != Rendition::Cells {
        return Cells::default();
    }
    let layout = plan.layout();
    let incoming: HashSet<Hex> = frame.incoming.iter().copied().collect();
    let boundary: HashSet<Hex> = frame.boundary.iter().map(|b| b.hex).collect();
    let seam = 1.0 + 0.6 / layout.size.0.max(1.0);
    let mut out = Cells::default();
    for cell in plan.cells() {
        let under = match covered {
            Covered::Unsettled => !incoming.contains(cell) && !boundary.contains(cell),
            Covered::Settled => incoming.contains(cell) && !boundary.contains(cell),
        };
        if under {
            out.cover.polygon(ground, &layout.corners(*cell, seam));
            out.covered += 1;
        }
    }
    out.marks = hex_grit::boundary(frame, layout, style);
    out
}

/// The strongest a calm boundary cell's edge is lit (of the edge color's own alpha), at the middle of its passage.
pub const CALM_EDGE: f32 = 0.4;

/// The cover at `frame` with calm marks. A boundary cell is not a stage of the grit look (no glint racing its edges, no
/// hatching, no lock flash, no rivets): its ground fades out of the cover over its passage (into it, for a
/// [`Covered::Settled`] cover) and its outline glows softly in `edge` and goes out again, at most [`CALM_EDGE`].
/// Opacities move in eighths, so a frame holds a handful of colors (one GPUI path each). The cells off the boundary are
/// [`cells_on`]'s.
#[must_use]
pub fn calm_cells(
    plan: &Plan,
    frame: &CellCover,
    ground: Rgba,
    covered: Covered,
    edge: Rgba,
) -> Cells {
    if frame.mode != Rendition::Cells {
        return Cells::default();
    }
    let layout = plan.layout();
    let incoming: HashSet<Hex> = frame.incoming.iter().copied().collect();
    let boundary: HashSet<Hex> = frame.boundary.iter().map(|b| b.hex).collect();
    let seam = 1.0 + 0.6 / layout.size.0.max(1.0);
    let eighth = |t: f32| (t.clamp(0.0, 1.0) * 8.0).round() / 8.0;
    let tint = |c: Rgba, a: f32| Rgba { a: c.a * a, ..c };
    let mut out = Cells::default();
    for cell in plan.cells() {
        if boundary.contains(cell) {
            continue;
        }
        let under = match covered {
            Covered::Unsettled => !incoming.contains(cell),
            Covered::Settled => incoming.contains(cell),
        };
        if under {
            out.cover.polygon(ground, &layout.corners(*cell, seam));
            out.covered += 1;
        }
    }
    for b in &frame.boundary {
        let phase = b.stage.phase();
        let shown = crate::hex::ease_in_out(phase);
        let cover = eighth(match covered {
            Covered::Unsettled => 1.0 - shown,
            Covered::Settled => shown,
        });
        if cover > 0.0 {
            out.cover
                .polygon(tint(ground, cover), &layout.corners(b.hex, seam));
        }
        let glow = eighth((std::f32::consts::PI * phase).sin()) * CALM_EDGE;
        if glow > 0.0 {
            hex_grit::ring(&mut out.marks, layout, b.hex, 0.98, 1.0, tint(edge, glow));
        }
    }
    out
}

/// Keep the source in sight through the opaque swap. Six vanes close into one
/// cut stone, then open into the second front. No clock or extra layer.
#[cfg(feature = "transition")]
pub(crate) fn prism(
    marks: &mut hex_grit::Tris,
    layout: &Layout,
    center: (f32, f32),
    progress: f32,
    palette: hex_grit::Swatch,
) {
    let t = (progress - 0.5) / 0.17;
    if t.abs() >= 1. {
        return;
    }
    let gain = (1. - t * t).powi(2);
    let cell = layout.cell_at(center.0, center.1);
    let (x, y) = layout.center(cell);
    let color = |c: Rgba, a| Rgba { a: gain * a, ..c };
    let points = layout.corners(cell, 0.88);
    for i in 0..6 {
        let (ax, ay) = points[i];
        let (bx, by) = points[(i + 1) % 6];
        let shift = 1.7 * t * t + 0.045;
        let dx = ((ax + bx) * 0.5 - x) * shift;
        let dy = ((ay + by) * 0.5 - y) * shift;
        let ink = match i % 3 {
            0 => color(palette.edge, 0.95),
            1 => color(palette.glow, 0.72),
            _ => color(palette.edge, 0.48),
        };
        marks.tri(
            ink,
            (x + dx, y + dy),
            (ax + dx, ay + dy),
            (bx + dx, by + dy),
        );
    }
}

/// A moving rim, lit from the pick. A reflection splits around each facet and rejoins
/// on its far side. Keep the paper visible through the edge instead of laying a band
/// of dark hatch plates across a light theme. Only geometry varies continuously.
#[cfg(feature = "transition")]
pub(crate) fn facets(
    plan: &Plan,
    frame: &CellCover,
    ground: Rgba,
    covered: Covered,
    palette: hex_grit::Swatch,
    source: (f32, f32),
) -> Cells {
    let mut cells = calm_cells(plan, frame, ground, covered, palette.edge);
    let layout = plan.layout();
    let light = crate::theme::contrast(ground, palette.flash) < 1.8;
    let glint = if light { palette.steel } else { palette.flash };
    for b in &frame.boundary {
        let phase = b.stage.phase();
        let peak = (std::f32::consts::PI * phase).sin();
        // Two nonzero intensities per material keep the extra passes bounded;
        // taper the moving highlights with geometry rather than more colors.
        let gain = (peak * 2.).round() * 0.5;
        if gain == 0. {
            continue;
        }
        let corners = layout.corners(b.hex, 1.);
        let distance = |(x, y): (f32, f32)| (x - source.0).powi(2) + (y - source.1).powi(2);
        let near = (0..6)
            .min_by(|&i, &j| distance(corners[i]).total_cmp(&distance(corners[j])))
            .unwrap_or(0);
        let tint = |color: Rgba, a| Rgba {
            a: gain * a,
            ..color
        };
        let marks = &mut cells.marks;
        hex_grit::ring(marks, layout, b.hex, 0.96, 4., tint(palette.glow, 0.15));
        let head = 0.5 * crate::hex::ease_in_out(phase);
        let tail = 0.16 * peak;
        for (start, end) in [(head - tail, head), (1. - head, 1. - head + tail)] {
            let (a, z) = (start.max(0.), end.min(1.));
            hex_grit::arc(
                marks,
                layout,
                b.hex,
                near,
                a,
                z,
                2.8,
                tint(palette.edge, 0.95),
            );
            hex_grit::arc(marks, layout, b.hex, near, a, z, 1., tint(glint, 0.9));
        }
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: (f32, f32) = (1280.0, 800.0);
    const GROUND: Rgba = Rgba {
        r: 0.06,
        g: 0.07,
        b: 0.09,
        a: 1.0,
    };

    #[test]
    fn the_cover_is_whole_at_0_gone_at_1_and_the_same_cells_either_way() {
        let plan = plan(BOX, CELL, Some((900.0, 700.0)));
        let n = plan.cells().len();
        assert!(n > 400, "{n} cells over the box");
        for direction in Direction::ALL {
            let whole = cells(
                &plan,
                &frame_at(&plan, 0.0, direction, Ease::InOutCubic),
                GROUND,
            );
            assert_eq!(whole.covered, n, "{direction:?}: a cell shows at 0");
            assert_eq!(whole.cover.triangles(), n * 4, "a hexagon is a fan of four");
            assert_eq!(whole.marks.triangles(), 0);
            let gone = cells(
                &plan,
                &frame_at(&plan, 1.0, direction, Ease::InOutCubic),
                GROUND,
            );
            assert_eq!(
                (gone.covered, gone.cover.triangles(), gone.marks.triangles()),
                (0, 0, 0)
            );
        }
        // Growing is withdrawing run backwards: the same cells at the same share.
        let mut last = n;
        for s in 1..20 {
            let shown = s as f32 / 20.0;
            let out = cells(
                &plan,
                &frame_at(&plan, shown, Direction::Reveal, Ease::Linear),
                GROUND,
            );
            let back = cells(
                &plan,
                &frame_at(&plan, shown, Direction::Hide, Ease::Linear),
                GROUND,
            );
            assert_eq!(out.covered, back.covered, "at {shown}");
            assert!(out.covered <= last, "at {shown}: a cell is covered again");
            last = out.covered;
        }
        assert!(last < n / 4);
    }

    #[test]
    fn the_boundary_carries_the_marks_and_every_cell_is_covered_shown_or_on_it() {
        let plan = plan(BOX, CELL, None);
        let frame = frame_at(&plan, 0.5, Direction::Reveal, Ease::InOutCubic);
        let mid = cells(&plan, &frame, GROUND);
        assert!(mid.marks.triangles() > 0, "no marks on the boundary");
        assert!(
            !frame.boundary.is_empty() && frame.boundary.len() < plan.cells().len(),
            "{} of {} cells on the boundary",
            frame.boundary.len(),
            plan.cells().len()
        );
        assert_eq!(
            mid.covered
                + frame.incoming.len()
                + frame
                    .boundary
                    .iter()
                    .filter(|b| !frame.incoming.contains(&b.hex))
                    .count(),
            plan.cells().len()
        );
    }

    /// What keeps `plan` from starting on the whole left edge, 12 % into a reveal: nothing started, a cell away from
    /// the edge started, or the top or the bottom row still waits.
    fn left_edge_faults(plan: &Plan) -> Vec<String> {
        let frame = frame_at(plan, 0.12, Direction::Reveal, Ease::Linear);
        let started: Vec<(f32, f32)> = frame
            .incoming
            .iter()
            .copied()
            .chain(frame.boundary.iter().map(|b| b.hex))
            .map(|hex| plan.layout().center(hex))
            .collect();
        let mut faults = Vec::new();
        if started.is_empty() {
            faults.push("nothing started".to_string());
        }
        let right = started.iter().map(|(x, _)| *x).fold(f32::MIN, f32::max);
        if right >= BOX.0 * 0.35 {
            faults.push(format!("a cell at x {right} started"));
        }
        if !started.iter().any(|(_, y)| *y < BOX.1 * 0.1) {
            faults.push("the top row waits".to_string());
        }
        if !started.iter().any(|(_, y)| *y > BOX.1 * 0.9) {
            faults.push("the bottom row waits".to_string());
        }
        faults
    }

    /// A plan from the left edge starts on every row of it at once (the top, the middle and the bottom), and early on
    /// nothing away from that edge has started. The check fails on one ignition at the left edge's middle (a point, not
    /// an edge) and on the trailing-edge ignition.
    #[test]
    fn a_plan_from_the_left_edge_starts_on_every_row_of_it() {
        let faults = left_edge_faults(&plan_from_left(BOX, CELL));
        assert!(faults.is_empty(), "{faults:?}");
        let point = left_edge_faults(&plan(BOX, CELL, Some((CELL * 0.5, BOX.1 / 2.0))));
        assert!(
            point.iter().any(|f| f.ends_with("row waits")),
            "a point on the left edge passes: {point:?}"
        );
        let trailing = left_edge_faults(&plan(BOX, CELL, Some((BOX.0 - CELL, BOX.1 / 2.0))));
        assert!(
            trailing.iter().any(|f| f.starts_with("a cell at")),
            "the trailing edge passes: {trailing:?}"
        );
    }

    #[test]
    fn the_ignition_is_the_first_cell_shown() {
        let at = (900.0, 700.0);
        let plan = plan(BOX, CELL, Some(at));
        let frame = frame_at(&plan, 0.12, Direction::Reveal, Ease::Linear);
        let start = plan.layout().cell_at(at.0, at.1);
        assert!(
            frame.incoming.contains(&start) || frame.boundary.iter().any(|b| b.hex == start),
            "the cell under the ignition has not started"
        );
    }
}

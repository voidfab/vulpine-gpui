//! The halftone hand-over ([`Kind::Halftone`]). The reference (a private reference) was a site's dark and light toggle:
//! the page handed over through small hexagons that each stepped through a few tones as a ragged front grew out of the
//! toggle's corner, the new page showing where it had passed. Here it is a cover like the others: flat-top hexagons in
//! the look's ground, grown over the look left from the top-right corner (a look change) or the left edge's middle (a
//! page change; going back is the forward pass run backwards in time, as the dissolve's), whole across
//! [`HALFTONE_HOLD`] either side of the middle while the look swaps underneath, then withdrawn in the same order, first
//! in first out.
//!
//! A cell's tone is `vulpine_gpui_motion::tone_sweep`'s: untouched, a few steps, whole. A stepping cell is a smaller hexagon
//! (its share of the cell grows with its tone, a halftone dot) a little toward the ink at its first step, so the front
//! reads as light even when the two looks share a ground; a whole cell is the full hexagon in the ground. With every
//! cell whole the cover is one rectangle. The cells are made once per change and box ([`ToneCells::new`]); a frame is
//! one pass over them into [`Tris`] batched by color (a draw per tone, not per cell).
//!
//! Not in [`Kind::ALL`]: it is unfinished work, so a host offers it from [`Kind::LABS`] behind its own Labs switch.

use gpui::Rgba;
use vulpine_gpui_motion::tone_sweep::ToneFront;
use vulpine_gpui_surface::hex::{Layout, Orientation};

use super::{ground, lerp, CoverColors, Crossing, Drawn, Pass, Rect};
use crate::hex_grit::Tris;

/// A look change's front: out of the top-right corner, four tones, a ragged edge.
pub const HALFTONE_FRONT: ToneFront = ToneFront::CORNER;
/// A page change's start (forward from the left edge; back is the forward pass reversed): the left edge's middle.
pub const HALFTONE_EDGE: (f32, f32) = (0.0, 0.5);
/// How long the cover is whole either side of the middle, as a share of the hand-over (as the hexagons' hold).
pub const HALFTONE_HOLD: f32 = 0.05;
/// How far toward the ink a cell's first tone leans (none once whole).
pub const HALFTONE_SHEEN: f32 = 0.35;

/// The halftone's cells over a box: flat-top hexagons of the picked size (center to corner) touching it, each with its
/// place in the front's order.
#[derive(Clone, Debug, PartialEq)]
pub struct ToneCells {
    key: (u32, u32, u32, bool),
    layout: Layout,
    front: ToneFront,
    size: (f32, f32),
    cells: Vec<((f32, f32), f32)>,
}

impl ToneCells {
    /// The cells for a hand-over running as `pass` over a `size` box in `cell` px hexagons (at least 3 px).
    #[must_use]
    pub fn new(pass: Pass, size: (f32, f32), cell: f32) -> ToneCells {
        let cell = cell.max(3.0).round();
        let size = (size.0.max(1.0), size.1.max(1.0));
        let directed = pass != Pass::Even;
        let front = if directed {
            HALFTONE_FRONT.starting_at(HALFTONE_EDGE)
        } else {
            HALFTONE_FRONT
        };
        let layout = Layout::new(Orientation::Flat, cell, (0.0, 0.0));
        let cells = layout
            .covering((0.0, 0.0, size.0, size.1))
            .into_iter()
            .enumerate()
            .map(|(i, hex)| {
                let center = layout.center(hex);
                (center, front.place(size, center, i as u32))
            })
            .collect();
        ToneCells {
            key: ToneCells::key_of(pass, size, cell),
            layout,
            front,
            size,
            cells,
        }
    }

    fn key_of(pass: Pass, size: (f32, f32), cell: f32) -> (u32, u32, u32, bool) {
        (
            size.0.max(1.0).round() as u32,
            size.1.max(1.0).round() as u32,
            cell.max(3.0).round() as u32,
            pass != Pass::Even,
        )
    }

    /// The cover's halftone at `frame` over a `size` box: the `kept` cells while they fit, else new ones kept there.
    pub(super) fn kept(
        kept: &mut Option<ToneCells>,
        frame: &Crossing,
        size: (f32, f32),
        cell: f32,
        palette: &CoverColors,
    ) -> Drawn {
        match kept {
            Some(h) if h.fits(frame.pass, size, cell) => h.drawn(frame, palette),
            _ => kept
                .insert(ToneCells::new(frame.pass, size, cell))
                .drawn(frame, palette),
        }
    }

    /// Whether these cells were made for `pass` over a `size` box in `cell` px hexagons.
    #[must_use]
    pub fn fits(&self, pass: Pass, size: (f32, f32), cell: f32) -> bool {
        self.key == ToneCells::key_of(pass, size, cell)
    }

    /// How many hexagons the box is tiled with.
    #[must_use]
    pub fn cells(&self) -> usize {
        self.cells.len()
    }

    /// The front these cells follow.
    #[must_use]
    pub fn front(&self) -> ToneFront {
        self.front
    }

    /// The cover at `frame`: nothing at either end, one rectangle in the ground while every cell is whole, else the
    /// stepping and whole hexagons batched by color. A backward frame at `p` is the forward frame at `1 - p`.
    #[must_use]
    pub fn drawn(&self, frame: &Crossing, palette: &CoverColors) -> Drawn {
        let progress = match frame.pass {
            Pass::Backward => 1.0 - frame.progress,
            _ => frame.progress,
        };
        let base = ground(palette, frame.progress);
        let steps = self.front.steps.max(1);
        let mut tris = Tris::default();
        let mut whole = true;
        for &(center, place) in &self.cells {
            let tone = self
                .front
                .tone(self.front.cover(place, progress, HALFTONE_HOLD));
            whole &= tone == steps;
            if tone == 0 {
                continue;
            }
            let (scale, color) = tone_look(tone, steps, base, palette.ink);
            let corners: [(f32, f32); 6] = std::array::from_fn(|i| {
                let (dx, dy) = self.layout.corner_offset(i, scale);
                (center.0 + dx, center.1 + dy)
            });
            tris.polygon(color, &corners);
        }
        if whole && !self.cells.is_empty() {
            return Drawn::from(vec![Rect {
                x: 0.0,
                y: 0.0,
                w: self.size.0,
                h: self.size.1,
                color: base,
            }]);
        }
        if tris.fills.is_empty() {
            return Drawn::default();
        }
        Drawn {
            rects: Vec::new(),
            tris: vec![tris],
        }
    }
}

/// A cell at `tone` of `steps`: its hexagon's scale and its color. Whole: the full cell (a hair over, so whole
/// neighbours meet with no seam) in the ground. Stepping: a dot that grows with its tone, toward the ink at first.
fn tone_look(tone: u8, steps: u8, base: Rgba, ink: Rgba) -> (f32, Rgba) {
    if tone >= steps {
        return (1.02, base);
    }
    let share = f32::from(tone) / f32::from(steps);
    let color = lerp(base, ink, HALFTONE_SHEEN * (1.0 - share));
    (
        0.45 + 0.5 * share,
        Rgba {
            a: base.a * (0.45 + 0.55 * share),
            ..color
        },
    )
}

#[cfg(test)]
#[path = "look_handover_halftone_tests.rs"]
mod tests;

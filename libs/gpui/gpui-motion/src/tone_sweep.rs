//! A tone sweep, the halftone hand-over's clock and order as plain numbers. A front runs out from a start (a corner, or
//! the middle of an edge) across a box of cells; each cell steps through a few tones as the front passes it, so the
//! boundary reads as a halftone ramp rather than a line. The start's ring is ragged on purpose: each cell's place in
//! the order leans early or late by its own hash, within a grain, so the front looks like light spreading rather than a
//! compass circle.
//!
//! - [`ToneFront::place`]: a cell's place in the order, 0 (the start) to 1 (the farthest corner), leaned by its hash.
//! - [`ToneFront::level`]: a cell's level at a progress (`cellfx::alpha`: off before the front, a smooth step through the
//!   band, whole after; 0 at 0, 1 at 1, never lower for a later progress).
//! - [`ToneFront::tone`]: the tone step a level shows, 0 (untouched) to [`ToneFront::steps`] (whole); a cell the front has
//!   touched shows its first step at once.
//! - [`ToneFront::cover`]: there and back, for a hand-over's cover: it grows over the box in the order, is whole for a
//!   hold either side of the middle (so what lies under it can change unseen), and withdraws in the same order, first
//!   in first out.
//!
//! The reference was a site's dark and light toggle (a private reference): small hexagons stepping from one
//! tone to the next as a ragged front grows out of the toggle's corner. Re-derived here from watching it; nothing of it
//! is copied. Plain data, no toolkit: the host draws the cells (vulpine-gpui-components' `look_handover`).

use crate::cellfx::{alpha, mix};

/// A tone sweep over a box of cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToneFront {
    /// Where the front starts, as a share of the box's width and height: `(1, 0)` the top-right corner, `(0, 0.5)`
    /// the middle of the left edge.
    pub from: (f32, f32),
    /// The share of the order a cell takes to go from untouched to whole: small is a hard front, large a long ramp.
    pub band: f32,
    /// How far a cell's place leans by its own hash, a share of the order (0: a clean ring).
    pub grain: f32,
    /// The tone steps a cell passes through on its way to whole (fewer than one is one).
    pub steps: u8,
    /// Picks the lean: the same seed leans every cell the same way each time.
    pub seed: u32,
}

impl ToneFront {
    /// The reference's sweep: out of the top-right corner, four tones, a ragged front.
    pub const CORNER: ToneFront = ToneFront {
        from: (1.0, 0.0),
        band: 0.2,
        grain: 0.14,
        steps: 4,
        seed: 0x1d53_0003,
    };

    /// The same sweep from another start (a share of the box's width and height).
    #[must_use]
    pub fn starting_at(self, from: (f32, f32)) -> ToneFront {
        ToneFront { from, ..self }
    }

    /// The place in the order of the cell centred at `point` (px in a `size` box), `index` naming it for its lean:
    /// its distance from the start over the farthest corner's, `1 - grain` of it, plus `grain` times its hash. Always
    /// in `0..=1`; a box of no size puts every cell at its lean alone.
    #[must_use]
    pub fn place(&self, size: (f32, f32), point: (f32, f32), index: u32) -> f32 {
        let (w, h) = (finite(size.0).max(0.0), finite(size.1).max(0.0));
        let start = (finite(self.from.0) * w, finite(self.from.1) * h);
        let reach = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)]
            .into_iter()
            .map(|corner| distance(start, corner))
            .fold(0.0f32, f32::max);
        let share = if reach > 0.0 {
            (distance(start, (finite(point.0), finite(point.1))) / reach).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let grain = finite(self.grain).clamp(0.0, 1.0);
        let lean = (mix(index ^ self.seed) >> 8) as f32 / (1u32 << 24) as f32;
        ((1.0 - grain) * share + grain * lean).clamp(0.0, 1.0)
    }

    /// The level of the cell at `place` at progress `t` (0: untouched, 1: whole).
    #[must_use]
    pub fn level(&self, place: f32, t: f32) -> f32 {
        alpha(place, t, self.band)
    }

    /// The tone step `level` shows: 0 untouched, any level above 0 at least the first step, [`ToneFront::steps`] whole.
    #[must_use]
    pub fn tone(&self, level: f32) -> u8 {
        let steps = self.steps.max(1);
        if level.is_nan() || level <= 0.0 {
            0
        } else if level >= 1.0 {
            steps
        } else {
            ((level * f32::from(steps)).ceil() as u8).clamp(1, steps)
        }
    }

    /// The cover's level for the cell at `place` at `progress` through a hand-over (0 to 1): it grows in the order
    /// until `0.5 - hold`, is whole until `0.5 + hold`, then withdraws in the same order (the cells it reached first
    /// clear first). 0 at both ends.
    #[must_use]
    pub fn cover(&self, place: f32, progress: f32, hold: f32) -> f32 {
        let p = if progress.is_nan() {
            0.0
        } else {
            progress.clamp(0.0, 1.0)
        };
        let hold = finite(hold).clamp(0.0, 0.49);
        let run = 0.5 - hold;
        if p <= 0.5 {
            self.level(place, p / run)
        } else {
            1.0 - self.level(place, (p - 0.5 - hold) / run)
        }
    }
}

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn finite(v: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

#[cfg(test)]
#[path = "tone_sweep_tests.rs"]
mod tests;

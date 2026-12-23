//! A dot glyph's flip: a switch whose state is drawn as a small glyph of square dots (a sun, a moon) that scatters into
//! a cloud of smaller dots and gathers again as the other state's glyph, while the knob slides across and a rim light
//! runs round its edge from a cool hue to a warm one. Plain numbers, no toolkit and no colors: vulpine-gpui-components'
//! `dot_switch` draws it.
//!
//! - [`DotGlyph`]: a glyph's lit cells, read from rows of text (`#` or `o` lit, anything else dark).
//! - [`poses`]: where each dot is at a flip's progress, a pure function of progress and a seed (a gate or a capture
//!   pins it, a flip turned back retraces it). Progress 0 is the first glyph exactly, 1 the second.
//! - [`DotFlip`]: the memory a host keeps per switch. [`DotFlip::observe`] takes the state each draw and answers the
//!   progress and whether a later frame differs. **The first look is not a flip** and **0 frames at rest**; under
//!   **Reduce Motion** a flip lands at once.
//! - [`rim`] and [`knob`]: the rim light's arc and warmth and the knob's eased travel at a progress.

use std::f32::consts::{PI, TAU};

use crate::cellfx::mix;
use crate::easing::smoothstep;

/// One flip, end to end, in seconds.
pub const FLIP_SECS: f64 = 0.7;
/// How far a dot strays at the height of its flight, as a share of the glyph's side.
pub const SCATTER: f32 = 0.36;
/// The share of a flip over which the dots set off one after another.
pub const STAGGER: f32 = 0.3;
/// The rim light's arc at rest, in radians.
pub const RIM_SWEEP: f32 = 2.6;
/// How much longer the arc grows at the height of a flip, in radians.
const RIM_STRETCH: f32 = 0.9;
/// Where the rim light sits with the switch off: low on the knob's left (radians, a quarter turn is the bottom).
const RIM_OFF: f32 = 0.75 * PI;
/// How small a dot gets at the height of its flight, as a share of a cell.
const SHRINK: f32 = 0.45;

/// A glyph's lit cells on a square grid.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DotGlyph {
    side: u8,
    dots: Vec<(u8, u8)>,
}

impl DotGlyph {
    /// The glyph in `rows`, top row first: `#` or `o` is a lit cell. The side is the longer of the rows and the columns.
    pub fn from_rows(rows: &[&str]) -> DotGlyph {
        let mut dots = Vec::new();
        let mut cols = 0usize;
        for (r, row) in rows.iter().enumerate().take(u8::MAX as usize) {
            cols = cols.max(row.chars().count());
            for (c, ch) in row.chars().enumerate().take(u8::MAX as usize) {
                if matches!(ch, '#' | 'o') {
                    dots.push((c as u8, r as u8));
                }
            }
        }
        let side = cols.max(rows.len()).min(u8::MAX as usize) as u8;
        DotGlyph { side, dots }
    }

    /// The grid's side, in cells.
    pub fn side(&self) -> u8 {
        self.side
    }

    /// The lit cells as (column, row), row by row.
    pub fn dots(&self) -> &[(u8, u8)] {
        &self.dots
    }

    /// The lit cells' centers, ordered round the grid's center (by angle, then by distance), so the k-th dot of one
    /// glyph and the k-th of another sit on the same side and a flip carries each dot only part way round.
    fn ringed(&self) -> Vec<(f32, f32)> {
        let mid = self.side as f32 / 2.0;
        let mut out: Vec<(f32, f32, f32, f32)> = self
            .dots
            .iter()
            .map(|&(c, r)| {
                let (x, y) = (c as f32 + 0.5, r as f32 + 0.5);
                let (dx, dy) = (x - mid, y - mid);
                (dy.atan2(dx).rem_euclid(TAU), dx * dx + dy * dy, x, y)
            })
            .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        out.into_iter().map(|(_, _, x, y)| (x, y)).collect()
    }
}

/// One dot at a moment of a flip: its center in cells (the cell at column 0, row 0 has its center at 0.5, 0.5), its
/// size as a share of a cell, and how lit it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DotPose {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub alpha: f32,
    /// How far this dot is on its own way from the first glyph to the second (0 to 1, eased): the dots set off one
    /// after another, so midway some have turned and some have not. A host inks each dot by its own turn, which keeps
    /// the cloud a mix of both glyphs' dots rather than one blend that can match the knob's face.
    pub turn: f32,
}

fn clamp01(t: f32) -> f32 {
    if t.is_nan() {
        0.0
    } else {
        t.clamp(0.0, 1.0)
    }
}

fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Ease in and out (a cubic), still at both ends.
fn ease(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// Every dot of a flip from `from` to `to` at `progress` (0 to 1; outside it, or NaN, the nearer end).
///
/// Each dot of the larger glyph flies from its partner in `from` to its partner in `to` (dots merge or split where the
/// glyphs differ in size): it sets off at its own moment within the first [`STAGGER`] of the flip, eases across, and
/// strays sideways on the way by up to [`SCATTER`] of the side, shrinking, so the glyph breaks into a cloud and gathers
/// again. A glyph with no dots fades its partner's dots out (or in) where they stand.
pub fn poses(from: &DotGlyph, to: &DotGlyph, progress: f32, seed: u32) -> Vec<DotPose> {
    let t = clamp01(progress);
    let (a, b) = (from.ringed(), to.ringed());
    let n = a.len().max(b.len());
    if a.is_empty() || b.is_empty() {
        let (dots, alpha) = if a.is_empty() { (&b, t) } else { (&a, 1.0 - t) };
        return dots
            .iter()
            .map(|&(x, y)| DotPose {
                x,
                y,
                size: 1.0,
                alpha,
                turn: t,
            })
            .collect();
    }
    let side = from.side().max(to.side()) as f32;
    (0..n)
        .map(|k| {
            let (ax, ay) = a[k * a.len() / n];
            let (bx, by) = b[k * b.len() / n];
            let h = |salt: u32| unit(mix((k as u32) ^ seed ^ salt.wrapping_mul(0x27d4_eb2d)));
            let delay = STAGGER * h(1);
            let local = clamp01((t - delay) / (1.0 - STAGGER));
            let e = ease(local);
            let bump = (PI * local).sin();
            let angle = TAU * h(2);
            let reach = SCATTER * side * (0.35 + 0.65 * h(3)) * bump;
            DotPose {
                x: ax + (bx - ax) * e + angle.cos() * reach,
                y: ay + (by - ay) * e + angle.sin() * reach,
                size: 1.0 - SHRINK * bump,
                alpha: 1.0,
                turn: e,
            }
        })
        .collect()
}

/// A switch's flip at one draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlipFrame {
    /// The state it shows, or is on its way to.
    pub on: bool,
    /// 0 is off, 1 is on; between, the flip's share done (linear: [`poses`], [`rim`] and [`knob`] ease it).
    pub progress: f32,
    /// Whether a later frame differs.
    pub moving: bool,
}

/// The memory behind one switch.
#[derive(Clone, Debug, Default)]
pub struct DotFlip {
    seen: bool,
    on: bool,
    /// The progress the current flip set off from, and when.
    from: f32,
    at: f64,
}

impl DotFlip {
    /// The progress at `now` toward the state last observed.
    fn progress_at(&self, now: f64) -> f32 {
        let target = if self.on { 1.0 } else { 0.0 };
        let span = (target - self.from).abs() as f64 * FLIP_SECS;
        if span <= 0.0 {
            return target;
        }
        let share = ((now - self.at) / span).clamp(0.0, 1.0) as f32;
        self.from + (target - self.from) * share
    }

    /// The switch as it stands at `now` (seconds on the host's clock); `still` lands a change at once.
    pub fn observe(&mut self, on: bool, now: f64, still: bool) -> FlipFrame {
        let target = if on { 1.0 } else { 0.0 };
        if !self.seen || still {
            *self = DotFlip {
                seen: true,
                on,
                from: target,
                at: now,
            };
        } else if on != self.on {
            let from = self.progress_at(now);
            self.on = on;
            self.from = from;
            self.at = now;
        }
        let progress = self.progress_at(now);
        FlipFrame {
            on,
            progress,
            moving: progress != target,
        }
    }
}

/// The rim light at one moment: the middle of its arc (radians, 0 at the right, a quarter turn at the bottom), the
/// arc's length, and how warm it is (0 the off state's hue, 1 the on state's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RimLight {
    pub centre: f32,
    pub sweep: f32,
    pub warmth: f32,
}

/// The rim light at `progress`: low on the left with the switch off, high on the right with it on, running up the left
/// and over the top between, its arc longer midway.
pub fn rim(progress: f32) -> RimLight {
    let t = clamp01(progress);
    RimLight {
        centre: RIM_OFF + PI * ease(t),
        sweep: RIM_SWEEP + RIM_STRETCH * (PI * t).sin(),
        warmth: smoothstep(0.0, 1.0, t),
    }
}

/// The knob's travel at `progress`: 0 at the off end, 1 at the on end.
pub fn knob(progress: f32) -> f32 {
    ease(clamp01(progress))
}

#[cfg(test)]
#[path = "dot_flip_tests.rs"]
mod tests;

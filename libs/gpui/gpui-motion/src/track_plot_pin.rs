//! The track plot as a place to act. A host pins a track ([`TrackPlot::pin`], a click on it, or
//! [`TrackPlot::cycle_pin`] for a key that steps clockwise to the next one), and draws a box to lock every track inside
//! it ([`TrackPlot::lock_box`]):
//!
//! - **Pin**: the pinned track keeps still brackets, the sweep slows as it crosses the track's bearing and makes the time
//!   up on the far side (one turn still takes [`PlotSpec::sweep_secs`]; [`PlotSpec::pin_dwell`] says how much), easing
//!   on and off over [`PlotSpec::pin_ease`] so the sweep never jumps; the track's card docks at the foot of its tag
//!   column ([`TrackPlot::dock`]) and the columns' tags stand above it, so the card never covers a tag.
//! - **Box lock**: every live track inside the box (edges included; a lost one is not a track any more) gets brackets
//!   that close in on it and then hold still; a new box replaces the set and an empty one clears it.
//!
//! A pinned plot with its sweep paused asks for no frame once the pin's ease and the brackets have settled.

use super::*;
use crate::callout::TagBox;

/// The pinned track's card, docked at the foot of its tag column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dock {
    pub id: u32,
    pub side: Side,
    pub card: TagBox,
}

/// The box a drag from `a` to `b` spans, whichever way it went.
pub fn drag_box(a: (f32, f32), b: (f32, f32)) -> TagBox {
    TagBox::new(
        a.0.min(b.0),
        a.1.min(b.1),
        (a.0 - b.0).abs(),
        (a.1 - b.1).abs(),
    )
}

impl TrackPlot {
    /// Pins track `id` at `now` (its brackets stay on, the sweep slows over it, its card docks), or none. A lost or
    /// unknown id pins nothing.
    pub fn pin(&mut self, id: Option<u32>, now: f64) {
        let id = id.filter(|i| self.live(*i).is_some());
        if id == self.pinned {
            return;
        }
        let b_from = self.dwell_bearing(now);
        self.dwell = Dwell {
            from: self.dwell_at(now),
            to: if id.is_some() {
                self.spec.pin_dwell
            } else {
                0.0
            },
            t0: now,
            b_from,
            b_to: id
                .and_then(|i| self.live(i))
                .map_or(b_from, |at| self.bearing(at)),
        };
        self.pinned = id;
        self.picked = id;
        self.relayout();
    }

    /// The pinned track, if any.
    pub fn pinned(&self) -> Option<u32> {
        self.pinned
    }

    /// Pins the next live track clockwise from the pinned one (from the sweep, a track on it included, when none is
    /// pinned); the new pin.
    pub fn cycle_pin(&mut self, now: f64) -> Option<u32> {
        let from = match self.pinned.and_then(|i| self.live(i)) {
            Some(at) => self.bearing(at),
            None => self.sweep_angle(now),
        };
        let next = self
            .tracks
            .iter()
            .filter(|t| t.lost.is_none() && Some(t.id) != self.pinned)
            .map(|t| {
                let ahead = (self.bearing(t.at()) - from).rem_euclid(TAU);
                // a track exactly at the pinned one's bearing comes after a whole turn
                let ahead = if self.pinned.is_some() && ahead <= 1e-6 {
                    TAU
                } else {
                    ahead
                };
                (ahead, t.id)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, id)| id);
        if next.is_some() {
            self.pin(next, now);
        }
        self.pinned
    }

    /// The pinned track's docked card: at the foot of its tag's column, the columns' tags all standing above it.
    pub fn dock(&self) -> Option<Dock> {
        let id = self.pinned?;
        let side = self.placed.iter().find(|t| t.id == id)?.placed.side;
        let (f, m) = (self.tags.frame, self.tags.margin);
        let (w, h) = self.spec.dock;
        let x = match side {
            Side::Left => f.x + m,
            Side::Right => f.right() - m - w,
        };
        Some(Dock {
            id,
            side,
            card: TagBox::new(x, f.bottom() - m - h, w, h),
        })
    }

    /// The live tracks inside `area`, edges included, in the order they came.
    pub fn inside(&self, area: TagBox) -> Vec<u32> {
        self.tracks
            .iter()
            .filter(|t| t.lost.is_none())
            .filter(|t| {
                let (x, y) = self.view.show(t.at());
                x >= area.x && x <= area.right() && y >= area.y && y <= area.bottom()
            })
            .map(|t| t.id)
            .collect()
    }

    /// Locks every live track inside `area` at `now`, replacing the last box's locks; the tracks it locked.
    pub fn lock_box(&mut self, area: TagBox, now: f64) -> Vec<u32> {
        let ids = self.inside(area);
        self.locked = ids.iter().map(|id| (*id, now)).collect();
        ids
    }

    /// The tracks a box holds locked.
    pub fn box_locked(&self) -> Vec<u32> {
        self.locked.iter().map(|(id, _)| *id).collect()
    }

    /// Where live track `id` is.
    fn live(&self, id: u32) -> Option<(f32, f32)> {
        self.tracks
            .iter()
            .find(|t| t.id == id && t.lost.is_none())
            .map(Track::at)
    }

    /// The bearing of `at` (host units, shown through the view) from the center, radians clockwise from up in 0..TAU.
    pub(super) fn bearing(&self, at: (f32, f32)) -> f32 {
        let at = self.view.show(at);
        let (dx, dy) = (at.0 - self.spec.centre.0, at.1 - self.spec.centre.1);
        dx.atan2(-dy).rem_euclid(TAU)
    }

    /// Whether a box's brackets on track `id` are still closing at `now`.
    pub(super) fn box_lock_closing(&self, id: u32, now: f64) -> bool {
        self.locked
            .iter()
            .any(|(l, at)| *l == id && now - at < self.spec.lock_secs)
    }

    /// The tags' callout spec: with a card docked, its columns end above the card and callout's gap.
    pub(super) fn tag_spec(&self) -> CalloutSpec {
        let mut spec = self.tags;
        if self.pinned.is_some() {
            spec.frame.h = (spec.frame.h - self.spec.dock.1 - spec.gap).max(0.0);
        }
        spec
    }
}

#[cfg(test)]
#[path = "track_plot_pin_tests.rs"]
mod tests;

//! The hexagon page change, split out of `look_handover.rs` (its file ceiling).
//!
//! The directed pass was two full-width sweeps in 800 ms, the cover arriving from the left edge and then leaving from
//! it, each front crossing the window in 360 ms at an even speed with the grit marks' glints and lock flashes on it. A
//! hexagon page change now sweeps once: the page left dims under a veil of the ground ([`HEX_VEIL`] of [`HEX_PAGE_S`],
//! no front), the page swaps under the whole cover, and one eased front ([`hex_transition::Ease::InOutSine`]) withdraws
//! it across the box, forward from the left edge and back from the right one, its boundary in
//! [`hex_cover::calm_cells`]' soft marks. [`page_hexagons`] is that frame; a look change (the even pass) is unchanged.

use super::{Crossing, Drawn, Handover, Kind, Pass, Rect};
use crate::hex_cover;
use crate::hex_transition::{self, Direction, Ease};
use gpui::Rgba;

/// A hexagon page change, seconds (the two sweeps took 0.8): a 300 ms veil, a 54 ms hold, a 1 s sweep. The sweep's
/// front is fastest half way, 47 px a 60 Hz frame across a 1280 px box over 100 ms (the original's: 114).
pub const HEX_PAGE_S: f64 = 1.35;
/// The share of a hexagon page change the veil takes to settle over the page left; the page swaps under it.
pub const HEX_VEIL: f32 = 0.22;
/// The share the whole cover holds after the veil before its one sweep starts (54 ms: about three frames).
pub const HEX_PAGE_HOLD: f32 = 0.04;

/// A hexagon page change at `progress`: the veil's opacity over the page left (0 to 1, eased; 1 from [`HEX_VEIL`] on)
/// and how far the one sweep has withdrawn the cover (0 until the hold ends, then eased to 1).
pub fn page_hexagons(progress: f32) -> (f32, f32) {
    let p = progress.clamp(0.0, 1.0);
    let veil = Ease::InOutSine.apply(p / HEX_VEIL);
    let start = HEX_VEIL + HEX_PAGE_HOLD;
    let shown = Ease::InOutSine.apply((p - start) / (1.0 - start));
    (veil, shown)
}

impl Kind {
    /// How long a hand-over of this kind running as `pass` takes, in seconds: [`Kind::duration`], except a hexagon page
    /// change ([`HEX_PAGE_S`], one calm sweep).
    pub fn duration_of(self, pass: Pass) -> f64 {
        match (self, pass) {
            (Kind::Hexagons, Pass::Forward | Pass::Backward) => HEX_PAGE_S,
            _ => self.duration(),
        }
    }

    /// Where in a hand-over of this kind running as `pass` the look (or the page) underneath swaps, 0 to 1: the middle,
    /// except a hexagon page change (when its veil is whole, [`HEX_VEIL`]).
    pub fn swap(self, pass: Pass) -> f32 {
        match (self, pass) {
            (Kind::Hexagons, Pass::Forward | Pass::Backward) => HEX_VEIL,
            _ => 0.5,
        }
    }
}

/// The speeds a host offers, slowest first: its own length, then half again as fast, then twice.
pub const SPEEDS: [f64; 3] = [1.0, 1.5, 2.0];

impl<K: PartialEq + Clone> Handover<K> {
    /// Hand-overs from the next one on play `speed` times as fast as their own length (1: as they are; held between
    /// 0.25 and 4, anything else is 1). A hand-over in flight keeps the pace it started at.
    pub fn set_speed(&mut self, speed: f64) {
        self.speed = if speed.is_finite() {
            speed.clamp(0.25, 4.0)
        } else {
            1.0
        };
    }

    /// How much faster than their own length hand-overs play.
    pub fn speed(&self) -> f64 {
        self.speed
    }
}

/// A hexagon page change's cover at `frame` on `plan` ([`hex_cover::plan_sweep`]'s) over a `size` box: the veil (one
/// `ground` rectangle at [`page_hexagons`]' opacity) until the sweep starts, then the one sweep, forward from the left
/// edge and back from the right one, its boundary in [`hex_cover::calm_cells`]' marks lit in `edge`.
pub fn page_cover(
    plan: &hex_transition::Plan,
    frame: &Crossing,
    size: (f32, f32),
    ground: Rgba,
    edge: Rgba,
) -> Drawn {
    let (veil, shown) = page_hexagons(frame.progress);
    if veil <= 0.0 {
        return Drawn::default();
    }
    if shown <= 0.0 {
        return Drawn::from(vec![Rect {
            x: 0.0,
            y: 0.0,
            w: size.0,
            h: size.1,
            color: Rgba {
                a: ground.a * veil,
                ..ground
            },
        }]);
    }
    // Forward the cover still on the cells the front has not reached (the reveal); back the same cells from the right
    // edge (the hide, the cover on the cells it has not left yet).
    let (clock, direction, covered) = match frame.pass {
        Pass::Backward => (1.0 - shown, Direction::Hide, hex_cover::Covered::Settled),
        _ => (shown, Direction::Reveal, hex_cover::Covered::Unsettled),
    };
    let at = hex_cover::frame_at(plan, clock, direction, Ease::Linear);
    let cells = hex_cover::calm_cells(plan, &at, ground, covered, edge);
    Drawn {
        rects: Vec::new(),
        tris: vec![cells.cover, cells.marks],
    }
}

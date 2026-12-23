//! Hex meters, a share of a whole lit across a honeycomb. Three shapes:
//!
//! - [`MeterShape::Spiral`]: the centre first, ring by ring outward;
//! - [`MeterShape::Ring`]: one or more rings lit clockwise from twelve;
//! - [`MeterShape::Bar`]: a honeycomb strip filled left to right, its colour by zone (green, amber, then rose near
//!   full by default).
//!
//! The cell at the fill's edge carries the glow (the selective treatment); every other lit cell is plain. A value change
//! is the caller's [`super::hex_motion::Tween`] (320 ms out-cubic by default): draw the meter at the tween's value each
//! frame until it is done, then stop asking for frames.
//!
//! Library-shaped: a share and colours in, nothing about what is measured.

use gpui::Rgba;

use super::hex_cells::{HexChart, HexMark, HexPaint, Honeycomb};
use super::{Chart, Figure};
use vulpine_gpui_components::hex as cells;
use vulpine_gpui_looks::paint::PaintMode;
use vulpine_gpui_surface::hex::{reveal, Hex, Layout, Orientation};

/// The meters' default inks (the hex page's: phosphor cyan, violet, the fox orange; green, amber and rose zones).
pub mod ink {
    use gpui::Rgba;

    const fn rgb(hex: u32) -> Rgba {
        Rgba {
            r: ((hex >> 16) & 0xff) as f32 / 255.0,
            g: ((hex >> 8) & 0xff) as f32 / 255.0,
            b: (hex & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    pub const CYAN: Rgba = rgb(0x3ee6ff);
    pub const VIOLET: Rgba = rgb(0x8b5cff);
    pub const FOX: Rgba = rgb(0xff7a1a);
    pub const GREEN: Rgba = rgb(0x38d98a);
    pub const AMBER: Rgba = rgb(0xffb020);
    pub const ROSE: Rgba = rgb(0xff3d6e);
    /// An unlit cell.
    pub const SLATE: Rgba = rgb(0x1b2333);
}

/// Which honeycomb the meter fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MeterShape {
    /// The centre cell and `rings` rings around it, filled from the centre out (3 rings: 37 cells).
    Spiral { rings: u32 },
    /// Rings `inner..=outer` around an empty centre, lit clockwise from twelve.
    Ring { inner: u32, outer: u32 },
    /// `cols` cells across and `rows` down, filled left to right.
    Bar { cols: u32, rows: u32 },
}

/// The colour a lit cell takes by its place along the fill (0 the first cell, 1 the last).
#[derive(Clone, Debug, PartialEq)]
pub enum MeterInk {
    /// A ramp through evenly spaced stops (OKLab).
    Ramp(Vec<Rgba>),
    /// Zones: each `(up_to, colour)` colours the cells whose place is at or under `up_to`; the last zone the rest.
    Zones(Vec<(f32, Rgba)>),
}

impl MeterInk {
    /// The colour at `place` along the fill.
    #[must_use]
    pub fn at(&self, place: f32) -> Rgba {
        match self {
            MeterInk::Ramp(stops) => cells::ramp(stops, place),
            MeterInk::Zones(zones) => zones
                .iter()
                .find(|(up_to, _)| place <= *up_to)
                .or(zones.last())
                .map_or(ink::FOX, |(_, c)| *c),
        }
    }
}

/// A share (0..1) of a hex meter.
#[derive(Clone, Debug, PartialEq)]
pub struct HexMeter {
    pub shape: MeterShape,
    pub value: f32,
    pub ink: MeterInk,
    pub track: Rgba,
}

impl HexMeter {
    /// A spiral meter of `rings` rings at `value`, cyan through violet to the fox orange.
    #[must_use]
    pub fn spiral(rings: u32, value: f32) -> HexMeter {
        HexMeter {
            shape: MeterShape::Spiral { rings },
            value,
            ink: MeterInk::Ramp(vec![ink::CYAN, ink::VIOLET, ink::FOX]),
            track: ink::SLATE,
        }
    }

    /// A ring meter of rings `inner..=outer` at `value`, green to the fox orange.
    #[must_use]
    pub fn ring(inner: u32, outer: u32, value: f32) -> HexMeter {
        HexMeter {
            shape: MeterShape::Ring {
                inner: inner.max(1),
                outer: outer.max(inner.max(1)),
            },
            value,
            ink: MeterInk::Ramp(vec![ink::GREEN, ink::FOX]),
            track: ink::SLATE,
        }
    }

    /// A honeycomb bar `cols` by `rows` at `value`: green, amber past 70 %, rose past 85 %.
    #[must_use]
    pub fn bar(cols: u32, rows: u32, value: f32) -> HexMeter {
        HexMeter {
            shape: MeterShape::Bar {
                cols: cols.max(1),
                rows: rows.max(1),
            },
            value,
            ink: MeterInk::Zones(vec![
                (0.7, ink::GREEN),
                (0.85, ink::AMBER),
                (1.0, ink::ROSE),
            ]),
            track: ink::SLATE,
        }
    }

    /// The same meter in `ink`.
    #[must_use]
    pub fn ink(self, ink: MeterInk) -> HexMeter {
        HexMeter { ink, ..self }
    }

    /// The same meter over a `track` colour.
    #[must_use]
    pub fn track(self, track: Rgba) -> HexMeter {
        HexMeter { track, ..self }
    }

    /// The same meter at `value` (a tween's value this frame).
    #[must_use]
    pub fn at(self, value: f32) -> HexMeter {
        HexMeter { value, ..self }
    }

    /// The value clamped to 0..1 (0 when not a number).
    #[must_use]
    pub fn share(&self) -> f32 {
        if self.value.is_finite() {
            self.value.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// Every cell in the order it fills, with its place along the fill (0..1).
    #[must_use]
    pub fn order(&self) -> Vec<(Hex, f32)> {
        let unit = Layout::new(Orientation::Pointy, 1.0, (0.0, 0.0));
        let mut ordered: Vec<(f32, Hex)> = match self.shape {
            MeterShape::Spiral { rings } => {
                let spiral = Hex::ORIGIN.spiral(rings);
                let last = (spiral.len().max(2) - 1) as f32;
                spiral
                    .into_iter()
                    .enumerate()
                    .map(|(i, h)| (i as f32 / last, h))
                    .collect()
            }
            MeterShape::Ring { inner, outer } => {
                let ring: Vec<Hex> = (inner..=outer).flat_map(|k| Hex::ORIGIN.ring(k)).collect();
                reveal::clockwise(&ring, &unit, Hex::ORIGIN)
                    .into_iter()
                    .zip(ring)
                    .collect()
            }
            MeterShape::Bar { cols, rows } => {
                let bar: Vec<Hex> = (0..rows as i32)
                    .flat_map(|r| (0..cols as i32).map(move |q| Hex::new(q - r / 2, r)))
                    .collect();
                reveal::sweep(&bar, &unit, 0.0)
                    .into_iter()
                    .zip(bar)
                    .collect()
            }
        };
        ordered.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let n = ordered.len().max(2) - 1;
        // Places by rank, so equal angles or columns still spread evenly along the ramp.
        ordered
            .into_iter()
            .enumerate()
            .map(|(i, (_, h))| (h, i as f32 / n as f32))
            .collect()
    }

    /// Each cell's fill in [`HexMeter::order`]: 1 for the full ones, the edge cell's share, 0 after it.
    #[must_use]
    pub fn fills(&self) -> Vec<f32> {
        cells::meter(self.order().len(), self.share())
    }

    /// The grid that fits the meter's cells centred in a `w` x `h` box, with a cell's margin round it.
    #[must_use]
    pub fn layout(&self, w: f32, h: f32) -> Layout {
        let unit = Layout::new(Orientation::Pointy, 1.0, (0.0, 0.0));
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (hex, _) in self.order() {
            // Room for the glowing cell's halo (1.38 of a cell) inside the box.
            for (x, y) in unit.corners(hex, 1.4) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
        let (ew, eh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
        let size = ((w - 4.0) / ew).min((h - 4.0) / eh).max(0.5);
        let origin = (
            w / 2.0 - (x0 + x1) / 2.0 * size,
            h / 2.0 - (y0 + y1) / 2.0 * size,
        );
        Layout::new(Orientation::Pointy, size, origin)
    }

    /// The meter as a honeycomb in a `w` x `h` box: lit cells in their ink, the edge cell glowing.
    #[must_use]
    pub fn honeycomb(&self, w: f32, h: f32) -> Honeycomb {
        let order = self.order();
        let fills = cells::meter(order.len(), self.share());
        let edge = fills
            .iter()
            .rposition(|f| *f > 0.0)
            .filter(|_| self.share() < 1.0);
        let marks = order
            .iter()
            .zip(&fills)
            .enumerate()
            .map(|(i, ((hex, place), fill))| {
                let mark = HexMark::lit(*hex, *fill, self.ink.at(*place), self.track);
                if Some(i) == edge {
                    mark.glowing(*fill)
                } else {
                    mark
                }
            })
            .collect();
        Honeycomb::new(self.layout(w, h), marks, self.track).grain(0.22)
    }
}

impl HexChart for HexMeter {
    fn hex_paint(&self, look: PaintMode, w: f32, h: f32) -> HexPaint {
        if !(w > 0.0 && h > 0.0) {
            return HexPaint::default();
        }
        self.honeycomb(w, h).paint(look, w, h)
    }
}

impl Chart for HexMeter {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        self.hex_paint(look, w, h).into_shapes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::fx;
    use crate::chart::hex_motion::Tween;

    fn meters(v: f32) -> [HexMeter; 3] {
        [
            HexMeter::spiral(3, v),
            HexMeter::ring(2, 3, v),
            HexMeter::bar(9, 3, v),
        ]
    }

    #[test]
    fn each_shape_has_its_cells_and_fills_its_share() {
        let [spiral, ring, bar] = meters(0.5);
        assert_eq!(spiral.order().len(), 37);
        assert_eq!(ring.order().len(), 12 + 18);
        assert_eq!(bar.order().len(), 27);
        for m in meters(0.5) {
            let fills = m.fills();
            let lit: f32 = fills.iter().sum();
            assert!(
                (lit / fills.len() as f32 - 0.5).abs() < 1e-4,
                "{:?}",
                m.shape
            );
        }
        assert!(meters(0.0)[0].fills().iter().all(|f| *f == 0.0));
        assert!(meters(1.0)[0].fills().iter().all(|f| *f == 1.0));
        assert_eq!(HexMeter::spiral(2, f32::NAN).share(), 0.0);
    }

    #[test]
    fn the_spiral_fills_from_the_centre_out() {
        let order = HexMeter::spiral(3, 0.3).order();
        assert_eq!(order[0], (Hex::ORIGIN, 0.0));
        let distances: Vec<i32> = order.iter().map(|(h, _)| h.distance(Hex::ORIGIN)).collect();
        assert!(distances.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn the_ring_lights_clockwise_from_twelve() {
        let m = HexMeter::ring(2, 3, 0.25);
        let layout = m.layout(200.0, 200.0);
        let (cx, cy) = (100.0, 100.0);
        let order = m.order();
        // The first cell is (near) straight up; a quarter in is on the right, half way below.
        let at = |i: usize| layout.center(order[i].0);
        let (x, y) = at(0);
        assert!(
            y < cy && (x - cx).abs() <= layout.size.0,
            "first ({x}, {y})"
        );
        let (x, _) = at(order.len() / 4);
        assert!(x > cx, "a quarter ({x})");
        let (_, y) = at(order.len() / 2);
        assert!(y > cy, "half ({y})");
    }

    #[test]
    fn the_bar_fills_left_to_right_and_turns_amber_then_rose_near_full() {
        let m = HexMeter::bar(9, 3, 1.0);
        let layout = m.layout(300.0, 80.0);
        let xs: Vec<f32> = m.order().iter().map(|(h, _)| layout.center(*h).0).collect();
        assert!(xs.windows(2).all(|w| w[0] <= w[1] + 1e-3));
        assert_eq!(m.ink.at(0.1), ink::GREEN);
        assert_eq!(m.ink.at(0.8), ink::AMBER);
        assert_eq!(m.ink.at(0.95), ink::ROSE);
    }

    #[test]
    fn only_the_edge_cell_glows() {
        let comb = HexMeter::spiral(3, 0.5).honeycomb(160.0, 160.0);
        let glowing: Vec<usize> = comb
            .marks
            .iter()
            .enumerate()
            .filter(|(_, m)| m.glow > 0.0)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(glowing.len(), 1);
        assert!(comb.marks[glowing[0] + 1].level == 0.0);
    }

    #[test]
    fn every_meter_fits_its_box_in_every_look() {
        for (w, h) in [(120.0, 120.0), (300.0, 90.0)] {
            for m in meters(0.66) {
                for look in PaintMode::ALL {
                    let shapes = m.shapes(look, w, h);
                    assert!(!shapes.is_empty(), "{:?} {look:?}", m.shape);
                    fx::inside(&shapes, w, h)
                        .unwrap_or_else(|e| panic!("{:?} {look:?}: {e}", m.shape));
                }
                assert!(m.shapes(PaintMode::Flat, 0.0, h).is_empty());
            }
        }
    }

    #[test]
    fn a_meter_mid_move_shows_the_tween_value() {
        let t = Tween::new(0.2, 0.9);
        let m = HexMeter::bar(9, 3, 0.0);
        let lit = |v: f32| m.clone().at(v).fills().iter().sum::<f32>();
        assert!(lit(t.at(0.0)) < lit(t.at(160.0)) && lit(t.at(160.0)) < lit(t.at(t.ms)));
        assert!((lit(t.at(t.ms)) - 0.9 * 27.0).abs() < 1e-3);
    }
}

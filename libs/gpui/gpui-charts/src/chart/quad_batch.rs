//! Measure before batching. Drawing a chart's quads as one path per (level, paint) is a technique aeris-charts uses
//! (AGPL-3.0-only: none of its code is here). It is worth writing for this crate only where a cell-heavy chart is
//! paint-bound. This module holds the measurement's fixtures and its rule; `tests/chart_foundations_gate.rs`
//! (`quad_batch_paint_cost`, run by name) times a headless draw of each at about 5,000 cells against a bare window and
//! against the chart's own shape building, and says which side of [`PAINT_BOUND_MS`] its paint lands.
//!
//! The candidates: the hexbin (whose flat cells the kit already batches one path per color,
//! `vulpine_gpui_components::hex::paint`), the heatmap (one quad a cell) and bars.

use super::bars::Bars;
use super::heat::Heat;
use super::hexbin::{Axis, HexBin};
use vulpine_gpui_components::theme::rgb;

/// A chart whose paint (draw minus a bare window minus building its shapes) takes this long at about 5,000 cells is
/// paint-bound: a quarter of a 60 Hz frame.
pub const PAINT_BOUND_MS: f64 = 4.0;
/// The cells the measurement asks for.
pub const CELLS: usize = 5_000;
/// The box the fixtures are drawn in, px.
pub const BOX: (f32, f32) = (900.0, 600.0);

/// A small deterministic generator (no dependency): xorshift.
struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// A hexbin over [`BOX`] at `cell` px cells, dense enough that about every cell is filled (6 px cells fill about
/// 5,700 in the box).
pub fn hexbin(cell: f32) -> HexBin {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let points = (0..60_000)
        .map(|_| {
            let (x, y) = (rng.unit(), rng.unit());
            // A ridge, so the ramp's shades vary.
            (
                x * 100.0,
                (y * 100.0 + (x * 9.0).sin() * 8.0).clamp(0.0, 100.0),
            )
        })
        .collect();
    HexBin::points(points, Axis::linear(0.0, 100.0), Axis::linear(0.0, 100.0)).cell(cell)
}

/// A 50 x 100 heatmap: 5,000 cells.
pub fn heat() -> Heat {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let cells = (0..CELLS).map(|_| rng.unit()).collect();
    Heat::new(50, 100, cells, rgb(0x171b21), rgb(0xff7a3d))
}

/// 5,000 bars.
pub fn bars() -> Bars {
    let mut rng = Rng(0x0bad_5eed_1234_5678);
    let values = (0..CELLS).map(|_| rng.unit()).collect();
    Bars::new(values, 1.0, rgb(0xff7a3d))
}

/// What a measurement found: median microseconds of a draw with the chart, of a bare window, and of building the
/// chart's shapes alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaintCost {
    pub draw_us: f64,
    pub bare_us: f64,
    pub build_us: f64,
}

impl PaintCost {
    /// The paint's share of the draw, ms: what is left once the bare window and the shape building are taken out.
    pub fn paint_ms(&self) -> f64 {
        ((self.draw_us - self.bare_us - self.build_us) / 1_000.0).max(0.0)
    }

    /// Whether the chart is paint-bound (the port goes ahead only then).
    pub fn paint_bound(&self) -> bool {
        self.paint_ms() >= PAINT_BOUND_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::Chart;

    #[test]
    fn the_fixtures_reach_five_thousand_cells() {
        let (w, h) = BOX;
        let shades = hexbin(6.0).shades(w, h);
        assert!(shades.len() >= CELLS, "{} hexbin cells", shades.len());
        assert_eq!(heat().cells.len(), CELLS);
        let flat = heat().shapes(vulpine_gpui_looks::paint::PaintMode::Flat, w, h);
        assert!(flat.len() >= CELLS, "one quad a heat cell: {}", flat.len());
        assert_eq!(bars().values.len(), CELLS);
    }

    #[test]
    fn paint_bound_is_the_paint_left_after_the_window_and_the_build() {
        let quick = PaintCost {
            draw_us: 6_000.0,
            bare_us: 1_500.0,
            build_us: 2_000.0,
        };
        assert!((quick.paint_ms() - 2.5).abs() < 1e-9);
        assert!(!quick.paint_bound());
        let slow = PaintCost {
            draw_us: 12_000.0,
            ..quick
        };
        assert!(slow.paint_bound());
        let noisy = PaintCost {
            draw_us: 1_000.0,
            ..quick
        };
        assert_eq!(noisy.paint_ms(), 0.0, "never negative");
    }
}

#[cfg(all(test, target_os = "macos"))]
#[path = "look_paint_batches.rs"]
mod look_paint_batches;

#[cfg(all(test, target_os = "macos", feature = "gate-capture"))]
#[path = "look_proof.rs"]
mod look_proof;

//! A dot grid. Rows x columns of rounded cells lit in a few steps from an empty color to a hot one (a week of hours),
//! the peak cell ringed. Quantized on purpose: five levels read as a calendar's rhythm where a continuous ramp reads as
//! noise.
//!
//! `reveal` (0..1) lights the grid as a diagonal wave from the top-left (each cell fades in over a fifth of the run),
//! the peak's ring last, so a new week washes in.

use gpui::Rgba;

use super::cell_grid;
use super::fx::{self, glow, mix};
use super::Chart;
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// `rows` x `cols` intensities (0..1), row after row.
#[derive(Clone, Debug, PartialEq)]
pub struct DotGrid {
    pub rows: usize,
    pub cols: usize,
    pub cells: Vec<f32>,
    pub empty: Rgba,
    pub hot: Rgba,
    /// Steps between empty and hot (at least 2).
    pub levels: u32,
    /// The ringed cell and the ring's color.
    pub peak: Option<(usize, usize, Rgba)>,
    pub reveal: f32,
}

/// The gap between cells, as a share of the pitch.
pub const GAP: f32 = 0.18;

impl DotGrid {
    pub fn new(rows: usize, cols: usize, cells: Vec<f32>, empty: Rgba, hot: Rgba) -> Self {
        DotGrid {
            rows,
            cols,
            cells,
            empty,
            hot,
            levels: 5,
            peak: None,
            reveal: 1.0,
        }
    }

    pub fn peak(mut self, row: usize, col: usize, color: Rgba) -> Self {
        self.peak = Some((row, col, color));
        self
    }

    /// The hottest cell (the first of equals), if any is above 0.
    pub fn hottest(&self) -> Option<(usize, usize)> {
        let mut best: Option<(usize, f32)> = None;
        for (i, v) in self.cells.iter().enumerate().take(self.rows * self.cols) {
            if v.is_finite() && *v > best.map_or(0.0, |b| b.1) {
                best = Some((i, *v));
            }
        }
        best.map(|(i, _)| (i / self.cols.max(1), i % self.cols.max(1)))
    }

    pub fn reveal(mut self, reveal: f32) -> Self {
        self.reveal = reveal;
        self
    }

    /// The level (0..levels-1) of cell (`row`, `col`).
    pub fn level(&self, row: usize, col: usize) -> u32 {
        let v = self
            .cells
            .get(row * self.cols + col)
            .copied()
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        let top = self.levels.max(2) - 1;
        (v * top as f32).round() as u32
    }

    /// A level's color.
    pub fn color(&self, level: u32) -> Rgba {
        let top = self.levels.max(2) - 1;
        mix(self.empty, self.hot, level as f32 / top as f32)
    }

    /// Cell (`row`, `col`)'s square in a `w` x `h` box: (x, y, side).
    pub fn cell(&self, row: usize, col: usize, w: f32, h: f32) -> (f32, f32, f32) {
        let pitch = (w / self.cols.max(1) as f32).min(h / self.rows.max(1) as f32);
        let side = pitch * (1.0 - GAP);
        let x0 = (w - pitch * self.cols as f32) / 2.0;
        let inset = (pitch - side) / 2.0;
        let y0 = (h - pitch * self.rows as f32) / 2.0;
        (
            x0 + col as f32 * pitch + inset,
            y0 + row as f32 * pitch + inset,
            side,
        )
    }

    /// How lit cell (`row`, `col`) is at this reveal (0..1).
    pub fn shown(&self, row: usize, col: usize) -> f32 {
        let r = if self.reveal.is_finite() {
            self.reveal.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let span = (self.cols + self.rows / 2).max(1) as f32;
        let start = 0.8 * (col as f32 + row as f32 * 0.5) / span;
        ((r - start) / 0.2).clamp(0.0, 1.0)
    }
}

impl Chart for DotGrid {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 || self.rows == 0 || self.cols == 0 {
            return Vec::new();
        }
        if look == PaintMode::Ascii {
            let pitch = (w / self.cols as f32).min(h / self.rows as f32);
            let width = pitch * self.cols as f32;
            let grid = cell_grid::text(width, h);
            if grid.cols == 0 || grid.rows == 0 {
                return Vec::new();
            }
            let top = self.levels.max(2) - 1;
            let rows = grid.rows.min(self.rows);
            let lines = (0..rows)
                .map(|row| {
                    let rr = cell_grid::bucket(row, rows, self.rows);
                    (0..grid.cols)
                        .map(|col| {
                            // The hottest visible datum owns a compressed tile, even if it lies
                            // between glyph centres or its row would otherwise be skipped.
                            let cc = cell_grid::bucket(col, grid.cols, self.cols);
                            let mut lit = 0.0_f32;
                            for r in rr.clone() {
                                for c in cc.clone() {
                                    lit = lit.max(
                                        self.level(r, c) as f32 * self.shown(r, c) / top as f32,
                                    );
                                }
                            }
                            match look::shade(lit) {
                                ' ' => '·',
                                mark => mark,
                            }
                        })
                        .collect()
                })
                .collect();
            return fx::ascii_at(
                lines,
                (w - grid.size().0) / 2.0,
                (h - rows as f32 * grid.cell.1) / 2.0,
                self.hot,
            );
        }
        let (mut cells, mut hot) = (Vec::new(), Vec::new());
        for r in 0..self.rows {
            for c in 0..self.cols {
                let (x, y, side) = self.cell(r, c, w, h);
                let k = self.shown(r, c);
                let level = self.level(r, c);
                let lit = mix(self.empty, self.color(level), k);
                let shape = Figure::Rect {
                    x,
                    y,
                    w: side,
                    h: side,
                    color: lit,
                    radius: side * 0.22,
                };
                if level + 1 == self.levels.max(2) && k > 0.0 {
                    hot.push(shape.clone());
                }
                cells.push(shape);
            }
        }
        let mut out = Vec::new();
        if look == PaintMode::Flat {
            // Only the top level glows: the busiest hours carry light, the rest stay matte.
            out.extend(glow(&hot, 2.0, 0.28, w, h));
        }
        out.extend(fx::relook(cells, look, w, h));
        if let Some((r, c, color)) = self.peak
            && r < self.rows
            && c < self.cols
        {
            let (x, y, side) = self.cell(r, c, w, h);
            let k = (self.reveal.clamp(0.0, 1.0) - 0.9).max(0.0) / 0.1;
            if k > 0.0 {
                let g = 1.5;
                let ring = vec![Figure::Line {
                    points: vec![
                        ((x - g).max(0.0), (y - g).max(0.0)),
                        ((x + side + g).min(w), (y - g).max(0.0)),
                        ((x + side + g).min(w), (y + side + g).min(h)),
                        ((x - g).max(0.0), (y + side + g).min(h)),
                        ((x - g).max(0.0), (y - g).max(0.0)),
                    ],
                    width: 1.2,
                    color: with_alpha(color, color.a * k),
                    dashed: false,
                }];
                out.extend(fx::relook(ring, look, w, h));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn week() -> DotGrid {
        let cells = (0..7 * 24)
            .map(|k| {
                let (d, hr) = ((k / 24) as f32, (k % 24) as f32);
                let day = (-((hr - 15.0) / 4.0).powi(2)).exp();
                (day * (1.0 - d * 0.08)).clamp(0.0, 1.0)
            })
            .collect();
        DotGrid::new(7, 24, cells, rgb(0x1c1f1c), rgb(0xb8f04a))
    }

    #[test]
    fn levels_quantize_and_the_hottest_cell_is_found() {
        let g = week();
        assert_eq!(g.level(0, 15), 4);
        assert_eq!(g.level(0, 2), 0);
        assert_eq!(g.hottest(), Some((0, 15)));
        assert_eq!(g.color(0), rgb(0x1c1f1c));
        assert_eq!(g.color(4), rgb(0xb8f04a));
    }

    #[test]
    fn the_reveal_washes_from_the_top_left() {
        let g = week().reveal(0.3);
        assert!(g.shown(0, 0) > 0.99);
        assert_eq!(g.shown(6, 23), 0.0);
        assert_eq!(week().shown(6, 23), 1.0);
    }

    #[test]
    fn every_look_paints_inside_the_box_and_only_ascii_writes() {
        let g = week().peak(0, 15, rgb(0xffffff));
        for look in PaintMode::ALL {
            let shapes = g.shapes(look, 480.0, 140.0);
            assert!(!shapes.is_empty(), "{look:?}");
            fx::inside(&shapes, 480.0, 140.0).unwrap_or_else(|e| panic!("{look:?}: {e}"));
            let text = shapes.iter().any(|s| matches!(s, Figure::Text { .. }));
            assert_eq!(text, look == PaintMode::Ascii, "{look:?}");
        }
    }
}

//! A latency histogram. Bins of counts side by side from a zero axis, the bins past a limit drawn in the tail's color
//! over a faint band (where the slow calls live), and vertical markers where named figures fall (a p50, a p95). The
//! marker flagged `lit` carries the chart's one light (a soft glow); everything else stays matte.
//!
//! `rise` (0..1, eased by the caller) grows the bins from the axis, left to right with a 40 % stagger; `mark` (0..1)
//! drops the markers in from the top once the bins have risen.

use gpui::Rgba;

use super::cell_grid;
use super::fx::{self, glow};
use super::Chart;
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// A marker: where it falls along the axis (0..1), its color, and whether it is the lit one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marker {
    pub at: f32,
    pub color: Rgba,
    pub lit: bool,
}

/// Counts in bins across one axis.
#[derive(Clone, Debug, PartialEq)]
pub struct Histo {
    pub bins: Vec<f32>,
    /// The count the box's top stands for (at least the largest bin).
    pub top: f32,
    pub color: Rgba,
    /// The first bin of the tail (its bins in `tail`, a band behind them), if any.
    pub tail_from: Option<usize>,
    pub tail: Rgba,
    pub markers: Vec<Marker>,
    /// The axis line under the bins.
    pub axis: Rgba,
    pub rise: f32,
    pub mark: f32,
}

/// The stagger: the last bin starts rising this share of the way through `rise`.
pub const STAGGER: f32 = 0.4;

fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

impl Histo {
    pub fn new(bins: Vec<f32>, color: Rgba, axis: Rgba) -> Histo {
        let top = bins
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .fold(0.0_f32, f32::max);
        Histo {
            bins,
            top,
            color,
            tail_from: None,
            tail: color,
            markers: Vec::new(),
            axis,
            rise: 1.0,
            mark: 1.0,
        }
    }

    pub fn tail(mut self, from: usize, color: Rgba) -> Histo {
        self.tail_from = Some(from);
        self.tail = color;
        self
    }

    pub fn marker(mut self, at: f32, color: Rgba, lit: bool) -> Histo {
        self.markers.push(Marker { at, color, lit });
        self
    }

    pub fn rise(mut self, rise: f32, mark: f32) -> Histo {
        self.rise = rise;
        self.mark = mark;
        self
    }

    /// Bin `i`'s height share (0..1) at this `rise`.
    pub fn height(&self, i: usize) -> f32 {
        let n = self.bins.len().max(1) as f32;
        let top = if self.top.is_finite() && self.top > 0.0 {
            self.top
        } else {
            return 0.0;
        };
        let start = STAGGER * i as f32 / n;
        let t = unit((unit(self.rise) - start) / (1.0 - STAGGER));
        let eased = 1.0 - (1.0 - t).powi(3);
        unit(self.bins[i] / top) * eased
    }

    fn in_tail(&self, i: usize) -> bool {
        self.tail_from.is_some_and(|from| i >= from)
    }
}

impl Chart for Histo {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 2.0 || h <= 2.0 || self.bins.is_empty() {
            return Vec::new();
        }
        let n = self.bins.len();
        if look == PaintMode::Ascii {
            let grid = look::Cells::floor(look::AsciiTune::DEFAULT.cell, w, h);
            let (cols, rows) = (grid.cols, grid.rows);
            if cols == 0 || rows == 0 {
                return Vec::new();
            }
            let shares = cell_grid::envelope(n, cols, |i| self.height(i));
            return fx::ascii_at(
                look::ascii_columns(&shares, rows),
                grid.x0,
                grid.y0,
                self.color,
            );
        }
        let base = h - 1.0;
        let slot = w / n as f32;
        let gap = (slot * 0.22).min(3.0);
        let mut band = Vec::new();
        if let Some(from) = self.tail_from.filter(|f| *f < n) {
            band.push(Figure::Rect {
                x: from as f32 * slot,
                y: 0.0,
                w: w - from as f32 * slot,
                h: base,
                color: with_alpha(self.tail, 0.10),
                radius: 0.0,
            });
        }
        let mut bars = Vec::new();
        for i in 0..n {
            let bh = self.height(i) * (base - 2.0);
            if bh <= 0.0 {
                continue;
            }
            bars.push(Figure::Rect {
                x: i as f32 * slot + gap / 2.0,
                y: base - bh,
                w: (slot - gap).max(1.0),
                h: bh,
                color: if self.in_tail(i) {
                    self.tail
                } else {
                    self.color
                },
                radius: 0.0,
            });
        }
        let axis = vec![Figure::Line {
            points: vec![(0.0, base), (w, base)],
            width: 1.0,
            color: self.axis,
            dashed: false,
        }];
        let drop = unit(self.mark);
        let mut marks = Vec::new();
        let mut lit = Vec::new();
        for m in &self.markers {
            let x = (unit(m.at) * w).clamp(1.0, w - 1.0);
            let line = Figure::Line {
                points: vec![(x, 0.0), (x, (base * drop).max(0.0))],
                width: if m.lit { 1.6 } else { 1.0 },
                color: with_alpha(m.color, if m.lit { 1.0 } else { 0.7 }),
                dashed: !m.lit,
            };
            if m.lit {
                lit.push(line);
            } else {
                marks.push(line);
            }
        }
        let mut out = fx::relook(band, look, w, h);
        out.extend(fx::relook(bars, look, w, h));
        out.extend(axis);
        out.extend(marks);
        if look == PaintMode::Flat && drop > 0.0 {
            out.extend(glow(&lit, 2.0, 0.35 * drop, w, h));
        }
        out.extend(lit);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn sample() -> Histo {
        Histo::new(
            vec![1.0, 4.0, 9.0, 6.0, 3.0, 1.0, 0.0, 2.0],
            rgb(0xff7a3d),
            rgb(0x2a3039),
        )
        .tail(6, rgb(0xe0a43a))
        .marker(0.3, rgb(0x97a0ad), false)
        .marker(0.8, rgb(0xe0a43a), true)
    }

    #[test]
    fn the_bins_rise_left_first_and_rest_at_their_counts() {
        let h = sample().rise(0.3, 0.0);
        assert!(h.height(0) > h.height(7) || h.bins[7] < h.bins[0]);
        assert!(h.height(2) < 1.0);
        let done = sample();
        assert_eq!(done.height(2), 1.0);
        assert!((done.height(1) - 4.0 / 9.0).abs() < 1e-5);
        assert_eq!(done.height(6), 0.0);
    }

    #[test]
    fn every_look_stays_inside_its_box() {
        for look in PaintMode::ALL {
            for (w, h) in [(320.0, 120.0), (40.0, 20.0), (900.0, 60.0)] {
                let shapes = sample().shapes(look, w, h);
                assert!(look != PaintMode::Flat || !shapes.is_empty(), "{w}x{h}");
                fx::inside(&shapes, w, h).unwrap_or_else(|e| panic!("{look:?}: {e}"));
            }
        }
    }

    #[test]
    fn empty_and_broken_counts_draw_nothing_or_stay_flat() {
        let empty = Histo::new(Vec::new(), rgb(0xffffff), rgb(0));
        assert!(empty.shapes(PaintMode::Flat, 100.0, 50.0).is_empty());
        let nan = Histo::new(vec![f32::NAN, 1.0], rgb(0xffffff), rgb(0));
        assert_eq!(nan.height(0), 0.0);
        let zero = Histo::new(vec![0.0, 0.0], rgb(0xffffff), rgb(0));
        assert_eq!(zero.height(1), 0.0);
    }
}

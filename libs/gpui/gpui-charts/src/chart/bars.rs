//! Bars: values in equal slots, each rising from zero to its share of a top value, one of them highlighted.

use gpui::Rgba;

use super::{share, Chart};
use vulpine_gpui_components::look::{self, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// A bar's share of its slot's width.
pub const BAR_WIDTH: f32 = 0.64;

/// Values from zero (the box's bottom) to `top` (its top), one bar per value in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Bars {
    pub values: Vec<f32>,
    /// The value at the box's top.
    pub top: f32,
    pub color: Rgba,
    /// The highlighted bar and its color.
    pub lit: Option<(usize, Rgba)>,
}

impl Bars {
    /// `values` from zero to `top` in `color`, none highlighted.
    pub fn new(values: Vec<f32>, top: f32, color: Rgba) -> Self {
        Bars {
            values,
            top,
            color,
            lit: None,
        }
    }

    /// Bar `index` drawn in `color`.
    pub fn lit(mut self, index: usize, color: Rgba) -> Self {
        self.lit = Some((index, color));
        self
    }

    /// Bar `i`'s rectangle in a `w` x `h` box: (x, y, width, height), centred in its slot, standing on the bottom.
    pub fn bar(&self, i: usize, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let slot = w / self.values.len().max(1) as f32;
        let v = self.values.get(i).copied().unwrap_or(0.0);
        let height = h * share(v, (0.0, self.top));
        let width = slot * BAR_WIDTH;
        (
            i as f32 * slot + (slot - width) / 2.0,
            h - height,
            width,
            height,
        )
    }

    fn color_of(&self, i: usize) -> Rgba {
        match self.lit {
            Some((lit, color)) if lit == i => color,
            _ => self.color,
        }
    }
}

impl Chart for Bars {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        self.shapes_from(0, look, w, h)
    }
}

impl Bars {
    /// Skip unrevealed slots without shifting the grid or inventing zeroes.
    pub(crate) fn shapes_from(&self, start: usize, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 || self.values.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        let n = self.values.len();
        match look {
            PaintMode::Flat | PaintMode::Crt => {
                let mut bars = Vec::with_capacity(n.saturating_sub(start));
                for i in start..n {
                    let (x, y, bw, bh) = self.bar(i, w, h);
                    bars.push(Figure::Rect {
                        x,
                        y,
                        w: bw,
                        h: bh,
                        color: self.color_of(i),
                        radius: 1.5,
                    });
                }
                if look == PaintMode::Crt {
                    // The CRT's beam rows under a halation (`look::crt`), no separate glow box.
                    out = look::crt(bars, w, h);
                } else {
                    out = bars;
                }
            }
            PaintMode::Dither => {
                // Each column's edge cell solid (the cap), the body fading slower than an area's, so a bar keeps its
                // foot.
                let tune = look::DitherTune {
                    peak: 0.85,
                    falloff: 0.7,
                    ..look::DitherTune::chosen()
                };
                // One grid for the box, centred across it and standing on its bottom; a bar is the whole columns
                // nearest its flat bar (every bar the same width, at least one column), a bar and its mirror on
                // mirrored columns. (A bar used to be the columns of a corner grid that fell wholly inside it: thinner
                // than Flat's, uneven from bar to bar, and nothing at all under a cell wide.)
                let cells = look::Cells::square_floor(tune.cell, w, h);
                if cells.cols == 0 {
                    return out;
                }
                let floor = cells.size().1;
                for i in start..n {
                    let (x, y, bw, _) = self.bar(i, w, h);
                    let color = self.color_of(i);
                    let wide = ((bw / tune.cell).round() as usize).clamp(1, cells.cols);
                    let first = cells.columns_about(x + bw / 2.0, wide);
                    // A bar's columns as one grid, so Atkinson diffuses across the bar.
                    let top = (y - cells.y0).max(0.0);
                    let columns: Vec<(u32, f32)> =
                        (first..first + wide).map(|cx| (cx as u32, top)).collect();
                    out.extend(look::dither_columns_tuned(&tune, &columns, floor, color));
                }
                out = cells.place(out);
            }
            PaintMode::DotMatrix => {
                // A bar is its slot's LED columns but one (the gap), so it reads as a bar, not a dotted line.
                let pitch = look::DOT_PITCH;
                let rows = (h / pitch) as u32;
                let slot = w / n as f32;
                let cols = ((slot / pitch).floor() as u32).saturating_sub(1).max(1);
                for i in start..n {
                    let v = self.values[i];
                    let lit = (share(v, (0.0, self.top)) * rows as f32).round() as u32;
                    let left = i as f32 * slot + (slot - cols as f32 * pitch) / 2.0;
                    for c in 0..cols {
                        let cx = (left + (c as f32 + 0.5) * pitch).clamp(0.0, w);
                        out.extend(look::led_column(cx, h, rows, lit, self.color_of(i)));
                    }
                }
            }
            PaintMode::Pixel => {
                // One grid for the box, centred across it; a bar is the whole columns nearest its flat bar (every bar
                // the same width), a bar and its mirror on mirrored columns. The blocks used to snap to a grid from the
                // box's left edge, which left the last bar short of the right edge.
                let q = look::PIXEL;
                let cells = look::Cells::square_floor(q, w, h);
                if cells.cols == 0 {
                    return out;
                }
                for i in start..n {
                    let (x, _, bw, bh) = self.bar(i, w, h);
                    let blocks = (bh / q).round().min((h / q).floor()) as u32;
                    let wide = ((bw / q).round() as usize).clamp(1, cells.cols);
                    let x = cells.x(cells.columns_about(x + bw / 2.0, wide));
                    let bw = wide as f32 * q;
                    for b in 0..blocks {
                        out.push(Figure::Rect {
                            x,
                            y: h - (b + 1) as f32 * q,
                            w: bw - 1.0,
                            h: q - 1.0,
                            color: self.color_of(i),
                            radius: 0.0,
                        });
                    }
                }
            }
            PaintMode::Ascii => {
                // Block elements drawn as exact cells (gapless, crisp, eighths of a cell), each bar its slot's glyph
                // columns but one, on the grid's floor.
                let tune = look::AsciiTune::DEFAULT;
                let (cols, rows) = tune.grid(w, h);
                if cols == 0 || rows == 0 {
                    return out;
                }
                // The grid shared out among the bars in half columns (a terminal's half blocks), so the row reaches
                // both ends as Flat's does and bar `i` mirrors bar `n - 1 - i`; a slot a column and a half or wider
                // keeps half a column clear each side of its bar. (Every bar used to take `cols / n` columns from the
                // left: 24 bars in 36 columns left a third of the box empty.)
                let cells = look::Cells::floor(tune.cell, w, h);
                let half = tune.cell.0 / 2.0;
                let mut blocks = Vec::new();
                for (i, v) in self.values.iter().enumerate().skip(start) {
                    let (from, to) = (cells.half_slot(i, n), cells.half_slot(i + 1, n));
                    if to <= from {
                        // More bars than half columns: this bar has no room of its own.
                        continue;
                    }
                    let gap = usize::from(to - from >= 3);
                    let (x, wide) = (
                        (from + gap) as f32 * half,
                        (to - from - 2 * gap) as f32 * half - tune.seam,
                    );
                    let mut bar = look::ascii_blocks(
                        &tune,
                        0,
                        1,
                        rows,
                        share(*v, (0.0, self.top)),
                        self.color_of(i),
                    );
                    for block in &mut bar {
                        if let Figure::Rect { x: bx, w: bw, .. } = block {
                            (*bx, *bw) = (x, wide);
                        }
                    }
                    blocks.extend(bar);
                }
                out.extend(cells.place(blocks));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    #[test]
    fn bars_share_the_width_and_rise_from_the_bottom() {
        let b = Bars::new(vec![0.0, 50.0, 100.0, 200.0], 100.0, rgb(0x5cc3d6));
        let (x0, y0, w0, h0) = b.bar(0, 400.0, 80.0);
        assert_eq!((h0, y0), (0.0, 80.0));
        assert!((x0 - 18.0).abs() < 1e-4 && (w0 - 64.0).abs() < 1e-4);
        assert_eq!(b.bar(1, 400.0, 80.0).1, 40.0);
        // Over the top: clamped to the box.
        assert_eq!(b.bar(3, 400.0, 80.0).3, 80.0);
    }

    #[test]
    fn the_lit_bar_takes_its_color() {
        let (plain, hot) = (rgb(0x5cc3d6), rgb(0xff7a3d));
        let b = Bars::new(vec![10.0, 20.0, 30.0], 30.0, plain).lit(1, hot);
        let colors: Vec<Rgba> = b
            .shapes(PaintMode::Flat, 90.0, 30.0)
            .iter()
            .map(|s| match s {
                Figure::Rect { color, .. } => *color,
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(colors, vec![plain, hot, plain]);
    }

    #[test]
    fn ascii_bars_are_gapless_cells_on_the_grids_floor_and_dot_matrix_bars_are_several_leds_wide() {
        let b = Bars::new(vec![30.0, 60.0], 60.0, rgb(0x5cc3d6));
        // 16 x 4 cells in a 128 x 72 box (8 px over, on top): two slots of 8 columns, each bar 7 wide.
        let cells = b.shapes(PaintMode::Ascii, 128.0, 72.0);
        let rects: Vec<(f32, f32, f32, f32)> = cells
            .iter()
            .map(|s| match s {
                Figure::Rect { x, y, w, h, .. } => (*x, *y, *w, *h),
                _ => unreachable!("ASCII bars are cells: {s:?}"),
            })
            .collect();
        // Two full cells for the half bar, four for the full one; every cell on the floor's grid, 7 glyphs wide.
        assert_eq!(rects.len(), 6);
        assert!(rects.iter().all(|r| r.2 == 7.0 * 8.0 - 0.5));
        assert!(rects
            .iter()
            .all(|r| ((r.1 + r.3 - 8.0) / 16.0).fract() == 0.0));
        let tallest = rects.iter().map(|r| r.1).fold(f32::MAX, f32::min);
        assert_eq!(tallest, 8.0 + 0.5);
        let leds = b.shapes(PaintMode::DotMatrix, 100.0, 20.0);
        let xs: std::collections::BTreeSet<i32> = leds
            .iter()
            .filter_map(|s| match s {
                Figure::Dot { x, .. } => Some(*x as i32),
                _ => None,
            })
            .collect();
        // Two slots of 50 px: nine LED columns each.
        assert_eq!(xs.len(), 18);
    }

    #[test]
    fn pixel_bars_stack_whole_blocks() {
        let b = Bars::new(vec![60.0], 60.0, rgb(0x5cc3d6));
        let blocks = b.shapes(PaintMode::Pixel, 60.0, 36.0);
        assert_eq!(blocks.len(), 6);
        assert!(blocks
            .iter()
            .all(|s| matches!(s, Figure::Rect { h, .. } if *h == look::PIXEL - 1.0)));
    }
}

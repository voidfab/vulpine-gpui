//! A heatmap: rows x columns of intensities (0..1), each cell mixed from an empty color to a hot one.

use gpui::Rgba;

use super::Chart;
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// The gutter between cells, in px.
pub const GUTTER: f32 = 1.0;

/// `rows` x `cols` intensities, row after row, each 0..1 (a missing or broken one reads as 0).
#[derive(Clone, Debug, PartialEq)]
pub struct Heat {
    pub rows: usize,
    pub cols: usize,
    pub cells: Vec<f32>,
    pub empty: Rgba,
    pub hot: Rgba,
}

impl Heat {
    pub fn new(rows: usize, cols: usize, cells: Vec<f32>, empty: Rgba, hot: Rgba) -> Self {
        Heat {
            rows,
            cols,
            cells,
            empty,
            hot,
        }
    }

    /// The intensity at (`row`, `col`), clamped to 0..1; 0 when missing or not a number.
    pub fn value(&self, row: usize, col: usize) -> f32 {
        if row >= self.rows || col >= self.cols {
            return 0.0;
        }
        match self.cells.get(row * self.cols + col) {
            Some(v) if v.is_finite() => v.clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    /// A cell's color: `empty` at 0, `hot` at 1, mixed per channel between.
    pub fn color(&self, v: f32) -> Rgba {
        let v = v.clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * v;
        Rgba {
            r: mix(self.empty.r, self.hot.r),
            g: mix(self.empty.g, self.hot.g),
            b: mix(self.empty.b, self.hot.b),
            a: mix(self.empty.a, self.hot.a),
        }
    }

    /// Cell (`row`, `col`)'s slot in a `w` x `h` box: (x, y, width, height), the gutter not taken out.
    pub fn slot(&self, row: usize, col: usize, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let (cw, ch) = (w / self.cols.max(1) as f32, h / self.rows.max(1) as f32);
        (col as f32 * cw, row as f32 * ch, cw, ch)
    }

    fn each(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        (0..self.rows).flat_map(move |r| (0..self.cols).map(move |c| (r, c)))
    }
}

impl Chart for Heat {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 || self.rows == 0 || self.cols == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let g = GUTTER;
        match look {
            PaintMode::Flat | PaintMode::Crt | PaintMode::Pixel => {
                for (r, c) in self.each() {
                    let (x, y, cw, ch) = self.slot(r, c, w, h);
                    let mut v = self.value(r, c);
                    if look == PaintMode::Pixel {
                        // Four steps, square corners.
                        v = (v * 4.0).round() / 4.0;
                    }
                    out.push(Figure::Rect {
                        x: x + g / 2.0,
                        y: y + g / 2.0,
                        w: cw - g,
                        h: ch - g,
                        color: self.color(v),
                        radius: if look == PaintMode::Pixel { 0.0 } else { 2.0 },
                    });
                }
                if look == PaintMode::Crt {
                    out = look::crt(out, w, h);
                }
            }
            PaintMode::Dither => {
                // The empty ground, then the hot color at the cell's intensity in three levels against blue noise, on
                // the box's one cell grid so neighbouring cells' grains meet. That grid is centred in the box, so the
                // first and the last column of cells keep the same margin.
                let tune = look::DitherTune::chosen();
                let cells = look::Cells::square(tune.cell, w, h);
                for (r, c) in self.each() {
                    let (x, y, cw, ch) = self.slot(r, c, w, h);
                    out.push(Figure::Rect {
                        x: x + g / 2.0,
                        y: y + g / 2.0,
                        w: cw - g,
                        h: ch - g,
                        color: self.empty,
                        radius: 0.0,
                    });
                    let v = self.value(r, c);
                    let (gx_lo, gx_hi) = cells.columns_inside(x + g / 2.0, x + cw - g / 2.0);
                    let (gy0, gy1) = cells.rows_inside(y + g / 2.0, y + ch - g / 2.0);
                    for gy in gy0..gy1 {
                        for gx in gx_lo..gx_hi {
                            let level = look::dither_level(&tune, v, gx as u32, gy as u32);
                            let at = (cells.x(gx), cells.y(gy));
                            out.extend(look::dither_cell_at(&tune, at, level, self.hot));
                        }
                    }
                }
            }
            PaintMode::DotMatrix => {
                // An unlit cell still shows its LED (10 %); a hot one blooms.
                let tune = look::DotTune::DEFAULT;
                for (r, c) in self.each() {
                    let (x, y, cw, ch) = self.slot(r, c, w, h);
                    let v = self.value(r, c);
                    let (cx, cy, radius) =
                        (x + cw / 2.0, y + ch / 2.0, (cw.min(ch) * 0.36).max(0.5));
                    if v > 0.6 {
                        out.push(Figure::Dot {
                            x: cx,
                            y: cy,
                            r: radius * 1.45,
                            color: with_alpha(self.hot, tune.bloom.1 * v),
                        });
                    }
                    out.push(Figure::Dot {
                        x: cx,
                        y: cy,
                        r: radius,
                        color: with_alpha(self.hot, tune.off + (1.0 - tune.off) * v),
                    });
                }
            }
            PaintMode::Ascii => {
                // Each glyph the density ramp's for the cell under its centre (a luminance you read as text), the
                // cooler half at a lower alpha (a colour per cell band), on whole 8 x 16 px cells.
                let tune = look::AsciiTune::DEFAULT;
                // The glyph grid centred across the box.
                let cells = look::Cells::floor(tune.cell, w, h);
                let (cols, rows) = (cells.cols, cells.rows);
                if cols == 0 || rows == 0 {
                    return out;
                }
                let (mut cool, mut warm) = (Vec::with_capacity(rows), Vec::with_capacity(rows));
                for tr in 0..rows {
                    let r = ((tr * 2 + 1) * self.rows / (rows * 2)).min(self.rows - 1);
                    let (mut c_line, mut w_line) = (String::new(), String::new());
                    for tc in 0..cols {
                        // The cell under the glyph's centre; a centre on the line between two cells reads the
                        // one nearer the box's middle, so the row reads the same from either end.
                        let (num, den) = ((tc * 2 + 1) * self.cols, cols * 2);
                        let tie = num % den == 0 && tc * 2 + 1 > cols;
                        let c = (num / den - usize::from(tie)).min(self.cols - 1);
                        let v = self.value(r, c);
                        let glyph = look::ramp(v);
                        let (here, there) = if v < 0.5 {
                            (&mut c_line, &mut w_line)
                        } else {
                            (&mut w_line, &mut c_line)
                        };
                        here.push(glyph);
                        there.push(' ');
                    }
                    cool.push(c_line);
                    warm.push(w_line);
                }
                let mut text =
                    look::ascii_rows(&tune, cool, with_alpha(self.hot, self.hot.a * 0.62));
                text.extend(look::ascii_rows(&tune, warm, self.hot));
                out.extend(cells.place(text));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn heat() -> Heat {
        Heat::new(
            2,
            3,
            vec![0.0, 0.5, 1.0, f32::NAN, 2.0, -1.0],
            rgb(0x000000),
            rgb(0xffffff),
        )
    }

    #[test]
    fn cells_read_clamped_and_mix_from_empty_to_hot() {
        let h = heat();
        assert_eq!(
            (h.value(0, 0), h.value(0, 1), h.value(0, 2)),
            (0.0, 0.5, 1.0)
        );
        assert_eq!(
            (h.value(1, 0), h.value(1, 1), h.value(1, 2), h.value(5, 5)),
            (0.0, 1.0, 0.0, 0.0)
        );
        assert_eq!(h.color(0.0), rgb(0x000000));
        assert_eq!(h.color(1.0), rgb(0xffffff));
        assert!((h.color(0.5).g - 0.5).abs() < 1e-6);
    }

    #[test]
    fn cells_tile_the_box_row_after_row() {
        let h = heat();
        assert_eq!(h.slot(0, 0, 300.0, 100.0), (0.0, 0.0, 100.0, 50.0));
        assert_eq!(h.slot(1, 2, 300.0, 100.0), (200.0, 50.0, 100.0, 50.0));
        assert_eq!(h.shapes(PaintMode::Flat, 300.0, 100.0).len(), 6);
    }

    #[test]
    fn the_ascii_grid_fills_its_box_in_the_density_ramp() {
        // Two columns in a box wide enough for many glyphs: every glyph row drawn, the left half cold (blank), the
        // right half the ramp's fullest glyph in the full ink.
        let h = Heat::new(1, 2, vec![0.0, 1.0], rgb(0x000000), rgb(0xffffff));
        let (cols, rows) = look::AsciiTune::DEFAULT.grid(300.0, 60.0);
        let shapes = h.shapes(PaintMode::Ascii, 300.0, 60.0);
        let lines: Vec<(&str, f32)> = shapes
            .iter()
            .filter_map(|s| match s {
                Figure::Text { text, color, .. } => Some((text.as_str(), color.a)),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), rows, "every glyph row, warm only");
        for (line, alpha) in lines {
            assert_eq!(line.chars().count(), cols, "{line:?}");
            assert!(
                line.starts_with(' ') && line.ends_with('@') && alpha == 1.0,
                "{line:?}"
            );
        }
    }

    #[test]
    fn a_hotter_cell_dithers_denser() {
        let h = Heat::new(1, 2, vec![0.2, 0.9], rgb(0x000000), rgb(0xffffff));
        let shapes = h.shapes(PaintMode::Dither, 120.0, 60.0);
        let lit = |x0: f32, x1: f32| {
            shapes
                .iter()
                .filter(|s| matches!(s, Figure::Rect { x, color, .. } if *color == rgb(0xffffff) && *x >= x0 && *x < x1))
                .count()
        };
        assert!(lit(60.0, 120.0) > 2 * lit(0.0, 60.0));
    }
}

//! A step area. A value held flat between readings and stepping at each (memory as it is sampled), the area under it
//! filled, a dashed limit across. The fill is where this chart's treatment goes: a [`Fill::Dither`] fills only the area
//! with an ordered dither that thins toward the floor, while the line stays a crisp, softly glowing stroke, whatever
//! the panel's look.
//!
//! `reveal` (0..1) draws the line and its area from the left edge to that share of the width.

use gpui::Rgba;

use super::cell_grid;
use super::fx::{self, glow};
use super::{share, Chart};
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// How the area under the line is filled in the flat look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fill {
    /// A flat wash.
    Wash(Rgba),
    /// An ordered dither of this color, densest at the line, thinning to the floor.
    Dither(Rgba),
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepArea {
    pub values: Vec<f32>,
    pub range: (f32, f32),
    pub line: Rgba,
    pub fill: Fill,
    pub limit: Option<(f32, Rgba)>,
    pub reveal: f32,
}

impl StepArea {
    pub fn new(values: Vec<f32>, range: (f32, f32), line: Rgba) -> Self {
        StepArea {
            values,
            range,
            line,
            fill: Fill::Wash(with_alpha(line, 0.14)),
            limit: None,
            reveal: 1.0,
        }
    }

    pub fn fill(mut self, fill: Fill) -> Self {
        self.fill = fill;
        self
    }

    pub fn limit(mut self, value: f32, color: Rgba) -> Self {
        self.limit = Some((value, color));
        self
    }

    pub fn reveal(mut self, reveal: f32) -> Self {
        self.reveal = reveal;
        self
    }

    fn y(&self, v: f32, h: f32) -> f32 {
        h * (1.0 - share(v, self.range))
    }

    /// The stepped outline in a `w` x `h` box, up to the reveal: each value holds its slot's width, then steps.
    pub fn outline(&self, w: f32, h: f32) -> Vec<(f32, f32)> {
        let n = self.values.len();
        if n == 0 {
            return Vec::new();
        }
        let r = if self.reveal.is_finite() {
            self.reveal.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let end = w * r;
        let slot = w / n as f32;
        let mut pts = Vec::with_capacity(2 * n);
        for (i, v) in self.values.iter().enumerate() {
            let (x0, x1) = (i as f32 * slot, (i + 1) as f32 * slot);
            if x0 >= end {
                break;
            }
            let y = self.y(*v, h);
            pts.push((x0, y));
            pts.push((x1.min(end), y));
        }
        pts
    }
}

impl Chart for StepArea {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 || self.values.is_empty() {
            return Vec::new();
        }
        let pts = self.outline(w, h);
        let mut out = Vec::new();
        if let Some((value, color)) = self.limit {
            let y = self.y(value, h).clamp(0.5, h - 0.5);
            out.extend(fx::relook(
                vec![Figure::Line {
                    points: vec![(0.0, y), (w, y)],
                    width: 1.0,
                    color,
                    dashed: true,
                }],
                look,
                w,
                h,
            ));
        }
        if pts.len() < 2 {
            return out;
        }
        // Keep the buckets fixed throughout a reveal. Pad unseen data with the last known
        // reading so an extremum in the hidden part of a bucket cannot leak into the prefix.
        let end = pts.last().map_or(0.0, |p| p.0);
        let n = self.values.len();
        let last = ((end / w * n as f32 - 1e-4).ceil() as usize)
            .saturating_sub(1)
            .min(n - 1);
        let levels =
            |cols| cell_grid::envelope(n, cols, |i| share(self.values[i.min(last)], self.range));
        if look == PaintMode::Ascii {
            let grid = look::Cells::floor(look::AsciiTune::DEFAULT.cell, w, h);
            let (cols, rows) = (grid.cols, grid.rows);
            if cols == 0 || rows == 0 {
                return out;
            }
            let mut shares = levels(cols);
            for (c, share) in shares.iter_mut().enumerate() {
                if grid.t(c) > end / w {
                    *share = 0.0;
                }
            }
            out.extend(fx::ascii_at(
                look::ascii_columns(&shares, rows),
                grid.x0,
                grid.y0,
                self.line,
            ));
            return out;
        }
        let dither_fill = |color: Rgba, out: &mut Vec<Figure>| {
            let grid = look::Cells::square_floor(look::DITHER_CELL, w, h);
            let cols = grid.columns_inside(0.0, end).1;
            let tops = levels(grid.cols)
                .into_iter()
                .take(cols)
                .map(|level| (h * (1.0 - level) - grid.y0 + 1.0).max(0.0))
                .collect::<Vec<_>>();
            out.extend(grid.place(look::dither_span(0, 0.0, &tops, grid.size().1, 0.85, color)));
        };
        match (look, self.fill) {
            (PaintMode::Flat, Fill::Wash(color)) | (PaintMode::Crt, Fill::Wash(color)) => {
                let mut area = pts.clone();
                area.push((pts.last().map_or(0.0, |p| p.0), h));
                area.push((0.0, h));
                out.push(Figure::Area {
                    points: area,
                    color,
                });
            }
            (PaintMode::Flat, Fill::Dither(color)) | (PaintMode::Dither, Fill::Dither(color)) => {
                dither_fill(color, &mut out)
            }
            (PaintMode::Dither, Fill::Wash(_)) => dither_fill(with_alpha(self.line, 0.8), &mut out),
            (PaintMode::Crt, Fill::Dither(color)) => {
                let mut area = pts.clone();
                area.push((pts.last().map_or(0.0, |p| p.0), h));
                area.push((0.0, h));
                out.push(Figure::Area {
                    points: area,
                    color: with_alpha(color, 0.16),
                });
            }
            (PaintMode::DotMatrix, _) => {
                let grid = look::Cells::square_floor(look::DOT_PITCH, w, h);
                for (c, level) in levels(grid.cols)
                    .into_iter()
                    .take(grid.columns_inside(0.0, end).1)
                    .enumerate()
                {
                    let lit = (level * grid.rows as f32).round() as u32;
                    out.extend(look::led_column(
                        grid.centre(c, 0).0,
                        h,
                        grid.rows as u32,
                        lit,
                        self.line,
                    ));
                }
                return out;
            }
            (PaintMode::Pixel, _) => {
                let q = look::PIXEL;
                let grid = look::Cells::square_floor(q, w, h);
                for (c, level) in levels(grid.cols)
                    .into_iter()
                    .take(grid.columns_inside(0.0, end).1)
                    .enumerate()
                {
                    let rows = (level * grid.rows as f32).round() as usize;
                    for depth in 0..rows {
                        // A bright leading tile, the body falling away toward the baseline in three terraces.
                        let alpha = match depth {
                            0 => 1.0,
                            1 => 0.54,
                            _ if depth * 2 < rows => 0.34,
                            _ => 0.19,
                        };
                        out.push(Figure::Rect {
                            x: grid.x(c) + 0.5,
                            y: grid.y(grid.rows - rows + depth) + 0.5,
                            w: q - 1.0,
                            h: q - 1.0,
                            color: with_alpha(self.line, self.line.a * alpha),
                            radius: 0.0,
                        });
                    }
                }
                return out;
            }
            (PaintMode::Ascii, _) => {}
        }
        let line = vec![Figure::Line {
            points: pts,
            width: 1.6,
            color: self.line,
            dashed: false,
        }];
        if look == PaintMode::Flat {
            out.extend(glow(&line, 1.5, 0.35, w, h));
        }
        out.extend(fx::relook(line, look, w, h));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn mem() -> StepArea {
        StepArea::new(
            vec![420.0, 440.0, 470.0, 500.0, 530.0, 560.0, 590.0, 612.0],
            (0.0, 1024.0),
            rgb(0x58e0c0),
        )
        .limit(900.0, rgb(0xffb020))
    }

    #[test]
    fn the_outline_steps_and_the_reveal_cuts_it() {
        let o = mem().outline(80.0, 100.0);
        assert_eq!(o.len(), 16);
        assert_eq!(o[1].1, o[0].1);
        assert!(o[2].1 < o[1].1);
        let half = mem().reveal(0.5).outline(80.0, 100.0);
        assert_eq!(half.last().map(|p| p.0), Some(40.0));
    }

    #[test]
    fn the_dither_fill_stays_under_the_line() {
        let shapes = mem()
            .fill(Fill::Dither(rgb(0x58e0c0)))
            .shapes(PaintMode::Flat, 120.0, 80.0);
        let cells = shapes
            .iter()
            .filter(|s| matches!(s, Figure::Rect { .. }))
            .count();
        assert!(cells > 20);
    }

    #[test]
    fn every_look_paints_inside_the_box_and_only_ascii_writes() {
        for fill in [Fill::Wash(rgb(0x163a33)), Fill::Dither(rgb(0x58e0c0))] {
            for look in PaintMode::ALL {
                let shapes = mem().fill(fill).shapes(look, 260.0, 90.0);
                assert!(!shapes.is_empty(), "{look:?}");
                fx::inside(&shapes, 260.0, 90.0).unwrap_or_else(|e| panic!("{look:?}: {e}"));
                let text = shapes.iter().any(|s| matches!(s, Figure::Text { .. }));
                assert_eq!(text, look == PaintMode::Ascii, "{look:?}");
            }
        }
    }
}

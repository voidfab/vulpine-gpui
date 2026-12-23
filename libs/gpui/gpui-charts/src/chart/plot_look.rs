//! [`Plot`] follows the chosen look. `plot::plot` still paints the flat picture it always has; [`crate::chart::chart`]
//! over a `Plot` paints it in any look, so a page that draws its plots through `chart` changes with the Looks page like
//! every other chart.
//!
//! Flat and CRT keep the lines (CRT glows them); dither, dot matrix and pixel resample the first series into columns
//! across the box (the area under it dithered, LEDs lit to it, stepped blocks along it) with the other series as thin
//! lines over it; ASCII draws the first series as block glyphs. Guides are dashed in every look but ASCII, marks are
//! dots (squares in pixels).

use crate::plot::{Guide, Plot};
use vulpine_gpui_components::look::{self, Figure};
use vulpine_gpui_looks::paint::PaintMode;

use super::Chart;

impl Plot {
    /// Each interrupted stroke owns only its measured span. In particular the
    /// gridded looks must not extend their end columns through a missing run.
    pub(super) fn run_shapes(mut self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let mut out = self.guide_lines(w, h);
        for series in std::mem::take(&mut self.series) {
            let (Some(&a), Some(&b)) = (series.points.first(), series.points.last()) else {
                continue;
            };
            let (x, y) = self.to_px(a, w, h);
            let span = self.to_px(b, w, h).0 - x;
            if series.points.len() == 1 {
                out.push(Figure::Dot {
                    x,
                    y,
                    r: series.width.max(1.),
                    color: series.color,
                });
            } else if span < look::PIXEL || matches!(look, PaintMode::Flat | PaintMode::Crt) {
                out.push(self.stroke(&series, w, h, 1.));
            } else {
                let segment = Plot {
                    x: (a.0, b.0),
                    y: self.y,
                    series: vec![series],
                    guides: Vec::new(),
                    marks: Vec::new(),
                };
                out.extend(look::shift(segment.shapes(look, span, h), x, 0.));
            }
        }
        if look == PaintMode::Crt {
            look::crt(out, w, h)
        } else {
            out
        }
    }

    /// The first series' y share (0 bottom, 1 top) at fraction `t` across the x range, linear between its points
    /// (taken in x order); `None` with no first series.
    fn share_at(&self, t: f32) -> Option<f32> {
        let series = self.series.first()?;
        let mut points: Vec<(f32, f32)> = series
            .points
            .iter()
            .copied()
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .collect();
        if points.is_empty() {
            return None;
        }
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        let x = self.x.0 + (self.x.1 - self.x.0) * t.clamp(0.0, 1.0);
        let y = match points.iter().position(|p| p.0 >= x) {
            None => points[points.len() - 1].1,
            Some(0) => points[0].1,
            Some(i) => {
                let (a, b) = (points[i - 1], points[i]);
                let span = b.0 - a.0;
                if span <= 0.0 {
                    b.1
                } else {
                    a.1 + (b.1 - a.1) * (x - a.0) / span
                }
            }
        };
        Some(super::share(y, self.y))
    }

    fn guide_lines(&self, w: f32, h: f32) -> Vec<Figure> {
        self.guides
            .iter()
            .map(|guide| {
                let (from, to, color) = match *guide {
                    Guide::X(x, color) => (
                        self.to_px((x, self.y.0), w, h),
                        self.to_px((x, self.y.1), w, h),
                        color,
                    ),
                    Guide::Y(y, color) => (
                        self.to_px((self.x.0, y), w, h),
                        self.to_px((self.x.1, y), w, h),
                        color,
                    ),
                };
                Figure::Line {
                    points: vec![from, to],
                    width: 1.0,
                    color,
                    dashed: true,
                }
            })
            .collect()
    }

    fn series_lines(&self, w: f32, h: f32, skip_first: bool, width_scale: f32) -> Vec<Figure> {
        self.series
            .iter()
            .skip(usize::from(skip_first))
            .filter(|s| !s.points.is_empty())
            .map(|s| self.stroke(s, w, h, width_scale))
            .collect()
    }

    fn stroke(&self, s: &crate::plot::Series, w: f32, h: f32, width_scale: f32) -> Figure {
        Figure::Line {
            points: s.points.iter().map(|p| self.to_px(*p, w, h)).collect(),
            width: s.width * width_scale,
            color: s.color,
            dashed: false,
        }
    }

    fn mark_dots(&self, w: f32, h: f32, square: bool) -> Vec<Figure> {
        self.marks
            .iter()
            .map(|m| {
                let (x, y) = self.to_px(m.at, w, h);
                let r = m.radius.max(0.5);
                if square {
                    let (x, y) = (
                        (x - r).clamp(0.0, (w - 2.0 * r).max(0.0)),
                        (y - r).clamp(0.0, (h - 2.0 * r).max(0.0)),
                    );
                    Figure::Rect {
                        x,
                        y,
                        w: (2.0 * r).min(w),
                        h: (2.0 * r).min(h),
                        color: m.color,
                        radius: 0.0,
                    }
                } else {
                    Figure::Dot {
                        x,
                        y,
                        r,
                        color: m.color,
                    }
                }
            })
            .collect()
    }
}

impl Chart for Plot {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        let first = self.series.first().map(|s| s.color);
        let mut out = Vec::new();
        match (look, first) {
            (PaintMode::Flat, _) | (_, None) => {
                out.extend(self.guide_lines(w, h));
                out.extend(self.series_lines(w, h, false, 1.0));
                out.extend(self.mark_dots(w, h, false));
            }
            (PaintMode::Crt, Some(_)) => {
                let mut lines = self.guide_lines(w, h);
                lines.extend(self.series_lines(w, h, false, 1.0));
                lines.extend(self.mark_dots(w, h, false));
                out = look::crt(lines, w, h);
            }
            (PaintMode::Dither, Some(color)) => {
                // The first series is the area's solid 1-bit edge; the others stay thin lines over it.
                out.extend(look::dither_curve(
                    &look::DitherTune::chosen(),
                    w,
                    h,
                    |t| self.share_at(t).unwrap_or(0.0),
                    color,
                ));
                out.extend(self.guide_lines(w, h));
                out.extend(self.series_lines(w, h, true, 0.75));
                out.extend(self.mark_dots(w, h, false));
            }
            (PaintMode::DotMatrix, Some(color)) => {
                // The LED columns centred across the box.
                let cells = look::Cells::square_floor(look::DOT_PITCH, w, h);
                let rows = cells.rows as u32;
                for c in 0..cells.cols {
                    let lit =
                        (self.share_at(cells.t(c)).unwrap_or(0.0) * rows as f32).round() as u32;
                    out.extend(look::led_column(cells.centre(c, 0).0, h, rows, lit, color));
                }
                out.extend(self.series_lines(w, h, true, 0.75));
            }
            (PaintMode::Pixel, Some(color)) => {
                let q = look::PIXEL;
                // The block columns centred across the box.
                let cells = look::Cells::square_floor(q, w, h);
                let top_step = (h / q).floor().max(1.0);
                for c in 0..cells.cols {
                    let steps = (self.share_at(cells.t(c)).unwrap_or(0.0) * h / q)
                        .round()
                        .clamp(1.0, top_step);
                    out.push(Figure::Rect {
                        x: cells.x(c),
                        y: h - steps * q,
                        w: q - 1.0,
                        h: q - 1.0,
                        color,
                        radius: 0.0,
                    });
                }
                out.extend(self.guide_lines(w, h));
                out.extend(self.series_lines(w, h, true, 1.0));
                out.extend(self.mark_dots(w, h, true));
            }
            (PaintMode::Ascii, Some(color)) => {
                // The first series in shape-matched glyphs over a density ramp.
                out.extend(look::ascii_curve_shapes(
                    &look::AsciiTune::DEFAULT,
                    w,
                    h,
                    |t| self.share_at(t).unwrap_or(0.0),
                    color,
                    None,
                ));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plot::{Mark, Series};
    use vulpine_gpui_components::theme::rgb;

    fn curve() -> Plot {
        Plot {
            x: (0.0, 1.0),
            y: (0.0, 1.0),
            series: vec![
                Series {
                    points: (0..=20)
                        .map(|i| {
                            let x = i as f32 / 20.0;
                            (x, x * x)
                        })
                        .collect(),
                    color: rgb(0xff7a3d),
                    width: 1.6,
                },
                Series {
                    points: vec![(0.0, 0.5), (1.0, 0.5)],
                    color: rgb(0x5cc3d6),
                    width: 1.0,
                },
            ],
            guides: vec![Guide::Y(0.9, rgb(0x97a0ad)), Guide::X(0.25, rgb(0x97a0ad))],
            marks: vec![Mark {
                at: (0.5, 0.25),
                color: rgb(0xe7eaef),
                radius: 3.0,
            }],
        }
    }

    fn corners(shape: &Figure) -> Vec<(f32, f32)> {
        match shape {
            Figure::Line { points, .. } | Figure::Area { points, .. } => points.clone(),
            Figure::Rect { x, y, w, h, .. } => vec![(*x, *y), (x + w, y + h)],
            Figure::Dot { x, y, .. } | Figure::Text { x, y, .. } => vec![(*x, *y)],
        }
    }

    #[test]
    fn no_look_extends_a_measured_run_across_a_gap() {
        let mut p = curve();
        p.guides.clear();
        p.marks.clear();
        p.series[0].points = vec![(0., 0.3), (0.25, 0.9)];
        p.series[1].points = vec![(0.75, 0.7), (1., 0.6)];
        for mode in PaintMode::ALL {
            let shapes = p.clone().run_shapes(mode, 240., 96.);
            let mut sides = [false; 2];
            for shape in shapes {
                // The monitor's scan lines span the glass; they are not readings.
                if mode == PaintMode::Crt
                    && matches!(&shape, Figure::Rect { w, h, .. } if *w == 240. && *h <= 1.)
                {
                    continue;
                }
                let positions = corners(&shape);
                let left = positions.iter().all(|p| p.0 <= 61.);
                let right = positions.iter().all(|p| p.0 >= 179.);
                assert!(left || right, "{mode:?}: {shape:?}");
                sides[usize::from(right)] = true;
            }
            assert_eq!(sides, [true, true], "{mode:?}");
        }
    }

    #[test]
    fn a_plot_paints_inside_its_box_in_every_look_and_text_only_in_ascii() {
        let (w, h) = (240.0, 96.0);
        let plot = curve();
        for look in PaintMode::ALL {
            let shapes = plot.shapes(look, w, h);
            assert!(!shapes.is_empty(), "{look:?}");
            for shape in &shapes {
                for (x, y) in corners(shape) {
                    assert!(
                        (-0.01..=w + 0.01).contains(&x) && (-0.01..=h + 0.01).contains(&y),
                        "{look:?}: ({x}, {y}) outside: {shape:?}"
                    );
                }
            }
            let text = shapes.iter().any(|s| matches!(s, Figure::Text { .. }));
            assert_eq!(text, look == PaintMode::Ascii, "{look:?}");
        }
        assert!(plot.shapes(PaintMode::Dither, 0.0, 10.0).is_empty());
    }

    #[test]
    fn the_flat_look_is_the_plot_as_it_always_painted() {
        let plot = curve();
        let shapes = plot.shapes(PaintMode::Flat, 100.0, 50.0);
        // Two guides, two series, one mark, in plot.rs's order.
        assert_eq!(shapes.len(), 5);
        assert!(
            matches!(&shapes[0], Figure::Line { dashed: true, points, .. } if points[0].1 == plot.to_px((0.0, 0.9), 100.0, 50.0).1)
        );
        assert!(matches!(&shapes[2], Figure::Line { dashed: false, width, .. } if *width == 1.6));
        assert!(matches!(shapes[4], Figure::Dot { r, .. } if r == 3.0));
    }

    #[test]
    fn the_dot_matrix_lights_more_where_the_first_series_is_higher() {
        let shapes = curve().shapes(PaintMode::DotMatrix, 100.0, 50.0);
        let lit = |lo: f32, hi: f32| {
            shapes
                .iter()
                .filter(|s| matches!(s, Figure::Dot { x, color, .. } if *x >= lo && *x < hi && color.a > 0.4))
                .count()
        };
        assert!(lit(80.0, 100.0) > lit(0.0, 20.0));
    }

    #[test]
    fn a_plot_with_no_series_draws_its_guides_and_marks_in_any_look() {
        let mut plot = curve();
        plot.series.clear();
        for look in PaintMode::ALL {
            let shapes = plot.shapes(look, 100.0, 50.0);
            assert_eq!(shapes.len(), 3, "{look:?}");
        }
    }
}

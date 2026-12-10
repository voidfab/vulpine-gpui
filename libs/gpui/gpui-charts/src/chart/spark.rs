//! A sparkline: a line of values over a box, its area filled, an optional dashed guide (a budget) and a dot on the
//! last value.

use gpui::Rgba;

use super::{at, share, Chart};
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// A line of values, left to right in order, `range` from the box's bottom to its top.
#[derive(Clone, Debug, PartialEq)]
pub struct Sparkline {
    pub values: Vec<f32>,
    /// The value at the box's bottom and at its top.
    pub range: (f32, f32),
    /// The line's color (the dot's, the dither's, the LEDs', the glyphs').
    pub line: Rgba,
    /// The flat look's area under the line.
    pub area: Rgba,
    /// A dashed line across the box at one value, and its color.
    pub guide: Option<(f32, Rgba)>,
}

impl Sparkline {
    /// `values` across `range` in `line`, the area the line at 14 %, no guide.
    pub fn new(values: Vec<f32>, range: (f32, f32), line: Rgba) -> Self {
        Sparkline {
            values,
            range,
            line,
            area: with_alpha(line, 0.14),
            guide: None,
        }
    }

    /// A dashed guide across the box at `value` (a budget), in `color`.
    pub fn guide(mut self, value: f32, color: Rgba) -> Self {
        self.guide = Some((value, color));
        self
    }

    /// The flat look's area color.
    pub fn area(mut self, color: Rgba) -> Self {
        self.area = color;
        self
    }

    /// Where value `i` falls in a `w` x `h` box: the first value on the left edge, the last on the right, a lone
    /// value in the middle; the range's bottom on the bottom edge, its top on the top edge.
    pub fn to_px(&self, i: usize, w: f32, h: f32) -> (f32, f32) {
        let n = self.values.len();
        let x = if n <= 1 {
            w / 2.0
        } else {
            w * i as f32 / (n - 1) as f32
        };
        let v = self.values.get(i).copied().unwrap_or(f32::NAN);
        (x, self.y(v, h))
    }

    fn y(&self, v: f32, h: f32) -> f32 {
        h * (1.0 - share(v, self.range))
    }

    /// Every value's point in a `w` x `h` box.
    pub fn points(&self, w: f32, h: f32) -> Vec<(f32, f32)> {
        (0..self.values.len())
            .map(|i| self.to_px(i, w, h))
            .collect()
    }

    /// The share (0..1) of the range at fraction `t` along the line.
    fn share_at(&self, t: f32) -> f32 {
        share(at(&self.values, t), self.range)
    }

    fn guide_line(&self, w: f32, h: f32) -> Option<Figure> {
        self.guide.map(|(value, color)| {
            let y = self.y(value, h);
            Figure::Line {
                points: vec![(0.0, y), (w, y)],
                width: 1.0,
                color,
                dashed: true,
            }
        })
    }

    fn stroke(&self, points: Vec<(f32, f32)>, width: f32) -> Figure {
        Figure::Line {
            points,
            width,
            color: self.line,
            dashed: false,
        }
    }
}

impl Chart for Sparkline {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 || self.values.is_empty() {
            return Vec::new();
        }
        let points = self.points(w, h);
        let mut out = Vec::new();
        match look {
            PaintMode::Flat => {
                let mut area = vec![(points[0].0, h)];
                area.extend(points.iter().copied());
                area.push((points[points.len() - 1].0, h));
                out.push(Figure::Area {
                    points: area,
                    color: self.area,
                });
                out.extend(self.guide_line(w, h));
                let (lx, ly) = points[points.len() - 1];
                out.push(self.stroke(points, 1.6));
                out.push(Figure::Dot {
                    x: lx,
                    y: ly,
                    r: 3.0,
                    color: self.line,
                });
            }
            PaintMode::Dither => {
                // The line is the area's solid 1-bit edge (no antialiased stroke over the cells).
                out.extend(look::dither_curve(
                    &look::DitherTune::chosen(),
                    w,
                    h,
                    |t| self.share_at(t),
                    self.line,
                ));
                out.extend(self.guide_line(w, h));
            }
            PaintMode::DotMatrix => {
                // The LED columns centred across the box.
                let cells = look::Cells::square_floor(look::DOT_PITCH, w, h);
                let rows = cells.rows as u32;
                for c in 0..cells.cols {
                    let lit = (self.share_at(cells.t(c)) * rows as f32).round() as u32;
                    let x = cells.centre(c, 0).0;
                    out.extend(look::led_column(x, h, rows, lit, self.line));
                }
            }
            PaintMode::Crt => {
                let mut lines: Vec<Figure> = self.guide_line(w, h).into_iter().collect();
                lines.push(self.stroke(points, 1.4));
                out = look::crt(lines, w, h);
            }
            PaintMode::Pixel => {
                let q = look::PIXEL;
                // The block columns centred across the box.
                let cells = look::Cells::square_floor(q, w, h);
                for c in 0..cells.cols {
                    let steps = (self.share_at(cells.t(c)) * h / q)
                        .round()
                        .clamp(1.0, (h / q).floor().max(1.0));
                    let top = h - steps * q;
                    let x = cells.x(c);
                    out.push(Figure::Rect {
                        x,
                        y: top,
                        w: q - 1.0,
                        h: q - 1.0,
                        color: self.line,
                        radius: 0.0,
                    });
                    out.push(Figure::Rect {
                        x,
                        y: top + q,
                        w: q - 1.0,
                        h: (steps - 1.0) * q - 1.0,
                        color: with_alpha(self.line, 0.22),
                        radius: 0.0,
                    });
                }
                out.retain(|s| !matches!(s, Figure::Rect { h, .. } if *h <= 0.0));
                out.extend(self.guide_line(w, h));
            }
            PaintMode::Ascii => {
                // The line in shape-matched glyphs over a density ramp, the guide a dotted row.
                out.extend(look::ascii_curve_shapes(
                    &look::AsciiTune::DEFAULT,
                    w,
                    h,
                    |t| self.share_at(t),
                    self.line,
                    self.guide
                        .map(|(value, color)| (share(value, self.range), color)),
                ));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn spark(values: &[f32]) -> Sparkline {
        Sparkline::new(values.to_vec(), (0.0, 100.0), rgb(0xff7a3d))
    }

    #[test]
    fn values_map_left_to_right_and_bottom_to_top() {
        let s = spark(&[0.0, 50.0, 100.0]);
        assert_eq!(s.to_px(0, 200.0, 40.0), (0.0, 40.0));
        assert_eq!(s.to_px(1, 200.0, 40.0), (100.0, 20.0));
        assert_eq!(s.to_px(2, 200.0, 40.0), (200.0, 0.0));
        // Outside the range: on the edge it passed. A lone value: the middle.
        let wide = spark(&[-20.0, 140.0]);
        assert_eq!(wide.points(10.0, 10.0), vec![(0.0, 10.0), (10.0, 0.0)]);
        assert_eq!(spark(&[50.0]).to_px(0, 10.0, 10.0), (5.0, 5.0));
    }

    #[test]
    fn the_flat_look_fills_under_the_line_draws_the_guide_and_ends_on_a_dot() {
        let s = spark(&[10.0, 90.0]).guide(50.0, rgb(0x97a0ad));
        let shapes = s.shapes(PaintMode::Flat, 100.0, 20.0);
        let Figure::Area { points, .. } = &shapes[0] else {
            panic!("{:?}", shapes[0])
        };
        assert_eq!(points.first(), Some(&(0.0, 20.0)));
        assert_eq!(points.last(), Some(&(100.0, 20.0)));
        assert!(
            matches!(&shapes[1], Figure::Line { dashed: true, points, .. } if points[0].1 == 10.0)
        );
        assert!(
            matches!(shapes.last(), Some(Figure::Dot { x, y, .. }) if *x == 100.0 && (*y - 2.0).abs() < 1e-4)
        );
    }

    #[test]
    fn the_dot_matrix_lights_more_leds_where_the_value_is_higher() {
        let s = spark(&[0.0, 100.0]);
        let shapes = s.shapes(PaintMode::DotMatrix, 50.0, 50.0);
        let lit = |x_max: f32, x_min: f32| {
            shapes
                .iter()
                .filter(|d| matches!(d, Figure::Dot { x, color, .. } if *x >= x_min && *x < x_max && color.a > 0.4))
                .count()
        };
        assert!(lit(50.0, 40.0) > lit(10.0, 0.0));
    }

    #[test]
    fn a_short_ascii_sparkline_is_a_block_sparkline_rising_to_the_right() {
        // One 16 px row (the Admin's turn legs are about 20 px tall): blocks in eighths, not a flat glyph line.
        let s = spark(&[0.0, 100.0]);
        let shapes = s.shapes(PaintMode::Ascii, 120.0, 20.0);
        let heights: Vec<f32> = shapes
            .iter()
            .map(|r| match r {
                Figure::Rect { h, .. } => *h,
                _ => unreachable!("a block sparkline is cells: {r:?}"),
            })
            .collect();
        assert!(heights.len() >= 14, "{heights:?}");
        assert!(heights.windows(2).all(|w| w[1] >= w[0]), "{heights:?}");
        assert!(heights.last().unwrap() > &(heights[0] * 4.0));
    }

    #[test]
    fn the_ascii_look_draws_its_line_in_glyphs_rising_to_the_right_over_a_fill() {
        let s = spark(&[0.0, 100.0]);
        // 15 x 4 cells of 8 x 16 px.
        let shapes = s.shapes(PaintMode::Ascii, 120.0, 64.0);
        let texts: Vec<(f32, &str, f32)> = shapes
            .iter()
            .filter_map(|t| match t {
                Figure::Text { y, text, color, .. } => Some((*y, text.as_str(), color.a)),
                _ => None,
            })
            .collect();
        let first_glyph = |text: &str| text.chars().position(|c| c != ' ').unwrap();
        let edge: Vec<&(f32, &str, f32)> = texts.iter().filter(|t| t.2 == 1.0).collect();
        let top = edge.iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        let bottom = edge.iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        assert!(first_glyph(top.1) > 7, "{top:?}");
        assert!(first_glyph(bottom.1) < 4, "{bottom:?}");
        assert!(texts.iter().any(|t| t.2 < 1.0), "a fill under the line");
    }
}

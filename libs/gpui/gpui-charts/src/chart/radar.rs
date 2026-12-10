//! A radar (the "Eval scorecard" card): N axes from the centre, the first straight up, polygon rings for the scale, the
//! values as a filled polygon with a dot at each vertex, and an optional dashed baseline polygon to compare against.
//! Numbers and colors in; the caller writes each axis's name and value at [`Radar::label_at`].

use gpui::Rgba;

use super::{share, Chart};
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// Values on N axes (at least 3) over one scale.
#[derive(Clone, Debug, PartialEq)]
pub struct Radar {
    pub values: Vec<f32>,
    /// The values to compare against, drawn dashed (the same length as `values`, else ignored).
    pub baseline: Option<Vec<f32>>,
    /// The scale every axis shares: `lo` at the centre, `hi` at the outer ring.
    pub range: (f32, f32),
    pub color: Rgba,
    /// The rings, the spokes and the baseline.
    pub grid: Rgba,
    /// How many rings (at least 1).
    pub rings: usize,
}

impl Radar {
    /// `values` over `range` in `color`, the grid in `grid`, four rings.
    pub fn new(values: Vec<f32>, range: (f32, f32), color: Rgba, grid: Rgba) -> Self {
        Radar {
            values,
            baseline: None,
            range,
            color,
            grid,
            rings: 4,
        }
    }

    pub fn baseline(mut self, baseline: Vec<f32>) -> Self {
        self.baseline = Some(baseline);
        self
    }

    /// The centre and the outer radius in a `w` x `h` box (a margin for the vertex dots).
    pub fn frame(&self, w: f32, h: f32) -> (f32, f32, f32) {
        (w / 2.0, h / 2.0, (w.min(h) / 2.0 - 4.0).max(1.0))
    }

    /// Axis `i`'s angle in radians, clockwise from straight up.
    pub fn axis_angle(&self, i: usize) -> f32 {
        let n = self.values.len().max(3) as f32;
        -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n
    }

    /// The point on axis `i` at `fraction` (0 centre, 1 outer ring).
    pub fn point(&self, i: usize, fraction: f32, w: f32, h: f32) -> (f32, f32) {
        let (cx, cy, r) = self.frame(w, h);
        let a = self.axis_angle(i);
        (cx + r * fraction * a.cos(), cy + r * fraction * a.sin())
    }

    /// Where axis `i`'s label goes: just past the outer ring, for the caller's own text.
    pub fn label_at(&self, i: usize, w: f32, h: f32) -> (f32, f32) {
        self.point(i, 1.18, w, h)
    }

    fn polygon(&self, values: &[f32], w: f32, h: f32) -> Vec<(f32, f32)> {
        values
            .iter()
            .enumerate()
            .map(|(i, v)| self.point(i, share(*v, self.range), w, h))
            .collect()
    }

    fn closed(mut points: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
        if let Some(first) = points.first().copied() {
            points.push(first);
        }
        points
    }

    /// The values' polygon, closed; empty under 3 axes.
    pub fn value_polygon(&self, w: f32, h: f32) -> Vec<(f32, f32)> {
        if self.values.len() < 3 {
            return Vec::new();
        }
        Radar::closed(self.polygon(&self.values, w, h))
    }

    fn baseline_polygon(&self, w: f32, h: f32) -> Option<Vec<(f32, f32)>> {
        let base = self.baseline.as_ref()?;
        (base.len() == self.values.len() && base.len() >= 3)
            .then(|| Radar::closed(self.polygon(base, w, h)))
    }

    fn grid_shapes(&self, w: f32, h: f32) -> Vec<Figure> {
        let n = self.values.len();
        let mut out = Vec::new();
        for k in 1..=self.rings.max(1) {
            let f = k as f32 / self.rings.max(1) as f32;
            out.push(Figure::Line {
                points: Radar::closed((0..n).map(|i| self.point(i, f, w, h)).collect()),
                width: 1.0,
                color: with_alpha(self.grid, if k == self.rings.max(1) { 0.9 } else { 0.5 }),
                dashed: false,
            });
        }
        for i in 0..n {
            out.push(Figure::Line {
                points: vec![self.point(i, 0.0, w, h), self.point(i, 1.0, w, h)],
                width: 1.0,
                color: with_alpha(self.grid, 0.35),
                dashed: false,
            });
        }
        out
    }

    /// Whether (`x`, `y`) lies inside the closed polygon `poly` (even-odd).
    fn inside(poly: &[(f32, f32)], x: f32, y: f32) -> bool {
        let mut inside = false;
        for pair in poly.windows(2) {
            let ((x1, y1), (x2, y2)) = (pair[0], pair[1]);
            if (y1 > y) != (y2 > y) && x < x1 + (y - y1) / (y2 - y1) * (x2 - x1) {
                inside = !inside;
            }
        }
        inside
    }
}

impl Chart for Radar {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 || self.values.len() < 3 {
            return Vec::new();
        }
        let poly = self.value_polygon(w, h);
        let vertices = &poly[..poly.len() - 1];
        let mut out = self.grid_shapes(w, h);
        if let Some(base) = self.baseline_polygon(w, h) {
            out.push(Figure::Line {
                points: base,
                width: 1.0,
                color: with_alpha(self.grid, 1.0),
                dashed: true,
            });
        }
        match look {
            PaintMode::Flat | PaintMode::Crt => {
                let mut lit = vec![
                    Figure::Area {
                        points: poly.clone(),
                        color: with_alpha(self.color, 0.16),
                    },
                    Figure::Line {
                        points: poly.clone(),
                        width: 1.5,
                        color: self.color,
                        dashed: false,
                    },
                ];
                lit.extend(vertices.iter().map(|(x, y)| Figure::Dot {
                    x: *x,
                    y: *y,
                    r: 2.5,
                    color: self.color,
                }));
                if look == PaintMode::Crt {
                    out.extend(look::crt(lit, w, h));
                } else {
                    out.extend(lit);
                }
            }
            PaintMode::Dither | PaintMode::Pixel => {
                let cell = if look == PaintMode::Pixel {
                    look::PIXEL
                } else {
                    look::DITHER_CELL
                };
                // The fill's cells on a grid with a line through the radar's centre both ways (it used to start at the
                // box's top-left corner), so a shape that is its own mirror is filled that way.
                let (cx, cy, r) = self.frame(w, h);
                let reach = (r / cell).ceil().max(1.0) as i32;
                for row in -reach..reach {
                    for col in -reach..reach {
                        let (left, top) = (cx + col as f32 * cell, cy + row as f32 * cell);
                        let (x, y) = (left + cell / 2.0, top + cell / 2.0);
                        if left < -0.01
                            || top < -0.01
                            || left + cell > w + 0.01
                            || top + cell > h + 0.01
                        {
                            continue;
                        }
                        if !Radar::inside(&poly, x, y) {
                            continue;
                        }
                        // The grain read by the column mirrored onto the right half: the same on both sides.
                        let gx = (if col < 0 { -col - 1 } else { col }) as u32;
                        let gy = (row + reach) as u32;
                        if look == PaintMode::Dither && !look::dither_lit(0.4, gx, gy) {
                            continue;
                        }
                        out.push(Figure::Rect {
                            x: left,
                            y: top,
                            w: cell - if look == PaintMode::Pixel { 1.0 } else { 0.6 },
                            h: cell - if look == PaintMode::Pixel { 1.0 } else { 0.6 },
                            color: with_alpha(
                                self.color,
                                if look == PaintMode::Pixel { 0.5 } else { 0.8 },
                            ),
                            radius: 0.0,
                        });
                    }
                }
                out.extend(vertices.iter().map(|(x, y)| Figure::Rect {
                    x: x - cell / 2.0,
                    y: y - cell / 2.0,
                    w: cell,
                    h: cell,
                    color: self.color,
                    radius: 0.0,
                }));
            }
            PaintMode::DotMatrix => {
                // LEDs along each edge of the value polygon
                for pair in poly.windows(2) {
                    let ((x1, y1), (x2, y2)) = (pair[0], pair[1]);
                    let len = ((x2 - x1).powi(2) + (y2 - y1).powi(2)).sqrt();
                    // A hair of slack: an edge and its mirror are the same length to a rounding error, and
                    // must hold the same number of LEDs.
                    let steps = (len / look::DOT_PITCH + 1e-3).floor().max(1.0) as usize;
                    out.extend((0..steps).map(|s| {
                        let t = s as f32 / steps as f32;
                        Figure::Dot {
                            x: x1 + (x2 - x1) * t,
                            y: y1 + (y2 - y1) * t,
                            r: look::DOT_RADIUS,
                            color: self.color,
                        }
                    }));
                }
            }
            PaintMode::Ascii => {
                // one bar per axis, in axis order
                let (cols, rows, _, _) = look::ascii_grid(w, h, look::ASCII_SIZE);
                if cols < 2 || rows == 0 {
                    return Vec::new();
                }
                let lines = self
                    .values
                    .iter()
                    .take(rows)
                    .map(|v| {
                        let lit = (share(*v, self.range) * cols as f32).round() as usize;
                        format!(
                            "{}{}",
                            "█".repeat(lit.min(cols)),
                            "░".repeat(cols - lit.min(cols))
                        )
                    })
                    .collect();
                // The bars centred across the box.
                let x0 = look::Cells::middle(look::AsciiTune::DEFAULT.cell, w, h).x0;
                return look::shift(
                    look::ascii_text(lines, look::ASCII_SIZE, self.color),
                    x0,
                    0.0,
                );
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn radar() -> Radar {
        Radar::new(
            vec![88.0, 83.0, 93.0, 95.0, 71.0, 78.0],
            (50.0, 100.0),
            rgb(0xa3e635),
            rgb(0x3f3f46),
        )
        .baseline(vec![85.0, 80.0, 90.0, 94.0, 68.0, 76.0])
    }

    #[test]
    fn the_first_axis_points_up_and_the_values_scale_from_the_centre() {
        let r = radar();
        let (w, h) = (200.0, 200.0);
        let (cx, cy, outer) = r.frame(w, h);
        let (x0, y0) = r.point(0, 1.0, w, h);
        assert!(
            (x0 - cx).abs() < 1e-3 && (y0 - (cy - outer)).abs() < 1e-3,
            "({x0}, {y0})"
        );
        // 88 on 50..100 is 0.76 of the way out
        let poly = r.value_polygon(w, h);
        assert_eq!(poly.len(), 7, "six vertices, closed");
        assert_eq!(poly.first(), poly.last());
        let (_, y) = poly[0];
        assert!((cy - y - 0.76 * outer).abs() < 1e-3, "{y}");
        // axis 3 of 6 points straight down
        let (x3, y3) = r.point(3, 1.0, w, h);
        assert!((x3 - cx).abs() < 1e-3 && y3 > cy);
        // a label sits outside the outer ring
        let (lx, ly) = r.label_at(1, w, h);
        assert!(((lx - cx).powi(2) + (ly - cy).powi(2)).sqrt() > outer);
    }

    #[test]
    fn flat_draws_rings_spokes_the_dashed_baseline_and_the_values() {
        let shapes = radar().shapes(PaintMode::Flat, 200.0, 200.0);
        let dashed = shapes
            .iter()
            .filter(|s| matches!(s, Figure::Line { dashed: true, .. }))
            .count();
        let dots = shapes
            .iter()
            .filter(|s| matches!(s, Figure::Dot { .. }))
            .count();
        let areas = shapes
            .iter()
            .filter(|s| matches!(s, Figure::Area { .. }))
            .count();
        assert_eq!((dashed, dots, areas), (1, 6, 1));
        // 4 rings + 6 spokes + baseline + area + outline + 6 dots
        assert_eq!(shapes.len(), 4 + 6 + 1 + 1 + 1 + 6);
        // a baseline of another length is left out
        let odd = Radar::new(vec![1.0, 2.0, 3.0], (0.0, 3.0), rgb(0), rgb(0)).baseline(vec![1.0]);
        assert!(!odd
            .shapes(PaintMode::Flat, 100.0, 100.0)
            .iter()
            .any(|s| matches!(s, Figure::Line { dashed: true, .. })));
    }

    #[test]
    fn under_three_axes_nothing_is_drawn_and_every_look_draws_six() {
        assert!(Radar::new(vec![1.0, 2.0], (0.0, 2.0), rgb(0), rgb(0))
            .shapes(PaintMode::Flat, 100.0, 100.0)
            .is_empty());
        for look in PaintMode::ALL {
            assert!(!radar().shapes(look, 180.0, 180.0).is_empty(), "{look:?}");
        }
        assert!(
            Radar::inside(&radar().value_polygon(200.0, 200.0), 100.0, 100.0),
            "the centre is inside"
        );
        assert!(!Radar::inside(
            &radar().value_polygon(200.0, 200.0),
            2.0,
            2.0
        ));
    }
}

//! Selective treatments, painted on one element and not the panel. A treatment is a small, hand-tuned shape transform:
//! a glow halo under lit marks, scanlines over one box, a bloom on one core, the ghosts a phosphor leaves behind a
//! moving mark. They are drawn in GPUI's own frame with paths and quads (no extra pass, no offscreen copy), so one
//! costs what its few extra quads cost and a panel at rest still draws 0 frames.
//!
//! [`relook`] is the other half: one chart's flat shapes (rects, dots, lines) repainted in any [`PaintMode`] (dithered,
//! as LEDs, through a CRT, in pixels), so a new chart writes its geometry once and its ASCII form by hand.
//!
//! Library-shaped: shapes and colors in, shapes out; nothing here knows what a chart means.

use gpui::Rgba;
use vulpine_gpui_looks::light::{Bloom, Emitter, Light};

use super::{cell_grid, Chart};
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// How a treatment's light is drawn: the painted halo (paths and quads in GPUI's frame), or the GPU light layer
/// (`vulpine_gpui_components::light`: the lit marks' blur in closed form, one quad under them in GPUI's pass).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlowPath {
    #[default]
    Painted,
    Gpu,
}

impl GlowPath {
    /// The GPU where this build has the light painter (macOS); painted elsewhere.
    pub fn resolved(self) -> GlowPath {
        if cfg!(target_os = "macos") {
            self
        } else {
            GlowPath::Painted
        }
    }

    pub fn is_gpu(self) -> bool {
        self.resolved() == GlowPath::Gpu
    }
}

/// A mark this bright (its color's luma times its alpha) or more emits light: a lit cell does, a dark track does not.
pub const LIT_LUMA: f32 = 0.3;

/// The GPU light's emitters for `shapes`: each lit rect a bar, each lit dot a disc, each lit line's segments bars,
/// its alpha as its gain. Text and areas emit nothing (a figure's light is its glyph skeleton, `light::glyph`).
pub fn emitters(shapes: &[Figure]) -> Vec<Emitter> {
    let lit = |c: &Rgba| (0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b) * c.a >= LIT_LUMA;
    let mut out = Vec::new();
    for shape in shapes {
        match shape {
            Figure::Rect {
                x, y, w, h, color, ..
            } if lit(color) => {
                out.push(Emitter::rect(*x, *y, *w, *h, *color).gain(color.a));
            }
            Figure::Dot { x, y, r, color } if lit(color) => {
                out.push(Emitter::disc(*x, *y, *r, *color).gain(color.a));
            }
            Figure::Line {
                points,
                width,
                color,
                dashed: false,
            } if lit(color) => {
                for pair in points.windows(2) {
                    out.push(
                        Emitter::segment(
                            [pair[0].0, pair[0].1],
                            [pair[1].0, pair[1].1],
                            *width,
                            *color,
                        )
                        .gain(color.a),
                    );
                }
            }
            _ => {}
        }
    }
    out
}

/// `a` to `b` per channel at `t` (0..1).
pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let m = |x: f32, y: f32| x + (y - x) * t;
    Rgba {
        r: m(a.r, b.r),
        g: m(a.g, b.g),
        b: m(a.b, b.b),
        a: m(a.a, b.a),
    }
}

/// The color at `t` (0..1) along evenly spaced `stops`; transparent for none.
pub fn ramp(stops: &[Rgba], t: f32) -> Rgba {
    match stops {
        [] => Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        },
        [only] => *only,
        _ => {
            let f = if t.is_finite() {
                t.clamp(0.0, 1.0)
            } else {
                0.0
            } * (stops.len() - 1) as f32;
            let i = (f.floor() as usize).min(stops.len() - 2);
            mix(stops[i], stops[i + 1], f - i as f32)
        }
    }
}

/// Halos for `shapes` in a `w` x `h` box (returned alone: paint them under the shapes). Two layers each: a wide faint
/// one `spread` px out at `alpha` / 2 and a tight one `spread` / 2 out at `alpha`, both in the mark's own color, so a
/// lit LED or bar reads as light without blurring its edge. A rect's halo is held inside the box; text gets offset
/// copies (a halo around the glyphs, the crisp core painted by the caller on top).
pub fn glow(shapes: &[Figure], spread: f32, alpha: f32, w: f32, h: f32) -> Vec<Figure> {
    let mut out = Vec::new();
    for (grow, a) in [(spread, alpha * 0.5), (spread * 0.5, alpha)] {
        for shape in shapes {
            match shape {
                Figure::Rect {
                    x,
                    y,
                    w: rw,
                    h: rh,
                    color,
                    radius,
                } => {
                    let (x0, y0) = ((x - grow).max(0.0), (y - grow).max(0.0));
                    let (x1, y1) = ((x + rw + grow).min(w), (y + rh + grow).min(h));
                    if x1 > x0 && y1 > y0 {
                        out.push(Figure::Rect {
                            x: x0,
                            y: y0,
                            w: x1 - x0,
                            h: y1 - y0,
                            color: with_alpha(*color, color.a * a),
                            radius: radius + grow,
                        });
                    }
                }
                Figure::Dot { x, y, r, color } => out.push(Figure::Dot {
                    x: *x,
                    y: *y,
                    r: r + grow,
                    color: with_alpha(*color, color.a * a),
                }),
                Figure::Line {
                    points,
                    width,
                    color,
                    dashed,
                } => out.push(Figure::Line {
                    points: points.clone(),
                    width: width + 2.0 * grow,
                    color: with_alpha(*color, color.a * a),
                    dashed: *dashed,
                }),
                Figure::Text {
                    x,
                    y,
                    text,
                    size,
                    color,
                } => {
                    let d = grow * 0.6;
                    for (dx, dy) in [
                        (d, 0.0),
                        (-d, 0.0),
                        (0.0, d),
                        (0.0, -d),
                        (d * 0.7, d * 0.7),
                        (-d * 0.7, d * 0.7),
                        (d * 0.7, -d * 0.7),
                        (-d * 0.7, -d * 0.7),
                    ] {
                        out.push(Figure::Text {
                            x: x + dx,
                            y: y + dy,
                            text: text.clone(),
                            size: *size,
                            color: with_alpha(*color, color.a * a * 0.5),
                        });
                    }
                }
                Figure::Area { .. } => {}
            }
        }
    }
    out
}

/// Dark 1 px lines every `pitch` px across one box (`x`, `y`, `w`, `h`) at `alpha`: the CRT's raster on a single
/// element (a hero number, a lit segment row), not the panel.
pub fn scanlines(x: f32, y: f32, w: f32, h: f32, pitch: f32, alpha: f32) -> Vec<Figure> {
    let mut out = Vec::new();
    if !(w > 0.0 && h > 0.0 && pitch >= 1.0) {
        return out;
    }
    let dark = Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: alpha,
    };
    let mut row = y + pitch - 1.0;
    while row < y + h {
        out.push(Figure::Rect {
            x,
            y: row,
            w,
            h: 1.0_f32.min(y + h - row),
            color: dark,
            radius: 0.0,
        });
        row += pitch;
    }
    out
}

/// Ratio between a bloom's outermost ring and its solid core.
pub(crate) const BLOOM_EXTENT: f32 = 3.4;

/// A bloom on one point: `rings` discs from `r` out to 3.4 `r`, their alpha falling off as a Gaussian's tail, then the
/// core itself at full color. `strength` (0..1) scales the halo (0: the core alone).
pub fn bloom(x: f32, y: f32, r: f32, color: Rgba, strength: f32) -> Vec<Figure> {
    let rings = 7;
    let s = if strength.is_finite() {
        strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut out = Vec::with_capacity(rings + 1);
    for k in (1..=rings).rev() {
        let t = k as f32 / rings as f32;
        out.push(Figure::Dot {
            x,
            y,
            r: r * (1.0 + (BLOOM_EXTENT - 1.0) * t),
            color: with_alpha(color, s * 0.16 * (-3.0 * t * t).exp()),
        });
    }
    out.push(Figure::Dot { x, y, r, color });
    out
}

/// The phosphor's persistence behind a mark that moved: each earlier frame of it (`trail`, newest first) drawn again
/// at a fading share of its alpha (`fade` for the newest, `fade` squared for the next...).
pub fn persistence(trail: &[Vec<Figure>], fade: f32) -> Vec<Figure> {
    let mut out = Vec::new();
    let mut a = fade;
    for frame in trail {
        for shape in frame {
            out.push(match shape {
                Figure::Rect {
                    x,
                    y,
                    w,
                    h,
                    color,
                    radius,
                } => Figure::Rect {
                    x: *x,
                    y: *y,
                    w: *w,
                    h: *h,
                    color: with_alpha(*color, color.a * a),
                    radius: *radius,
                },
                Figure::Dot { x, y, r, color } => Figure::Dot {
                    x: *x,
                    y: *y,
                    r: *r,
                    color: with_alpha(*color, color.a * a),
                },
                other => other.clone(),
            });
        }
        a *= fade;
    }
    out
}

/// Points every `step` px along a polyline (its first point included).
pub fn along(points: &[(f32, f32)], step: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    let Some(first) = points.first() else {
        return out;
    };
    out.push(*first);
    if step <= 0.0 {
        return out;
    }
    let mut carry = 0.0;
    for pair in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        let len = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
        if len <= 0.0 {
            continue;
        }
        let mut d = step - carry;
        while d <= len {
            let t = d / len;
            out.push((x0 + (x1 - x0) * t, y0 + (y1 - y0) * t));
            d += step;
        }
        carry = len - (d - step);
    }
    out
}

/// One chart's flat shapes (rects, dots, lines; areas and text pass through) repainted in `look` inside a `w` x `h`
/// box. ASCII is the chart's own (its glyphs mean something per chart), so here it returns the flat shapes.
///
/// - CRT: [`glow`] under every mark, then the marks, then the CRT's scanlines over the box (the look's raster);
/// - dither: a rect keeps a solid 1.5 px cap and its body thins as an ordered dither; a dot becomes a dither cell;
/// - dot matrix: a rect becomes the LEDs on the look's pitch inside it; a dot snaps to the nearest LED; a line is LEDs
///   along it;
/// - pixel: every corner and point snaps to the 6 px grid.
pub fn relook(flat: Vec<Figure>, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
    match look {
        PaintMode::Flat | PaintMode::Ascii => flat,
        PaintMode::Crt => {
            let mut out = glow(&flat, 3.0, 0.22, w, h);
            out.extend(look::crt(flat, w, h));
            out
        }
        PaintMode::Dither => {
            let grid = look::Cells::square_floor(look::DITHER_CELL, w, h);
            flat.into_iter()
                .flat_map(|s| dither_shape(s, grid))
                .collect()
        }
        PaintMode::DotMatrix => {
            let grid = look::Cells::square(look::DOT_PITCH, w, h);
            flat.into_iter().flat_map(|s| led_shape(s, grid)).collect()
        }
        PaintMode::Pixel => {
            let grid = look::Cells::square_floor(look::PIXEL, w, h);
            if grid.cols == 0 || grid.rows == 0 {
                return Vec::new();
            }
            flat.into_iter()
                .filter_map(|s| pixel_shape(s, grid))
                .collect()
        }
    }
}

fn dither_shape(shape: Figure, grid: look::Cells) -> Vec<Figure> {
    let cell = look::DITHER_CELL;
    match shape {
        Figure::Rect {
            x, y, w, h, color, ..
        } => {
            if !(w > 0.0 && h > 0.0 && x.is_finite() && y.is_finite())
                || grid.cols == 0
                || grid.rows == 0
            {
                return Vec::new();
            }
            let (left, n) = cell_grid::span(grid, x, w);
            let bottom = ((y + h - grid.y0) / cell)
                .round()
                .clamp(1.0, grid.rows as f32)
                * cell;
            let top = (y - grid.y0).clamp(0.0, bottom - 0.01);
            let tune = look::DitherTune {
                peak: 0.88,
                falloff: 0.83,
                ..look::DitherTune::chosen()
            };
            let first = grid.columns_about(x + w / 2.0, n);
            let columns: Vec<_> = (first..first + n).map(|c| (c as u32, top)).collect();
            look::shift(
                look::dither_columns_tuned(&tune, &columns, bottom, color),
                left - first as f32 * cell,
                grid.y0,
            )
        }
        Figure::Line {
            points,
            width,
            color,
            dashed: false,
        } if width >= 2.0 * cell => {
            // A wide stroke (an arc) as ordered cells across its width, so it reads dithered and not as a plain band.
            let mut out = Vec::new();
            let half = width / 2.0;
            let mut seen = std::collections::HashSet::new();
            let pts = along(&points, cell * 0.5);
            for (i, (px, py)) in pts.iter().enumerate() {
                let (nx, ny) = match (pts.get(i + 1), i.checked_sub(1).and_then(|j| pts.get(j))) {
                    (Some((ax, ay)), _) => (ay - py, px - ax),
                    (None, Some((bx, by))) => (py - by, bx - px),
                    _ => (0.0, 1.0),
                };
                let len = (nx * nx + ny * ny).sqrt().max(1e-3);
                let (nx, ny) = (nx / len, ny / len);
                let mut d = -half;
                while d <= half {
                    let (cxp, cyp) = (px + nx * d, py + ny * d);
                    let (gx, gy) = (
                        ((cxp - grid.x0) / cell).floor(),
                        ((cyp - grid.y0) / cell).floor(),
                    );
                    if gx >= 0.0
                        && gy >= 0.0
                        && gx < grid.cols as f32
                        && gy < grid.rows as f32
                        && seen.insert((gx as u32, gy as u32))
                    {
                        let edge = 1.0 - (d.abs() / half).powi(2) * 0.5;
                        if look::dither_lit(color.a.min(1.0) * edge, gx as u32, gy as u32) {
                            out.push(Figure::Rect {
                                x: grid.x(gx as usize),
                                y: grid.y(gy as usize),
                                w: cell - 0.6,
                                h: cell - 0.6,
                                color: with_alpha(color, 1.0),
                                radius: 0.0,
                            });
                        }
                    }
                    d += cell * 0.5;
                }
            }
            out
        }
        Figure::Dot { x, y, r, color } => {
            let (width, height) = grid.size();
            if grid.cols == 0 || grid.rows == 0 {
                return Vec::new();
            }
            let s = (r * 1.6).max(cell - 0.6).min(width).min(height);
            // Large points can span more than a cell. Snap their centres on a half-cell grid
            // so that a sample near the plot edge doesn't drift outward by another half-cell.
            let mid = grid.x0 + grid.size().0 / 2.0;
            let x = mid + ((x - mid) * 2.0 / cell).round() * cell / 2.0;
            let y = grid.y0
                + ((y - grid.y0) / cell)
                    .floor()
                    .clamp(0.0, grid.rows.saturating_sub(1) as f32)
                    * cell
                + cell / 2.0;
            vec![Figure::Rect {
                // A large marker can be wider than a cell. Constrain its box, not just the
                // cell containing its centre, on the first and last rows of a swarm.
                x: grid.x0 + (x - grid.x0 - s / 2.0).clamp(0.0, width - s),
                y: grid.y0 + (y - grid.y0 - s / 2.0).clamp(0.0, height - s),
                w: s,
                h: s,
                color,
                radius: 0.0,
            }]
        }
        other => vec![other],
    }
}

fn led_shape(shape: Figure, grid: look::Cells) -> Vec<Figure> {
    let p = look::DOT_PITCH;
    let led = |x: f32, y: f32, color: Rgba| Figure::Dot {
        x,
        y,
        r: look::DOT_RADIUS,
        color,
    };
    let centre = |y: f32| {
        grid.y0
            + (((y - grid.y0) / p)
                .floor()
                .clamp(0.0, grid.rows.saturating_sub(1) as f32)
                + 0.5)
                * p
    };
    match shape {
        Figure::Rect {
            x, y, w, h, color, ..
        } => {
            if !(w > 0.0 && h > 0.0) {
                return Vec::new();
            }
            let (mut left, mut n) = cell_grid::span(grid, x, w);
            // Dot positions, unlike rects, are measured at the centres. Include the next LED
            // when rounding a wide slot down would pull an outer edge over a pitch inward.
            if left + p / 2.0 - x > p + 0.001 && left >= grid.x0 + p {
                left -= p;
                n += 1;
            } else if x + w - (left + (n as f32 - 0.5) * p) > p + 0.001
                && left + n as f32 * p < grid.x(grid.cols)
            {
                n += 1;
            }
            let count = ((h / p).round().max(1.0) as usize).min(grid.rows);
            let first = (((y + h / 2.0 - grid.y0) / p - count as f32 / 2.0)
                .round()
                .max(0.0) as usize)
                .min(grid.rows - count);
            let mut out = Vec::with_capacity(count * n);
            for row in first..first + count {
                for col in 0..n {
                    out.push(led(
                        left + (col as f32 + 0.5) * p,
                        grid.y(row) + p / 2.0,
                        color,
                    ));
                }
            }
            out
        }
        Figure::Dot { x, y, color, .. } => vec![led(
            cell_grid::span(grid, x, 0.0).0 + p / 2.0,
            centre(y),
            color,
        )],
        Figure::Line { points, color, .. } => along(&points, p)
            .into_iter()
            .map(|(x, y)| led(x, y, color))
            .collect(),
        other => vec![other],
    }
}

fn pixel_shape(shape: Figure, grid: look::Cells) -> Option<Figure> {
    let q = look::PIXEL;
    let sy = |v: f32| grid.y0 + look::snap(v - grid.y0).clamp(0.0, grid.size().1);
    let centre = |v: f32| cell_grid::span(grid, v, 0.0).0 + q / 2.0;
    Some(match shape {
        Figure::Rect {
            x, y, w, h, color, ..
        } => {
            if !(w > 0.0 && h > 0.0) {
                return None;
            }
            let (left, n) = cell_grid::span(grid, x, w);
            let y0 = sy(y).min(grid.y(grid.rows - 1));
            Figure::Rect {
                x: left + 0.5,
                y: y0 + 0.5,
                w: n as f32 * q - 1.0,
                h: (sy(y + h) - y0).max(q) - 1.0,
                color,
                radius: 0.0,
            }
        }
        Figure::Dot { x, y, color, .. } => Figure::Rect {
            x: centre(x) - (q - 1.0) / 2.0,
            y: sy(y - q / 2.0).min(grid.y(grid.rows - 1)) + 0.5,
            w: q - 1.0,
            h: q - 1.0,
            color,
            radius: 0.0,
        },
        Figure::Line {
            points,
            width,
            color,
            dashed,
        } => Figure::Line {
            points: points
                .into_iter()
                .map(|(x, y)| (centre(x), sy(y)))
                .collect(),
            width: width.max(2.0),
            color,
            dashed,
        },
        other => other,
    })
}

/// A chart wearing a selective glow: its own shapes, with a [`glow`] halo under them in the flat look (the other looks
/// carry their own texture, so the halo is off there). How a chart from another crate takes this one's light without
/// a copy of the chart.
#[derive(Clone, Debug, PartialEq)]
pub struct Lit<C> {
    pub chart: C,
    pub spread: f32,
    pub alpha: f32,
    /// Painted (the halo shapes) or on the GPU (the lit marks' blur under them).
    pub fx: GlowPath,
}

impl<C> Lit<C> {
    pub fn new(chart: C, spread: f32, alpha: f32) -> Self {
        Lit {
            chart,
            spread,
            alpha,
            fx: GlowPath::Painted,
        }
    }

    pub fn fx(mut self, fx: GlowPath) -> Self {
        self.fx = fx;
        self
    }
}

impl<C: Chart> Chart for Lit<C> {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let inner = self.chart.shapes(look, w, h);
        if look != PaintMode::Flat || self.alpha <= 0.0 || self.fx.is_gpu() {
            return inner;
        }
        let mut out = glow(&inner, self.spread, self.alpha, w, h);
        out.extend(inner);
        out
    }

    fn light(&self, look: PaintMode, w: f32, h: f32) -> Option<Light> {
        if look != PaintMode::Flat || self.alpha <= 0.0 || !self.fx.is_gpu() {
            return None;
        }
        // The painted halo's strength (two layers at `alpha` and `alpha` / 2) as the kernel's gain; its spread as
        // the wide lobe's reach.
        let bloom = Bloom {
            wide: (self.spread * 1.4).max(Bloom::CELL.tight),
            ..Bloom::CELL
        }
        .times(self.alpha / 0.35);
        let light = Light::new(emitters(&self.chart.shapes(look, w, h)), bloom);
        (!light.is_dark()).then_some(light)
    }
}

/// Text shapes for `lines` placed from (`x`, `y`) on the ASCII grid in `color`, blank lines skipped.
pub fn ascii_at(lines: Vec<String>, x: f32, y: f32, color: Rgba) -> Vec<Figure> {
    let mut out = look::ascii_text(lines, look::ASCII_SIZE, color);
    for shape in &mut out {
        if let Figure::Text { x: tx, y: ty, .. } = shape {
            *tx += x;
            *ty += y;
        }
    }
    out
}

/// Every look's shapes held inside a `w` x `h` box (a test helper the charts share): each corner a shape names.
#[cfg(test)]
pub(crate) fn inside(shapes: &[Figure], w: f32, h: f32) -> Result<(), String> {
    for shape in shapes {
        let corners: Vec<(f32, f32)> = match shape {
            Figure::Line { points, .. } | Figure::Area { points, .. } => points.clone(),
            Figure::Rect { x, y, w, h, .. } => vec![(*x, *y), (x + w, y + h)],
            Figure::Dot { x, y, .. } => vec![(*x, *y)],
            Figure::Text { x, y, .. } => vec![(*x, *y)],
        };
        for (x, y) in corners {
            if !((-0.51..=w + 0.51).contains(&x) && (-0.51..=h + 0.51).contains(&y)) {
                return Err(format!("({x}, {y}) outside {w}x{h}: {shape:?}"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    #[test]
    fn dither_keeps_the_whole_point_in_the_first_and_last_row() {
        for (w, h) in [(300.0, 120.0), (77.25, 64.0)] {
            let dots = [(2.6, 2.6), (w - 2.6, h - 2.6)].map(|(x, y)| Figure::Dot {
                x,
                y,
                r: 2.6,
                color: rgb(0x5ee0ac),
            });
            let shapes = relook(dots.into(), PaintMode::Dither, w, h);
            assert_eq!(shapes.len(), 2);
            for shape in shapes {
                let Figure::Rect {
                    x,
                    y,
                    w: side,
                    h: height,
                    ..
                } = shape
                else {
                    panic!("missing point")
                };
                assert!(
                    x >= 0.0 && y >= 0.0 && x + side <= w && y + height <= h,
                    "{shape:?} in {w}x{h}"
                );
            }
        }
    }

    #[test]
    fn a_lit_chart_adds_its_halo_only_in_the_flat_look() {
        let pips = crate::chart::pips::Pips::new(0.5, 10, rgb(0xc4ee4c), rgb(0x1b201c));
        let lit = Lit::new(pips.clone(), 2.0, 0.3);
        let (plain, glowing) = (
            pips.shapes(PaintMode::Flat, 200.0, 9.0).len(),
            lit.shapes(PaintMode::Flat, 200.0, 9.0).len(),
        );
        assert!(glowing > plain);
        assert_eq!(
            lit.shapes(PaintMode::Dither, 200.0, 9.0),
            pips.shapes(PaintMode::Dither, 200.0, 9.0)
        );
    }

    #[test]
    fn a_gpu_lit_chart_paints_its_marks_bare_and_lights_only_the_lit_ones() {
        let pips = crate::chart::pips::Pips::new(0.5, 10, rgb(0xc4ee4c), rgb(0x1b201c));
        let gpu = Lit::new(pips.clone(), 2.0, 0.3).fx(GlowPath::Gpu);
        assert_eq!(
            gpu.shapes(PaintMode::Flat, 200.0, 9.0),
            pips.shapes(PaintMode::Flat, 200.0, 9.0),
            "no painted halo"
        );
        let light = gpu.light(PaintMode::Flat, 200.0, 9.0);
        if cfg!(target_os = "macos") {
            let light = light.expect("a light");
            assert_eq!(light.emitters.len(), pips.lit(), "only the lit pips emit");
        } else {
            assert!(light.is_none(), "painted where there is no painter");
        }
        assert!(gpu.light(PaintMode::Dither, 200.0, 9.0).is_none());
        assert!(Lit::new(pips, 2.0, 0.3)
            .light(PaintMode::Flat, 200.0, 9.0)
            .is_none());
    }

    #[test]
    fn mix_and_ramp_walk_their_stops() {
        let (a, b) = (rgb(0x000000), rgb(0xffffff));
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert!((mix(a, b, 0.5).r - 0.5).abs() < 1e-6);
        let stops = [rgb(0xff0000), rgb(0x00ff00), rgb(0x0000ff)];
        assert_eq!(ramp(&stops, 0.0), stops[0]);
        assert_eq!(ramp(&stops, 0.5), stops[1]);
        assert_eq!(ramp(&stops, 1.0), stops[2]);
        assert_eq!(ramp(&stops, f32::NAN), stops[0]);
    }

    #[test]
    fn a_glow_is_two_fainter_wider_copies_held_in_the_box() {
        let lit = Figure::Rect {
            x: 2.0,
            y: 2.0,
            w: 10.0,
            h: 6.0,
            color: rgb(0xc8f05a),
            radius: 1.0,
        };
        let halos = glow(std::slice::from_ref(&lit), 4.0, 0.3, 20.0, 10.0);
        assert_eq!(halos.len(), 2);
        assert!(inside(&halos, 20.0, 10.0).is_ok());
        for halo in &halos {
            let Figure::Rect { color, w, .. } = halo else {
                unreachable!()
            };
            assert!(color.a < 0.31 && *w > 10.0);
        }
    }

    #[test]
    fn scanlines_cover_only_their_box() {
        let rows = scanlines(10.0, 20.0, 30.0, 9.0, 3.0, 0.3);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(
            |r| matches!(r, Figure::Rect { x, y, w, .. } if *x == 10.0 && *w == 30.0 && *y >= 20.0 && *y < 29.0)
        ));
        assert!(scanlines(0.0, 0.0, 0.0, 5.0, 3.0, 0.3).is_empty());
    }

    #[test]
    fn a_bloom_ends_in_its_core_and_fades_outward() {
        let core = rgb(0xffd23f);
        let shapes = bloom(5.0, 5.0, 3.0, core, 1.0);
        assert_eq!(
            shapes.last(),
            Some(&Figure::Dot {
                x: 5.0,
                y: 5.0,
                r: 3.0,
                color: core
            })
        );
        let alphas: Vec<f32> = shapes[..shapes.len() - 1]
            .iter()
            .map(|s| match s {
                Figure::Dot { color, .. } => color.a,
                _ => unreachable!(),
            })
            .collect();
        assert!(alphas.windows(2).all(|p| p[0] <= p[1]), "{alphas:?}");
        assert!(bloom(5.0, 5.0, 3.0, core, 0.0)[..7]
            .iter()
            .all(|s| matches!(s, Figure::Dot { color, .. } if color.a == 0.0)));
    }

    #[test]
    fn persistence_fades_each_older_frame_further() {
        let mark = |y| Figure::Rect {
            x: 0.0,
            y,
            w: 2.0,
            h: 2.0,
            color: rgb(0xff7a3d),
            radius: 0.0,
        };
        let ghosts = persistence(&[vec![mark(1.0)], vec![mark(2.0)]], 0.5);
        let a: Vec<f32> = ghosts
            .iter()
            .map(|s| match s {
                Figure::Rect { color, .. } => color.a,
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(a, vec![0.5, 0.25]);
    }

    #[test]
    fn along_steps_evenly_and_relook_keeps_marks_in_the_box() {
        let pts = along(&[(0.0, 0.0), (10.0, 0.0)], 2.5);
        assert_eq!(pts.len(), 5);
        let flat = vec![
            Figure::Rect {
                x: 1.0,
                y: 2.0,
                w: 40.0,
                h: 30.0,
                color: rgb(0xc8f05a),
                radius: 1.0,
            },
            Figure::Dot {
                x: 50.0,
                y: 20.0,
                r: 3.0,
                color: rgb(0xc8f05a),
            },
            Figure::Line {
                points: vec![(0.0, 39.0), (60.0, 39.0)],
                width: 1.0,
                color: rgb(0xff7a3d),
                dashed: true,
            },
        ];
        for look in PaintMode::ALL {
            let shapes = relook(flat.clone(), look, 60.0, 40.0);
            assert!(!shapes.is_empty(), "{look:?}");
            assert!(
                inside(&shapes, 60.0, 40.0).is_ok(),
                "{look:?}: {:?}",
                inside(&shapes, 60.0, 40.0)
            );
        }
    }

    #[test]
    fn a_rect_at_no_place_draws_nothing() {
        for (x, y) in [
            (4.0, f32::NAN),
            (4.0, f32::INFINITY),
            (f32::NAN, 4.0),
            (f32::INFINITY, 4.0),
        ] {
            let bar = Figure::Rect {
                x,
                y,
                w: 10.0,
                h: 20.0,
                color: rgb(0x5ee0ac),
                radius: 0.0,
            };
            assert!(relook(vec![bar], PaintMode::Dither, 60.0, 40.0).is_empty());
        }
    }
}

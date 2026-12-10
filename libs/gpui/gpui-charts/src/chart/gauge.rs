//! A ring gauge: a 270 degree track open at the bottom, filled clockwise from its lower left to a share.

use gpui::Rgba;

use super::Chart;
use vulpine_gpui_components::look::{self, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// Where the ring starts, in degrees clockwise from 3 o'clock (its lower left), and how far it sweeps.
pub const START: f32 = 135.0;
pub const SWEEP: f32 = 270.0;

/// A share (0..1) of a ring.
#[derive(Clone, Debug, PartialEq)]
pub struct Gauge {
    pub value: f32,
    pub color: Rgba,
    pub track: Rgba,
    /// The ring's stroke, in px.
    pub width: f32,
}

impl Gauge {
    /// `value` (clamped to 0..1) in `color` over a `track`, a 6 px ring.
    pub fn new(value: f32, color: Rgba, track: Rgba) -> Self {
        Gauge {
            value,
            color,
            track,
            width: 6.0,
        }
    }

    /// The ring's stroke, in px.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// The value, clamped to 0..1 (0 when not a number).
    pub fn share(&self) -> f32 {
        if self.value.is_finite() {
            self.value.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The angle of a share, in degrees clockwise from 3 o'clock.
    pub fn angle(share: f32) -> f32 {
        START + SWEEP * share.clamp(0.0, 1.0)
    }

    /// The ring's centre and radius (to the middle of the stroke) in a `w` x `h` box.
    pub fn ring(&self, w: f32, h: f32) -> (f32, f32, f32) {
        (w / 2.0, h / 2.0, (w.min(h) / 2.0 - self.width).max(1.0))
    }

    /// The point at `degrees` on the ring.
    pub fn point(&self, degrees: f32, w: f32, h: f32) -> (f32, f32) {
        let (cx, cy, r) = self.ring(w, h);
        let a = degrees.to_radians();
        (cx + r * a.cos(), cy + r * a.sin())
    }

    fn arc(&self, from: f32, to: f32, w: f32, h: f32) -> Vec<(f32, f32)> {
        let steps = ((to - from).abs() / 5.0).ceil().max(1.0) as usize;
        (0..=steps)
            .map(|i| self.point(from + (to - from) * i as f32 / steps as f32, w, h))
            .collect()
    }

    /// The cells of `cell` px in the ring's band, each with its place along the sweep in degrees. The grid has a line
    /// through the ring's centre both ways, the band's outer edge and thickness are whole cells and it ends on a flat
    /// foot each side ([`look::ring_band`]), so the left and right of the ring are mirror images at every box size; the
    /// grid used to start at the box's (0, 0), which met the ring at a different phase on each side (a notch on one, a
    /// spur on the other).
    fn band_cells(&self, cell: f32, w: f32, h: f32) -> Vec<(look::BandCell, f32)> {
        let (cx, cy, r) = self.ring(w, h);
        look::ring_band(
            cell,
            (cx, cy),
            r + self.width / 2.0,
            self.width + cell * 0.5,
            SWEEP / 2.0,
            w,
            h,
        )
        .into_iter()
        .map(|c| (c, c.along(SWEEP)))
        .collect()
    }
}

impl Chart for Gauge {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        let filled = SWEEP * self.share();
        let line = |points, color| Figure::Line {
            points,
            width: self.width,
            color,
            dashed: false,
        };
        match look {
            PaintMode::Flat | PaintMode::Crt => {
                // Both ends of the ring round, each in the colour of the stroke it closes (the track's where nothing is
                // lit there); the value's end round as before.
                let cap = |degrees: f32, color| {
                    let (x, y) = self.point(degrees, w, h);
                    Figure::Dot {
                        x,
                        y,
                        r: self.width / 2.0,
                        color,
                    }
                };
                let mut track = vec![line(self.arc(START, START + SWEEP, w, h), self.track)];
                if filled <= 0.0 {
                    track.push(cap(START, self.track));
                }
                if filled < SWEEP {
                    track.push(cap(START + SWEEP, self.track));
                }
                let mut lit = Vec::new();
                if filled > 0.0 {
                    lit.push(line(self.arc(START, START + filled, w, h), self.color));
                    lit.push(cap(START, self.color));
                    lit.push(cap(START + filled, self.color));
                }
                if look == PaintMode::Crt {
                    // The track stays dark; the value glows.
                    track.extend(look::crt(lit, w, h));
                    return track;
                }
                track.extend(lit);
                track
            }
            PaintMode::Dither => {
                // The filled band solid, the rest of the ring a sparse grain at the middle level (blue noise). The
                // grain is read by the cell's column mirrored onto the right half, so the unlit track is the same on
                // both sides of the ring.
                let tune = look::DitherTune::chosen();
                let (cx, cy, r) = self.ring(w, h);
                let reach = look::ring_reach(tune.cell, (cx, cy), r + self.width / 2.0, w);
                self.band_cells(tune.cell, w, h)
                    .into_iter()
                    .filter_map(|(c, a)| {
                        let level = if filled > 0.0 && a <= filled + 1e-3 {
                            2
                        } else {
                            look::dither_level(&tune, 0.24, c.mirrored_col(), c.row_index(reach))
                        };
                        look::dither_cell_at(&tune, (c.x, c.y), level, self.color)
                    })
                    .collect()
            }
            PaintMode::DotMatrix => {
                // The unlit LEDs dim but present, the last lit one full over its bloom.
                let tune = look::DotTune::DEFAULT;
                let (_, _, r) = self.ring(w, h);
                let count = ((r * SWEEP.to_radians()) / tune.pitch).floor().max(2.0) as usize;
                let lit = (0..count)
                    .filter(|i| filled > 0.0 && SWEEP * (*i as f32 / (count - 1) as f32) <= filled)
                    .count();
                let led = look::DotTune {
                    radius: tune.radius * 1.2,
                    ..tune
                };
                let mut out = Vec::with_capacity(count + 1);
                for i in 0..count {
                    let t = i as f32 / (count - 1) as f32;
                    let alpha = if i < lit { 1.0 } else { tune.off };
                    let at = self.point(Gauge::angle(t), w, h);
                    look::led(&led, at, self.color, alpha, i + 1 == lit, &mut out);
                }
                out
            }
            PaintMode::Pixel => {
                let q = look::PIXEL;
                self.band_cells(q, w, h)
                    .into_iter()
                    .map(|(c, a)| Figure::Rect {
                        x: c.x,
                        y: c.y,
                        w: q - 1.0,
                        h: q - 1.0,
                        color: if filled > 0.0 && a <= filled + 1e-3 {
                            self.color
                        } else {
                            self.track
                        },
                        radius: 0.0,
                    })
                    .collect()
            }
            PaintMode::Ascii => {
                // A meter on the box's middle row: `[` and `]` in the mono face, the lit share as exact block cells (a
                // terminal's), in eighths of a cell across, the rest dotted.
                let tune = look::AsciiTune::DEFAULT;
                let (cols, rows) = tune.grid(w, h);
                if cols < 3 || rows == 0 {
                    return Vec::new();
                }
                let (cw, ch) = tune.cell;
                // The meter centred across the box (the columns left over split either side).
                let x0 = look::Cells::middle(tune.cell, w, h).x0;
                let inner = cols - 2;
                let eighths = (self.share() * inner as f32 * 8.0).round() as usize;
                let y = ((h - ch) / 2.0).floor().max(0.0);
                let mut out = Vec::new();
                for k in 0..eighths.div_ceil(8) {
                    let part = (eighths - k * 8).min(8) as f32 / 8.0;
                    out.push(Figure::Rect {
                        x: x0 + (k + 1) as f32 * cw,
                        y: y + 2.0,
                        w: cw * part - if part >= 1.0 { tune.seam } else { 0.0 },
                        h: ch - 4.0,
                        color: self.color,
                        radius: 0.0,
                    });
                }
                let lit_cells = eighths.div_ceil(8);
                let line: String = (0..cols)
                    .map(|c| match c {
                        0 => '[',
                        c if c == cols - 1 => ']',
                        c if c > lit_cells => '·',
                        _ => ' ',
                    })
                    .collect();
                for mut text in look::ascii_rows(&tune, vec![line], self.color) {
                    if let Figure::Text { x: tx, y: ty, .. } = &mut text {
                        (*tx, *ty) = (x0, y);
                    }
                    out.push(text);
                }
                out
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn gauge(v: f32) -> Gauge {
        Gauge::new(v, rgb(0xff7a3d), rgb(0x2a3039))
    }

    #[test]
    fn the_ring_opens_at_the_bottom_and_fills_clockwise() {
        let g = gauge(0.5);
        let (w, h) = (100.0, 100.0);
        // The start is lower left, half way is straight up, the end lower right.
        let (sx, sy) = g.point(Gauge::angle(0.0), w, h);
        let (mx, my) = g.point(Gauge::angle(0.5), w, h);
        let (ex, ey) = g.point(Gauge::angle(1.0), w, h);
        assert!(sx < 50.0 && sy > 50.0, "start ({sx}, {sy})");
        assert!((mx - 50.0).abs() < 1e-3 && my < 50.0, "middle ({mx}, {my})");
        assert!(ex > 50.0 && ey > 50.0, "end ({ex}, {ey})");
        assert_eq!(gauge(2.0).share(), 1.0);
        assert_eq!(gauge(f32::NAN).share(), 0.0);
    }

    #[test]
    fn an_empty_gauge_draws_only_its_track() {
        // The track and its two round ends (it was the track alone, square at both ends), all in the track's colour.
        let shapes = gauge(0.0).shapes(PaintMode::Flat, 80.0, 80.0);
        assert_eq!(shapes.len(), 3);
        assert!(matches!(&shapes[0], Figure::Line { color, .. } if *color == rgb(0x2a3039)));
        assert!(shapes[1..]
            .iter()
            .all(|s| matches!(s, Figure::Dot { color, .. } if *color == rgb(0x2a3039))));
    }

    #[test]
    fn both_ends_of_the_ring_are_round_in_the_colour_beside_them() {
        // Flat and CRT round the ring's two ends, each in the colour of the stroke it closes. The ring used to start
        // square and round only the value's end, so a full gauge was round on its right and square on its left, and an
        // empty one square at both.
        let (fox, dark) = (rgb(0xff7a3d), rgb(0x2a3039));
        let (w, h) = (80.0, 80.0);
        for (v, first, last) in [(0.0, dark, dark), (0.5, fox, dark), (1.0, fox, fox)] {
            let g = gauge(v);
            for look in [PaintMode::Flat, PaintMode::Crt] {
                let shapes = g.shapes(look, w, h);
                let caps = |share: f32| -> Vec<Rgba> {
                    let (x, y) = g.point(Gauge::angle(share), w, h);
                    shapes
                        .iter()
                        .filter_map(|s| match s {
                            Figure::Dot {
                                x: dx,
                                y: dy,
                                r,
                                color,
                            } if (dx - x).abs() < 1e-3
                                && (dy - y).abs() < 1e-3
                                && (*r - g.width / 2.0).abs() < 1e-3 =>
                            {
                                Some(*color)
                            }
                            _ => None,
                        })
                        .collect()
                };
                assert_eq!(caps(0.0), vec![first], "{look:?} at {v}: the start's cap");
                assert_eq!(caps(1.0), vec![last], "{look:?} at {v}: the end's cap");
            }
        }
    }

    #[test]
    fn the_dot_matrix_lights_its_share_of_the_dots() {
        let shapes = gauge(0.5).shapes(PaintMode::DotMatrix, 120.0, 120.0);
        let on = shapes
            .iter()
            .filter(|s| matches!(s, Figure::Dot { color, .. } if color.a == 1.0))
            .count();
        let share = on as f32 / shapes.len() as f32;
        assert!((share - 0.5).abs() < 0.08, "{on} of {}", shapes.len());
    }

    #[test]
    fn pixel_cells_follow_the_band_and_none_sit_in_the_gap() {
        let g = gauge(1.0);
        let (w, h) = (120.0, 120.0);
        let cells = g.shapes(PaintMode::Pixel, w, h);
        assert!(cells.len() > 20);
        for cell in &cells {
            let Figure::Rect { x, y, .. } = cell else {
                unreachable!()
            };
            // Nothing straight below the centre (the gap).
            let (cx, cy) = (x + 3.0, y + 3.0);
            assert!(
                !(cy > 60.0 && (cx - 60.0).abs() < 6.0),
                "a cell in the gap at ({x}, {y})"
            );
        }
    }
}

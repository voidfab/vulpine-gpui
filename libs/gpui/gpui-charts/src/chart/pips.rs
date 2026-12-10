//! A pip meter (the CPU / MEMORY / QUEUE DEPTH rows of the "Fleet health" card): a row of small square pips lit from
//! the left to a share, the pips past a warning share lit in the warning color, the rest dark. Numbers and colors in;
//! the caller draws the label and the reading above the row.

use gpui::Rgba;

use super::Chart;
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// A share (0..1) as a row of pips.
#[derive(Clone, Debug, PartialEq)]
pub struct Pips {
    pub value: f32,
    /// How many pips the row holds (at least 1).
    pub count: usize,
    pub color: Rgba,
    pub track: Rgba,
    /// From this share on, lit pips take `warn_color` (None: never).
    pub warn: Option<(f32, Rgba)>,
    /// The gap between pips, in px.
    pub gap: f32,
}

impl Pips {
    /// `value` (clamped to 0..1) over `count` pips in `color`, unlit pips in `track`, 3 px apart.
    pub fn new(value: f32, count: usize, color: Rgba, track: Rgba) -> Self {
        Pips {
            value,
            count: count.max(1),
            color,
            track,
            warn: None,
            gap: 3.0,
        }
    }

    /// Lit pips at or past `share` turn `color`.
    pub fn warn(mut self, share: f32, color: Rgba) -> Self {
        self.warn = Some((share, color));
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

    /// How many pips are lit: the share of the row, rounded to the nearest pip (a non-zero share lights at least one).
    pub fn lit(&self) -> usize {
        let share = self.share();
        let n = (share * self.count as f32).round() as usize;
        if share > 0.0 {
            n.clamp(1, self.count)
        } else {
            0
        }
    }

    /// Pip `i`'s color: lit (in the warning color past the warning share), or the track.
    pub fn color_of(&self, i: usize) -> Rgba {
        if i >= self.lit() {
            return self.track;
        }
        match self.warn {
            Some((at, warn)) if (i as f32 + 0.5) / self.count as f32 >= at => warn,
            _ => self.color,
        }
    }

    /// Each pip's left edge and the pips' width and height in a `w` x `h` box: square when the box is tall enough,
    /// centred vertically.
    pub fn layout(&self, w: f32, h: f32) -> (Vec<f32>, f32, f32, f32) {
        let n = self.count as f32;
        let pip = ((w - self.gap * (n - 1.0)) / n).max(1.0);
        let side = pip.min(h);
        let y = (h - side) / 2.0;
        let xs = (0..self.count)
            .map(|i| i as f32 * (pip + self.gap))
            .collect();
        (xs, pip, side, y)
    }
}

impl Chart for Pips {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        let (xs, pw, ph, y) = self.layout(w, h);
        match look {
            PaintMode::Flat | PaintMode::Pixel | PaintMode::Crt => {
                let radius = if look == PaintMode::Pixel {
                    0.0
                } else {
                    (pw.min(ph) * 0.22).min(2.5)
                };
                let rects: Vec<Figure> = xs
                    .iter()
                    .enumerate()
                    .map(|(i, x)| Figure::Rect {
                        x: *x,
                        y,
                        w: pw,
                        h: ph,
                        color: self.color_of(i),
                        radius,
                    })
                    .collect();
                if look == PaintMode::Crt {
                    let lit = self.lit();
                    let (on, off): (Vec<_>, Vec<_>) =
                        rects.into_iter().enumerate().partition(|(i, _)| *i < lit);
                    let mut out: Vec<Figure> = off.into_iter().map(|(_, s)| s).collect();
                    out.extend(look::crt(on.into_iter().map(|(_, s)| s).collect(), w, h));
                    return out;
                }
                rects
            }
            PaintMode::DotMatrix => xs
                .iter()
                .enumerate()
                .map(|(i, x)| Figure::Dot {
                    x: x + pw / 2.0,
                    y: h / 2.0,
                    r: (pw.min(ph) / 2.0).min(look::DOT_RADIUS * 1.6),
                    color: if i < self.lit() {
                        self.color_of(i)
                    } else {
                        with_alpha(self.color, 0.08)
                    },
                })
                .collect(),
            PaintMode::Dither => {
                // each lit pip solid; each dark pip a sparse dither of its own cells
                let cell = look::DITHER_CELL;
                let mut out = Vec::new();
                for (i, x) in xs.iter().enumerate() {
                    if i < self.lit() {
                        out.push(Figure::Rect {
                            x: *x,
                            y,
                            w: pw,
                            h: ph,
                            color: self.color_of(i),
                            radius: 0.0,
                        });
                        continue;
                    }
                    let (cols, rows) = ((pw / cell).floor() as u32, (ph / cell).floor() as u32);
                    for cy in 0..rows.max(1) {
                        for cx in 0..cols.max(1) {
                            let gx = (x / cell) as u32 + cx;
                            let gy = (y / cell) as u32 + cy;
                            if look::dither_lit(0.25, gx, gy) {
                                out.push(Figure::Rect {
                                    x: x + cx as f32 * cell,
                                    y: y + cy as f32 * cell,
                                    w: cell - 0.6,
                                    h: cell - 0.6,
                                    color: with_alpha(self.color, 0.35),
                                    radius: 0.0,
                                });
                            }
                        }
                    }
                }
                out
            }
            PaintMode::Ascii => {
                let (cols, _, _, _) = look::ascii_grid(w, h, look::ASCII_SIZE);
                if cols == 0 {
                    return Vec::new();
                }
                // The row fills the box's glyph columns and is centred across it, as Flat's pips fill the width (it
                // used to be one glyph a pip from the left edge: 24 pips drew 192 px of a 292 px box).
                let n = cols;
                let lit = (self.share() * n as f32).round() as usize;
                let x0 = look::Cells::middle(look::AsciiTune::DEFAULT.cell, w, h).x0;
                look::shift(
                    look::ascii_text(
                        vec![format!("{}{}", "■".repeat(lit), "□".repeat(n - lit))],
                        look::ASCII_SIZE,
                        self.color,
                    ),
                    x0,
                    0.0,
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn pips(v: f32) -> Pips {
        Pips::new(v, 40, rgb(0xd4d4d8), rgb(0x1f2024)).warn(0.8, rgb(0xf59e0b))
    }

    #[test]
    fn the_share_lights_its_pips_and_the_warning_tail_changes_color() {
        let p = pips(0.88);
        assert_eq!(p.lit(), 35);
        assert_eq!(p.color_of(0), rgb(0xd4d4d8));
        assert_eq!(p.color_of(31), rgb(0xd4d4d8));
        assert_eq!(
            p.color_of(32),
            rgb(0xf59e0b),
            "pip 32 sits at 0.8125 of the row"
        );
        assert_eq!(p.color_of(34), rgb(0xf59e0b));
        assert_eq!(p.color_of(35), rgb(0x1f2024));
        assert_eq!(
            pips(0.62).color_of(24),
            rgb(0xd4d4d8),
            "under the warning share"
        );
        assert_eq!(pips(0.001).lit(), 1, "a non-zero share lights one pip");
        assert_eq!(pips(0.0).lit(), 0);
        assert_eq!(pips(f32::NAN).lit(), 0);
        assert_eq!(Pips::new(0.5, 0, rgb(0), rgb(0)).count, 1);
    }

    #[test]
    fn the_pips_fill_the_width_and_stay_square() {
        let p = pips(0.5);
        let (xs, pw, ph, y) = p.layout(430.0, 20.0);
        assert_eq!(xs.len(), 40);
        let right = xs.last().unwrap() + pw;
        assert!((right - 430.0).abs() < 1e-3, "{right}");
        assert!(
            (pw - ph).abs() < 1e-3 && y >= 0.0,
            "square {pw} x {ph} at {y}"
        );
        let shapes = p.shapes(PaintMode::Flat, 430.0, 20.0);
        assert_eq!(shapes.len(), 40);
    }

    #[test]
    fn every_look_draws_the_row() {
        for look in PaintMode::ALL {
            assert!(!pips(0.62).shapes(look, 300.0, 14.0).is_empty(), "{look:?}");
        }
    }
}

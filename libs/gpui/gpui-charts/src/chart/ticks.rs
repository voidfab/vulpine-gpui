//! A tick ring. Short radial ticks around a circle from 12 o'clock clockwise, the first share of them lit (a budget's
//! used part), marker ticks drawn longer where other figures fall (a p90 past the p50), the rest a quiet track. `sweep`
//! (0..1) is how far the lit run has travelled round: a caller eases it and the ring fills.

use gpui::Rgba;

use super::cell_grid;
use super::fx::{self, glow};
use super::Chart;
use vulpine_gpui_components::look::{with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// A share of a ring of ticks.
#[derive(Clone, Debug, PartialEq)]
pub struct TickRing {
    /// The lit share (0..1); more than 1 lights the ring and colors the overflow's ticks `over`.
    pub share: f32,
    pub ticks: u32,
    pub color: Rgba,
    pub track: Rgba,
    /// Longer ticks at these shares, each in its color (where p90 and p99 fall).
    pub marks: Vec<(f32, Rgba)>,
    /// How far round the lit run has come (0..1).
    pub sweep: f32,
    /// The tick's length as a share of the radius.
    pub length: f32,
}

impl TickRing {
    /// `share` lit in `color` over a `track`, 72 ticks, fully swept.
    pub fn new(share: f32, color: Rgba, track: Rgba) -> Self {
        TickRing {
            share,
            ticks: 72,
            color,
            track,
            marks: Vec::new(),
            sweep: 1.0,
            length: 0.14,
        }
    }

    pub fn ticks(mut self, ticks: u32) -> Self {
        self.ticks = ticks.max(4);
        self
    }

    pub fn mark(mut self, share: f32, color: Rgba) -> Self {
        self.marks.push((share, color));
        self
    }

    pub fn sweep(mut self, sweep: f32) -> Self {
        self.sweep = sweep;
        self
    }

    fn unit(v: f32) -> f32 {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The ticks lit at this sweep.
    pub fn lit(&self) -> u32 {
        (Self::unit(self.share) * Self::unit(self.sweep) * self.ticks as f32).round() as u32
    }

    /// Tick `i`'s inner and outer ends in a `w` x `h` box, `long` for a marker.
    pub fn tick(&self, i: f32, long: bool, w: f32, h: f32) -> ((f32, f32), (f32, f32)) {
        let (cx, cy) = (w / 2.0, h / 2.0);
        let r = (w.min(h) / 2.0 - 2.0).max(1.0);
        let len = r * self.length * if long { 1.7 } else { 1.0 };
        let a = (i / self.ticks as f32) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let (s, c) = a.sin_cos();
        (
            (cx + (r - len) * c, cy + (r - len) * s),
            (cx + r * c, cy + r * s),
        )
    }
}

impl Chart for TickRing {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        let lit = self.lit();
        if look == PaintMode::Ascii {
            let grid = cell_grid::text(w, h);
            let (cols, rows) = (grid.cols, grid.rows);
            if cols < 4 || rows == 0 {
                return Vec::new();
            }
            let inner = cols - 2;
            let on = ((lit as f32 / self.ticks as f32) * inner as f32).round() as usize;
            let mut bar: Vec<char> = (0..inner).map(|i| if i < on { '█' } else { '·' }).collect();
            for (share, _) in &self.marks {
                let at = ((Self::unit(*share) * inner as f32) as usize).min(inner - 1);
                bar[at] = '|';
            }
            let text = format!("[{}]", bar.into_iter().collect::<String>());
            let y = (h - grid.cell.1) / 2.0;
            return fx::ascii_at(vec![text], grid.x0, y, self.color);
        }
        let width = (w.min(h) / 70.0).clamp(1.4, 3.2);
        let (mut track, mut on) = (Vec::new(), Vec::new());
        let cells = matches!(
            look,
            PaintMode::Dither | PaintMode::DotMatrix | PaintMode::Pixel
        );
        if cells {
            let radius = (w.min(h) / 2.0 - 2.0).max(1.0);
            track = cell_grid::wheel(
                look,
                (w, h),
                radius,
                radius * self.length,
                self.ticks as usize,
                |i, _| {
                    if i < lit as usize {
                        self.color
                    } else {
                        self.track
                    }
                },
            );
        } else {
            for i in 0..self.ticks {
                let (a, b) = self.tick(i as f32 + 0.5, false, w, h);
                let line = |color| Figure::Line {
                    points: vec![a, b],
                    width,
                    color,
                    dashed: false,
                };
                if i < lit {
                    // The run's head is brightest; the tail settles a touch dimmer, as a phosphor trace.
                    let age = (lit - 1 - i) as f32 / lit.max(1) as f32;
                    on.push(line(with_alpha(self.color, 1.0 - 0.25 * age)));
                } else {
                    track.push(line(self.track));
                }
            }
        }
        for (share, color) in &self.marks {
            let at = Self::unit(*share) * self.ticks as f32;
            let (a, b) = self.tick(at, true, w, h);
            on.push(Figure::Line {
                points: vec![a, b],
                width: width * 1.2,
                color: *color,
                dashed: false,
            });
        }
        let mut out = Vec::new();
        if look == PaintMode::Flat {
            out.extend(glow(&on, 1.6, 0.3, w, h));
        }
        if cells {
            out.extend(track)
        } else {
            out.extend(fx::relook(track, look, w, h));
        }
        out.extend(fx::relook(on, look, w, h));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    #[test]
    fn the_ring_lights_its_share_from_twelve_oclock_and_the_sweep_runs_it_round() {
        let ring = TickRing::new(0.36, rgb(0x5ee0ac), rgb(0x3a3f45));
        assert_eq!(ring.lit(), 26);
        assert_eq!(ring.clone().sweep(0.5).lit(), 13);
        assert_eq!(ring.clone().sweep(0.0).lit(), 0);
        // The first tick sits just right of the top.
        let ((_, _), (x, y)) = ring.tick(0.5, false, 100.0, 100.0);
        assert!(x > 50.0 && y < 10.0, "({x}, {y})");
        assert_eq!(TickRing::new(f32::NAN, rgb(0), rgb(0)).lit(), 0);
    }

    #[test]
    fn every_look_paints_inside_the_box_and_only_ascii_writes() {
        let ring = TickRing::new(0.4, rgb(0x5ee0ac), rgb(0x3a3f45)).mark(0.95, rgb(0xcfd3d8));
        for look in PaintMode::ALL {
            let shapes = ring.shapes(look, 160.0, 160.0);
            assert!(!shapes.is_empty(), "{look:?}");
            fx::inside(&shapes, 160.0, 160.0).unwrap_or_else(|e| panic!("{look:?}: {e}"));
            let text = shapes.iter().any(|s| matches!(s, Figure::Text { .. }));
            assert_eq!(text, look == PaintMode::Ascii, "{look:?}");
        }
    }
}

//! An hour dial. A ring of radial bars, one per period (24 hours, say), the first just past 12 o'clock and the last
//! ending at it, so "now" sits at the top and the day reads clockwise from a day ago. Each bar's length is its share;
//! the latest period is drawn in `now` and carries the dial's one light, a period that holds a flagged count (an error)
//! wears a dot at its tip, and the rest stay matte over a quiet track.
//!
//! `sweep` (0..1, eased by the caller) brings the bars in clockwise from the top, each growing out of the hub.

use gpui::Rgba;

use super::cell_grid;
use super::fx::{self, glow};
use super::Chart;
use vulpine_gpui_components::look::{self, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// Periods round a ring.
#[derive(Clone, Debug, PartialEq)]
pub struct Dial {
    /// Each period's share (0..1), oldest first.
    pub shares: Vec<f32>,
    /// Periods that hold a flagged count (a dot at the bar's tip).
    pub flagged: Vec<bool>,
    pub color: Rgba,
    pub now: Rgba,
    pub flag: Rgba,
    pub track: Rgba,
    /// The hub's inner radius as a share of the outer one.
    pub hub: f32,
    pub sweep: f32,
}

fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

impl Dial {
    pub fn new(shares: Vec<f32>, color: Rgba, now: Rgba, track: Rgba) -> Dial {
        Dial {
            flagged: vec![false; shares.len()],
            shares,
            color,
            now,
            flag: now,
            track,
            hub: 0.46,
            sweep: 1.0,
        }
    }

    pub fn flagged(mut self, flagged: Vec<bool>, color: Rgba) -> Dial {
        self.flagged = flagged;
        self.flag = color;
        self
    }

    pub fn sweep(mut self, sweep: f32) -> Dial {
        self.sweep = sweep;
        self
    }

    /// Period `i`'s drawn length share at this sweep: zero until the sweep reaches it, then easing out to its share.
    pub fn length(&self, i: usize) -> f32 {
        let n = self.shares.len().max(1) as f32;
        let at = i as f32 / n;
        let t = unit((unit(self.sweep) * 1.25 - at) / 0.25);
        unit(self.shares.get(i).copied().unwrap_or(0.0)) * (1.0 - (1.0 - t).powi(2))
    }

    /// Period `i`'s angle (radians, 0 at 3 o'clock, clockwise as the screen's y runs down): its middle.
    pub fn angle(&self, i: usize) -> f32 {
        let n = self.shares.len().max(1) as f32;
        ((i as f32 + 0.5) / n) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2
    }
}

/// Prefer the closest occupied lattice position to the true tip. Recolour it in place: no
/// overlapping square, stray dot or extra paint layer, and never overwrite the other anchor.
fn reserve(band: &mut [Figure], tip: (f32, f32), ink: Rgba, avoid: Option<usize>) -> Option<usize> {
    let distance = |shape: &Figure| {
        let (x, y) = match shape {
            Figure::Dot { x, y, .. } => (*x, *y),
            Figure::Rect { x, y, w, h, .. } => (x + w / 2.0, y + h / 2.0),
            _ => return f32::INFINITY,
        };
        (x - tip.0).powi(2) + (y - tip.1).powi(2)
    };
    let at = (0..band.len())
        .filter(|i| Some(*i) != avoid)
        .min_by(|&i, &j| distance(&band[i]).total_cmp(&distance(&band[j])))?;
    match &mut band[at] {
        Figure::Rect { color, .. } | Figure::Dot { color, .. } => *color = ink,
        _ => return None,
    }
    Some(at)
}

impl Chart for Dial {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let n = self.shares.len();
        if w <= 4.0 || h <= 4.0 || n == 0 {
            return Vec::new();
        }
        if look == PaintMode::Ascii {
            let grid = cell_grid::text(w, h);
            let (cols, rows) = (grid.cols, grid.rows);
            if cols < 2 || rows == 0 {
                return Vec::new();
            }
            let count = cols.min(n);
            let mut levels = cell_grid::envelope(n - 1, count - 1, |i| self.length(i));
            levels.push(self.length(n - 1));
            let text: String = levels
                .into_iter()
                .map(|value| match look::block(value) {
                    ' ' => '·',
                    other => other,
                })
                .collect();
            // Leave the hub clear for the figure.
            return fx::ascii_at(
                vec![text],
                (w - count as f32 * grid.cell.0) / 2.0,
                grid.y0,
                self.color,
            );
        }
        let (cx, cy) = (w / 2.0, h / 2.0);
        let outer = (w.min(h) / 2.0 - 4.0).max(2.0);
        let inner = outer * unit(self.hub);
        let width = ((std::f32::consts::TAU * inner / n as f32) * 0.55).clamp(1.0, 9.0);
        let point = |a: f32, r: f32| (cx + r * a.cos(), cy + r * a.sin());
        if matches!(
            look,
            PaintMode::Dither | PaintMode::DotMatrix | PaintMode::Pixel
        ) {
            // A narrow annulus may have no centre in a short spoke, or fewer cells than
            // periods. Reserve one real band cell each for the latest and the earlier maximum.
            let lengths: Vec<_> = (0..n).map(|i| self.length(i)).collect();
            let peak = (0..n - 1).max_by(|&a, &b| lengths[a].total_cmp(&lengths[b]));
            let mut now_cell = None;
            let mut peak_cell = None;
            let mut next = 0;
            let mut out = cell_grid::wheel(look, (w, h), outer, outer - inner, n, |i, depth| {
                let cell = next;
                next += 1;
                if lengths[i] < depth {
                    self.track
                } else if i + 1 == n {
                    now_cell = Some(cell);
                    self.now
                } else {
                    if peak.is_some_and(|j| lengths[i] == lengths[j]) {
                        peak_cell = Some(cell);
                    }
                    self.color
                }
            });
            let tip = |i: usize| point(self.angle(i), inner + (outer - inner) * lengths[i]);
            if now_cell.is_none() && lengths[n - 1] > 0.0 {
                now_cell = reserve(&mut out, tip(n - 1), self.now, peak_cell);
            }
            if let Some(i) = peak
                && peak_cell.is_none()
                && lengths[i] > 0.0
            {
                reserve(&mut out, tip(i), self.color, now_cell);
            }
            let flags = self
                .flagged
                .iter()
                .take(n)
                .enumerate()
                .filter(|(i, flag)| **flag && self.length(*i) > 0.0)
                .map(|(i, _)| {
                    let tip = inner + (outer - inner) * self.length(i);
                    let (x, y) = point(self.angle(i), (tip + width).min(outer + 2.0));
                    Figure::Dot {
                        x,
                        y,
                        r: (width * 0.5).clamp(1.2, 2.6),
                        color: self.flag,
                    }
                })
                .collect();
            out.extend(fx::relook(flags, look, w, h));
            return out;
        }
        let mut track = Vec::new();
        let mut bars = Vec::new();
        let mut lit = Vec::new();
        let mut dots = Vec::new();
        for i in 0..n {
            let a = self.angle(i);
            track.push(Figure::Line {
                points: vec![point(a, inner), point(a, outer)],
                width,
                color: self.track,
                dashed: false,
            });
            let len = self.length(i);
            if len <= 0.0 {
                continue;
            }
            let tip = inner + (outer - inner) * len;
            let latest = i + 1 == n;
            let bar = Figure::Line {
                points: vec![point(a, inner), point(a, tip.max(inner + 1.0))],
                width,
                color: if latest { self.now } else { self.color },
                dashed: false,
            };
            if latest {
                lit.push(bar);
            } else {
                bars.push(bar);
            }
            if self.flagged.get(i).copied().unwrap_or(false) {
                let (x, y) = point(a, (tip + width).min(outer + 2.0));
                dots.push(Figure::Dot {
                    x,
                    y,
                    r: (width * 0.5).clamp(1.2, 2.6),
                    color: self.flag,
                });
            }
        }
        let mut out = fx::relook(track, look, w, h);
        out.extend(fx::relook(bars, look, w, h));
        if look == PaintMode::Flat {
            out.extend(glow(&lit, 2.4, 0.4, w, h));
        }
        out.extend(fx::relook(lit, look, w, h));
        out.extend(fx::relook(dots, look, w, h));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn day() -> Dial {
        let shares: Vec<f32> = (0..24).map(|i| ((i as f32) * 0.7).sin().abs()).collect();
        let mut flagged = vec![false; 24];
        flagged[5] = true;
        flagged[23] = true;
        Dial::new(shares, rgb(0x97a0ad), rgb(0xff7a3d), rgb(0x2a3039))
            .flagged(flagged, rgb(0xff7b72))
    }

    #[test]
    fn now_sits_at_twelve_and_the_sweep_runs_clockwise() {
        let d = day();
        let last = d.angle(23);
        assert!((last + std::f32::consts::FRAC_PI_2 - std::f32::consts::TAU).abs() < 0.2);
        let half = day().sweep(0.4);
        assert!(half.length(0) > 0.0 || d.shares[0] == 0.0);
        assert_eq!(half.length(20), 0.0);
        assert!((d.length(3) - d.shares[3]).abs() < 1e-5);
    }

    #[test]
    fn every_look_stays_inside_its_box() {
        for look in PaintMode::ALL {
            for (w, h) in [(220.0, 220.0), (60.0, 40.0), (400.0, 180.0)] {
                let shapes = day().shapes(look, w, h);
                assert!(look != PaintMode::Flat || !shapes.is_empty());
                fx::inside(&shapes, w, h).unwrap_or_else(|e| panic!("{look:?}: {e}"));
            }
        }
    }
}

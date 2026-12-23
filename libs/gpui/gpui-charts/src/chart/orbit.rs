//! An orbit. The caller's own point at the centre and each peer a dot on its own spoke, its distance out the time it
//! took to answer on a log axis (so 10 ms and 1 s both read), a dashed ring at the limit past which a peer is slow. A
//! peer outside the ring wears the warn color and the chart's light; one that did not answer sits on the rim, hollow,
//! in the alert color. A dot's size is its load (0..1).
//!
//! `fly` (0..1, eased by the caller) sends the dots out from the centre along their spokes, one after another.

use gpui::Rgba;

use super::cell_grid;
use super::fx::{self, glow};
use super::Chart;
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// One peer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbiter {
    /// Its answer time (ms); `None`: it did not answer.
    pub ms: Option<f32>,
    /// Its load (0..1): the dot's size.
    pub load: f32,
}

/// Peers round a centre.
#[derive(Clone, Debug, PartialEq)]
pub struct Orbit {
    pub peers: Vec<Orbiter>,
    /// The log axis: the time at the centre's edge and at the rim (ms).
    pub range: (f32, f32),
    /// The slow ring (ms).
    pub limit: f32,
    pub color: Rgba,
    pub warn: Rgba,
    pub alert: Rgba,
    pub ring: Rgba,
    pub spoke: Rgba,
    pub centre: Rgba,
    pub fly: f32,
}

fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

impl Orbit {
    pub fn new(
        peers: Vec<Orbiter>,
        limit: f32,
        color: Rgba,
        warn: Rgba,
        alert: Rgba,
        ring: Rgba,
    ) -> Orbit {
        Orbit {
            peers,
            range: (1.0, 4000.0),
            limit,
            color,
            warn,
            alert,
            ring,
            spoke: with_alpha(ring, 0.5),
            centre: color,
            fly: 1.0,
        }
    }

    pub fn fly(mut self, fly: f32) -> Orbit {
        self.fly = fly;
        self
    }

    /// Where `ms` falls between the hub (0) and the rim (1) on the log axis; a broken figure reads at the rim.
    pub fn distance(&self, ms: f32) -> f32 {
        let (lo, hi) = (
            self.range.0.max(0.01),
            self.range.1.max(self.range.0.max(0.01) * 1.01),
        );
        if !ms.is_finite() {
            return 1.0;
        }
        unit((ms.max(lo).ln() - lo.ln()) / (hi.ln() - lo.ln()))
    }

    /// Whether peer `i` is past the ring or did not answer.
    pub fn slow(&self, i: usize) -> bool {
        self.peers
            .get(i)
            .is_some_and(|p| p.ms.is_none_or(|ms| !ms.is_finite() || ms > self.limit))
    }

    /// Peer `i`'s progress out along its spoke at this fly.
    pub fn out(&self, i: usize) -> f32 {
        let n = self.peers.len().max(1) as f32;
        let start = 0.4 * i as f32 / n;
        let t = unit((unit(self.fly) - start) / 0.6);
        1.0 - (1.0 - t).powi(4)
    }

    fn angle(&self, i: usize) -> f32 {
        let n = self.peers.len().max(1) as f32;
        ((i as f32 + 0.5) / n) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2
    }
}

impl Chart for Orbit {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 8.0 || h <= 8.0 {
            return Vec::new();
        }
        let (cx, cy) = (w / 2.0, h / 2.0);
        let rim = (w.min(h) / 2.0 - 8.0).max(2.0);
        let hub = rim * 0.12;
        let r_of = |d: f32| hub + (rim - hub) * d;
        if look == PaintMode::Ascii {
            let cells = cell_grid::radial_text(w, h);
            let (cols, rows) = (cells.cols, cells.rows);
            if cols < 3 || rows < 3 {
                return Vec::new();
            }
            let mut grid = vec![vec![' '; cols]; rows];
            let (gc, gr) = (cols / 2, rows / 2);
            grid[gr][gc] = '@';
            for (i, p) in self.peers.iter().enumerate() {
                let d = p.ms.map_or(1.0, |ms| self.distance(ms)) * self.out(i);
                let a = self.angle(i);
                let x = cx + r_of(d) * a.cos();
                let y = cy + r_of(d) * a.sin();
                let (c, r) = (
                    cell_grid::bin(cells, x),
                    (((y - cells.y0) / cells.cell.1) as usize).min(rows - 1),
                );
                grid[r][c] = if self.slow(i) { '!' } else { 'o' };
            }
            let lines = grid.into_iter().map(|r| r.into_iter().collect()).collect();
            return cells.place(look::ascii_text(
                lines,
                cells.cell.0 / look::ASCII_ADVANCE,
                self.color,
            ));
        }
        let point = |a: f32, r: f32| (cx + r * a.cos(), cy + r * a.sin());
        let ring_r = r_of(self.distance(self.limit));
        let ring: Vec<(f32, f32)> = (0..=72)
            .map(|k| point(k as f32 / 72.0 * std::f32::consts::TAU, ring_r))
            .collect();
        let mut quiet = vec![Figure::Line {
            points: ring,
            width: 1.0,
            color: self.ring,
            dashed: true,
        }];
        let mut dots = Vec::new();
        let mut lit = Vec::new();
        for (i, p) in self.peers.iter().enumerate() {
            let a = self.angle(i);
            let d = p.ms.map_or(1.0, |ms| self.distance(ms));
            let r = r_of(d * self.out(i));
            quiet.push(Figure::Line {
                points: vec![point(a, hub), point(a, r_of(d).max(hub + 1.0))],
                width: 1.0,
                color: self.spoke,
                dashed: false,
            });
            let size = 2.5 + 3.5 * unit(p.load);
            let (x, y) = point(a, r);
            if p.ms.is_none() {
                // Hollow: a ring, not a disc (it did not answer, so it has nothing to fill it with).
                let ring: Vec<(f32, f32)> = (0..=16)
                    .map(|k| {
                        let t = k as f32 / 16.0 * std::f32::consts::TAU;
                        (x + size * t.cos(), y + size * t.sin())
                    })
                    .collect();
                dots.push(Figure::Line {
                    points: ring,
                    width: 1.4,
                    color: self.alert,
                    dashed: false,
                });
            } else if self.slow(i) {
                lit.push(Figure::Dot {
                    x,
                    y,
                    r: size,
                    color: self.warn,
                });
            } else {
                dots.push(Figure::Dot {
                    x,
                    y,
                    r: size,
                    color: self.color,
                });
            }
        }
        let centre = vec![Figure::Dot {
            x: cx,
            y: cy,
            r: hub.clamp(2.0, 6.0),
            color: self.centre,
        }];
        let mut out = fx::relook(quiet, look, w, h);
        out.extend(fx::relook(centre, look, w, h));
        out.extend(fx::relook(dots, look, w, h));
        if look == PaintMode::Flat {
            out.extend(glow(&lit, 3.0, 0.45, w, h));
        }
        out.extend(fx::relook(lit, look, w, h));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn orbit(peers: Vec<Orbiter>) -> Orbit {
        Orbit::new(
            peers,
            1000.0,
            rgb(0x5cc3d6),
            rgb(0xe0a43a),
            rgb(0xff7b72),
            rgb(0x2a3039),
        )
    }

    fn peer(ms: Option<f32>, load: f32) -> Orbiter {
        Orbiter { ms, load }
    }

    #[test]
    fn the_log_axis_spreads_fast_and_slow_and_the_ring_marks_the_limit() {
        let o = orbit(vec![
            peer(Some(12.0), 0.1),
            peer(Some(1800.0), 0.9),
            peer(None, 0.0),
        ]);
        assert!(o.distance(12.0) > 0.2 && o.distance(12.0) < 0.5);
        assert!(o.distance(1000.0) < o.distance(1800.0));
        assert_eq!(o.distance(f32::NAN), 1.0);
        assert!(!o.slow(0));
        assert!(o.slow(1));
        assert!(o.slow(2));
    }

    #[test]
    fn every_look_stays_inside_its_box() {
        let peers: Vec<Orbiter> = (0..9)
            .map(|i| match i {
                0 => peer(None, 0.5),
                1 => peer(Some(f32::INFINITY), 2.0),
                2 => peer(Some(0.0), -1.0),
                k => peer(Some(10.0_f32.powf(k as f32 * 0.5)), k as f32 / 9.0),
            })
            .collect();
        for look in PaintMode::ALL {
            for (w, h) in [(260.0, 220.0), (30.0, 20.0), (600.0, 120.0)] {
                let shapes = orbit(peers.clone()).fly(0.7).shapes(look, w, h);
                fx::inside(&shapes, w, h).unwrap_or_else(|e| panic!("{look:?} {w}x{h}: {e}"));
            }
        }
    }
}

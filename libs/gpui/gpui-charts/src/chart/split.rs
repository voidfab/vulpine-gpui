//! A split track. One axis from 0 to 1 (a probability), each item a tick on it: the items that went one way stand above
//! the line, the others hang below it, so where the two sides meet reads at a glance. The band where the two sides
//! overlap (an item kept below an item dropped above it) is shaded in the warn color; a clean split shows as a gap
//! between the sides. Flagged items (a label says the call was wrong) wear the flag color and a dot; the newest item is
//! the tall one and carries the chart's one light.
//!
//! `drop` (0..1, eased by the caller) brings the ticks in from the line outward, oldest first.

use gpui::Rgba;

use super::cell_grid;
use super::fx::{self, glow};
use super::Chart;
use vulpine_gpui_components::look::{with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// One item on the track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Notch {
    /// Where it falls (0..1).
    pub at: f32,
    /// Above the line (it went the "yes" way) or below.
    pub above: bool,
    /// A label says the call was wrong.
    pub flagged: bool,
}

/// Items on one axis, split by the way each went.
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    /// Oldest first; the last is the newest.
    pub ticks: Vec<Notch>,
    pub above: Rgba,
    pub below: Rgba,
    pub flag: Rgba,
    pub axis: Rgba,
    pub drop: f32,
}

fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

impl Split {
    pub fn new(ticks: Vec<Notch>, above: Rgba, below: Rgba, flag: Rgba, axis: Rgba) -> Split {
        Split {
            ticks,
            above,
            below,
            flag,
            axis,
            drop: 1.0,
        }
    }

    pub fn drop(mut self, drop: f32) -> Split {
        self.drop = drop;
        self
    }

    /// The overlap band (lo, hi): the lowest "above" item to the highest "below" one, when the sides cross.
    pub fn overlap(&self) -> Option<(f32, f32)> {
        let lo = self
            .ticks
            .iter()
            .filter(|t| t.above && t.at.is_finite())
            .map(|t| unit(t.at))
            .fold(f32::INFINITY, f32::min);
        let hi = self
            .ticks
            .iter()
            .filter(|t| !t.above && t.at.is_finite())
            .map(|t| unit(t.at))
            .fold(f32::NEG_INFINITY, f32::max);
        (lo.is_finite() && hi.is_finite() && lo <= hi).then_some((lo, hi))
    }

    /// The gap (lo, hi) between the sides when they do not cross.
    pub fn gap(&self) -> Option<(f32, f32)> {
        if self.overlap().is_some() {
            return None;
        }
        let hi_below = self
            .ticks
            .iter()
            .filter(|t| !t.above && t.at.is_finite())
            .map(|t| unit(t.at))
            .fold(f32::NEG_INFINITY, f32::max);
        let lo_above = self
            .ticks
            .iter()
            .filter(|t| t.above && t.at.is_finite())
            .map(|t| unit(t.at))
            .fold(f32::INFINITY, f32::min);
        (hi_below.is_finite() && lo_above.is_finite()).then_some((hi_below, lo_above))
    }

    /// Item `i`'s reach (0..1) at this drop.
    pub fn reach(&self, i: usize) -> f32 {
        let n = self.ticks.len().max(1) as f32;
        let start = 0.5 * i as f32 / n;
        let t = unit((unit(self.drop) - start) / 0.5);
        1.0 - (1.0 - t).powi(3)
    }
}

impl Chart for Split {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 8.0 || h <= 8.0 {
            return Vec::new();
        }
        let pad = 4.0;
        let x_of = |at: f32| pad + unit(at) * (w - 2.0 * pad);
        let mid = h / 2.0;
        if look == PaintMode::Ascii {
            let mut grid = cell_grid::text(w, h);
            if grid.cols > 1 && grid.cols.is_multiple_of(2) {
                grid.cols -= 1;
                grid.x0 += grid.cell.0 / 2.0;
            }
            let (cols, rows) = (grid.cols, grid.rows);
            if cols < 4 || rows < 3 {
                return Vec::new();
            }
            let mut up: Vec<char> = vec![' '; cols];
            let mut down: Vec<char> = vec![' '; cols];
            for t in &self.ticks {
                let c = cell_grid::bin(grid, x_of(t.at));
                let mark = if t.flagged { '!' } else { '|' };
                if t.above {
                    up[c] = mark;
                } else {
                    down[c] = mark;
                }
            }

            let lines = vec![
                up.into_iter().collect::<String>(),
                "─".repeat(cols),
                down.into_iter().collect::<String>(),
            ];
            return fx::ascii_at(lines, grid.x0, (h - 3.0 * grid.cell.1) / 2.0, self.above);
        }
        let reach = (mid - 4.0).max(2.0);
        let mut band = Vec::new();
        if let Some((lo, hi)) = self.overlap() {
            let (x0, x1) = (x_of(lo), x_of(hi));
            band.push(Figure::Rect {
                x: x0 - 2.0,
                y: 0.0,
                w: (x1 - x0 + 4.0).min(w - x0 + 2.0),
                h,
                color: with_alpha(self.flag, 0.14),
                radius: 0.0,
            });
        }
        let axis = Figure::Line {
            points: vec![(pad, mid), (w - pad, mid)],
            width: 1.0,
            color: self.axis,
            dashed: false,
        };
        let mut ticks = Vec::new();
        let mut lit = Vec::new();
        let mut dots = Vec::new();
        let last = self.ticks.len().saturating_sub(1);
        for (i, t) in self.ticks.iter().enumerate() {
            if !t.at.is_finite() {
                continue;
            }
            let x = x_of(t.at);
            let newest = i == last;
            let len = reach * if newest { 1.0 } else { 0.62 } * self.reach(i);
            if len <= 0.0 {
                continue;
            }
            let end = if t.above { mid - len } else { mid + len };
            let color = if t.flagged {
                self.flag
            } else if t.above {
                self.above
            } else {
                self.below
            };
            let tick = Figure::Line {
                points: vec![(x, mid), (x, end)],
                width: if newest { 2.0 } else { 1.5 },
                color,
                dashed: false,
            };
            if newest {
                lit.push(tick);
            } else {
                ticks.push(tick);
            }
            if t.flagged {
                dots.push(Figure::Dot {
                    x,
                    y: end,
                    r: 2.2,
                    color: self.flag,
                });
            }
        }
        let mut out = fx::relook(band, look, w, h);
        out.push(axis);
        out.extend(fx::relook(ticks, look, w, h));
        if look == PaintMode::Flat {
            out.extend(glow(&lit, 2.0, 0.4, w, h));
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

    fn tick(at: f32, above: bool) -> Notch {
        Notch {
            at,
            above,
            flagged: false,
        }
    }

    fn split(ticks: Vec<Notch>) -> Split {
        Split::new(
            ticks,
            rgb(0xff7a3d),
            rgb(0x97a0ad),
            rgb(0xe0a43a),
            rgb(0x2a3039),
        )
    }

    #[test]
    fn crossing_sides_shade_their_overlap_and_a_clean_split_shows_its_gap() {
        let crossed = split(vec![
            tick(0.34, false),
            tick(0.61, true),
            tick(0.4, true),
            tick(0.5, false),
        ]);
        assert_eq!(crossed.overlap(), Some((0.4, 0.5)));
        assert_eq!(crossed.gap(), None);
        let clean = split(vec![tick(0.08, false), tick(0.34, false), tick(0.72, true)]);
        assert_eq!(clean.overlap(), None);
        assert_eq!(clean.gap(), Some((0.34, 0.72)));
        assert_eq!(split(Vec::new()).gap(), None);
    }

    #[test]
    fn every_look_stays_inside_its_box() {
        let mut ticks: Vec<Notch> = (0..30)
            .map(|i| tick((i as f32 * 0.37).fract(), i % 3 != 0))
            .collect();
        ticks[4].flagged = true;
        ticks.push(tick(f32::NAN, true));
        ticks.push(tick(7.0, false));
        for look in PaintMode::ALL {
            for (w, h) in [(400.0, 90.0), (30.0, 20.0), (900.0, 40.0)] {
                let s = split(ticks.clone()).drop(0.6);
                let shapes = s.shapes(look, w, h);
                fx::inside(&shapes, w, h).unwrap_or_else(|e| panic!("{look:?} {w}x{h}: {e}"));
            }
        }
    }
}

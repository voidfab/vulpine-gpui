//! A beeswarm. Rows of samples on one shared axis, one dot per sample, dots that would overlap stacked above and below
//! the row's line, a tick at each row's median and a dashed line at an objective. Dots past the objective take the
//! `over` color, so a row's spill past its budget reads at a glance.
//!
//! `settle` (0..1, driven linearly by the caller) brings the dots in: each starts at its row's median and eases out
//! (cubic) to its place, the ones nearest the median first and the outliers last (a 35 % stagger), so a row's shape
//! grows from its middle.

use gpui::Rgba;

use super::cell_grid;
use super::fx;
use super::{share, Chart};
use vulpine_gpui_components::look::{with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// One row: its samples and the colors of the dots inside and past the objective.
#[derive(Clone, Debug, PartialEq)]
pub struct SwarmRow {
    pub samples: Vec<f32>,
    pub within: Rgba,
    pub over: Rgba,
}

/// Rows of samples across `range`.
#[derive(Clone, Debug, PartialEq)]
pub struct Swarm {
    pub rows: Vec<SwarmRow>,
    pub range: (f32, f32),
    /// The objective's value and color (a dashed line top to bottom).
    pub objective: Option<(f32, Rgba)>,
    /// The median ticks' color.
    pub median: Rgba,
    /// How far the dots have settled (0..1).
    pub settle: f32,
}

/// The stagger: the last dot starts this share of the way through `settle`.
pub const STAGGER: f32 = 0.35;

/// A dot's place: its row, its final centre and its row's median x.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub row: usize,
    pub x: f32,
    pub y: f32,
    pub from_x: f32,
    pub from_y: f32,
    /// 0 for the dot at the median, 1 for the row's farthest.
    pub order: f32,
    pub over: bool,
}

/// The median of `values` (0 for none).
pub fn median(values: &[f32]) -> f32 {
    let mut v: Vec<f32> = values.iter().copied().filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f32::total_cmp);
    let m = v.len() / 2;
    if v.len() % 2 == 1 {
        v[m]
    } else {
        (v[m - 1] + v[m]) / 2.0
    }
}

impl Swarm {
    pub fn new(rows: Vec<SwarmRow>, range: (f32, f32), median: Rgba) -> Self {
        Swarm {
            rows,
            range,
            objective: None,
            median,
            settle: 1.0,
        }
    }

    pub fn objective(mut self, value: f32, color: Rgba) -> Self {
        self.objective = Some((value, color));
        self
    }

    pub fn settle(mut self, settle: f32) -> Self {
        self.settle = settle;
        self
    }

    /// The dot radius for a `h` px box.
    pub fn radius(&self, h: f32) -> f32 {
        let band = h / self.rows.len().max(1) as f32;
        (band / 14.0).clamp(1.3, 2.6)
    }

    /// A value's x in a `w` px box.
    pub fn x(&self, v: f32, w: f32) -> f32 {
        w * share(v, self.range)
    }

    /// Every dot's place in a `w` x `h` box.
    pub fn place(&self, w: f32, h: f32) -> Vec<Placed> {
        let r = self.radius(h);
        let band = h / self.rows.len().max(1) as f32;
        let d = 2.0 * r + 0.6;
        let limit = ((band / 2.0 - r) / d).floor().max(0.0);
        let mut out = Vec::new();
        for (row_i, row) in self.rows.iter().enumerate() {
            let cy = band * (row_i as f32 + 0.5);
            let mid = self.x(median(&row.samples), w);
            let mut values: Vec<f32> = row
                .samples
                .iter()
                .copied()
                .filter(|v| v.is_finite())
                .collect();
            values.sort_by(f32::total_cmp);
            let far = values
                .iter()
                .map(|v| (self.x(*v, w) - mid).abs())
                .fold(1.0_f32, f32::max);
            let mut counts: std::collections::HashMap<i32, u32> = std::collections::HashMap::new();
            for v in values {
                let x = self.x(v, w).clamp(r, (w - r).max(r));
                let bin = (x / d).round() as i32;
                let k = counts.entry(bin).or_insert(0);
                let raw = (*k).div_ceil(2);
                let up = *k % 2 == 1;
                *k += 1;
                // Past the band's height a bin wraps: the next dots stack again half a dot to one side, so a dense
                // median reads as a wider column, never as a flat bar of overlapping dots.
                let cap = limit as u32 + 1;
                let (level, wrap) = ((raw % cap) as f32, raw / cap);
                let side = if wrap % 2 == 1 { 1.0 } else { -1.0 };
                let x = (x + side * wrap.min(4) as f32 * d * 0.5).clamp(r, (w - r).max(r));
                let y = if up { cy - level * d } else { cy + level * d };
                out.push(Placed {
                    row: row_i,
                    x,
                    y,
                    from_x: mid.clamp(r, (w - r).max(r)),
                    from_y: cy,
                    order: (x - mid).abs() / far,
                    over: self.objective.is_some_and(|(o, _)| v > o),
                });
            }
        }
        out
    }

    /// A dot's settled share at this `settle`, eased out (cubic).
    pub fn progress(&self, order: f32) -> f32 {
        let s = if self.settle.is_finite() {
            self.settle.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let start = STAGGER * order.clamp(0.0, 1.0);
        let t = ((s - start) / (1.0 - STAGGER)).clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }
}

impl Chart for Swarm {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 || self.rows.is_empty() {
            return Vec::new();
        }
        let band = h / self.rows.len() as f32;
        if look == PaintMode::Ascii {
            let mut grid = cell_grid::text(w, h);
            if grid.cols > 1 && grid.cols.is_multiple_of(2) {
                grid.cols -= 1;
                grid.x0 += grid.cell.0 / 2.0;
            }
            let (cols, rows) = (grid.cols, grid.rows);
            if cols == 0 || rows == 0 {
                return Vec::new();
            }
            let mut out = Vec::new();
            for (i, row) in self.rows.iter().enumerate() {
                let mut count = vec![0u32; cols];
                for v in row.samples.iter().filter(|v| v.is_finite()) {
                    let c = cell_grid::bin(grid, self.x(*v, w));
                    count[c] += 1;
                }
                let mid = cell_grid::bin(grid, self.x(median(&row.samples), w));
                let obj = self
                    .objective
                    .map(|(o, _)| cell_grid::bin(grid, self.x(o, w)));
                let text: String = (0..cols)
                    .map(|c| match (count[c], c == mid, Some(c) == obj) {
                        (_, true, _) => '|',
                        (0, _, true) => '¦',
                        (0, _, _) => ' ',
                        (1, _, _) => '·',
                        (2..=3, _, _) => '•',
                        _ => '●',
                    })
                    .collect();
                let line = grid.cell.1;
                let y = grid.y(((i as f32 + 0.5) * rows as f32 / self.rows.len() as f32) as usize);
                if y + line <= h + 0.5 {
                    out.extend(fx::ascii_at(vec![text], grid.x0, y, row.within));
                }
            }
            return out;
        }
        let r = self.radius(h);
        let mut guides = Vec::new();
        if let Some((o, color)) = self.objective {
            let x = self.x(o, w);
            guides.push(Figure::Line {
                points: vec![(x, 0.0), (x, h)],
                width: 1.0,
                color: with_alpha(color, color.a * 0.7),
                dashed: true,
            });
        }
        let mut dots = Vec::new();
        for p in self.place(w, h) {
            let k = self.progress(p.order);
            if k <= 0.0 {
                continue;
            }
            let row = &self.rows[p.row];
            let color = if p.over { row.over } else { row.within };
            dots.push(Figure::Dot {
                x: p.from_x + (p.x - p.from_x) * k,
                y: p.from_y + (p.y - p.from_y) * k,
                r,
                color: with_alpha(color, color.a * (0.35 + 0.65 * k)),
            });
        }
        let mut ticks = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            if row.samples.is_empty() {
                continue;
            }
            let x = self.x(median(&row.samples), w).clamp(1.0, w - 1.0);
            let cy = band * (i as f32 + 0.5);
            let half = (band * 0.3).min(4.0 * r + 2.0);
            ticks.push(Figure::Rect {
                x: x - 1.0,
                y: (cy - half).max(0.0),
                w: 2.0,
                h: (2.0 * half).min(h),
                color: self.median,
                radius: 1.0,
            });
        }
        let mut out = fx::relook(guides, look, w, h);
        out.extend(fx::relook(dots, look, w, h));
        out.extend(fx::relook(ticks, look, w, h));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn swarm() -> Swarm {
        let row = |base: f32| SwarmRow {
            samples: (0..48)
                .map(|i| {
                    base + ((i as f32 * 1.7).sin() * 0.3 + (i as f32 * 0.37).cos() * 0.2) * base
                })
                .collect(),
            within: rgb(0x5ee0ac),
            over: rgb(0x8d929b),
        };
        Swarm::new(
            vec![row(1.2), row(0.4), row(2.6)],
            (0.0, 4.0),
            rgb(0xffffff),
        )
        .objective(2.0, rgb(0x8d929b))
    }

    #[test]
    fn the_median_and_the_places_follow_the_samples() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), 2.5);
        assert_eq!(median(&[]), 0.0);
        let s = swarm();
        let placed = s.place(400.0, 120.0);
        assert_eq!(placed.len(), 144);
        // Each dot stays in its row's band; the third row spills past the objective.
        for p in &placed {
            let band = 40.0;
            assert!(p.y >= band * p.row as f32 - 0.01 && p.y <= band * (p.row + 1) as f32 + 0.01);
        }
        assert!(placed.iter().any(|p| p.row == 2 && p.over));
        assert!(!placed.iter().any(|p| p.row == 1 && p.over));
    }

    #[test]
    fn settling_moves_the_median_dots_first() {
        let s = swarm().settle(0.3);
        assert!(s.progress(0.0) > 0.5);
        assert_eq!(s.progress(1.0), 0.0);
        let done = swarm();
        assert_eq!(done.progress(1.0), 1.0);
        assert!(swarm()
            .settle(0.0)
            .shapes(PaintMode::Flat, 300.0, 90.0)
            .iter()
            .all(|s| !matches!(s, Figure::Dot { .. })));
    }

    #[test]
    fn every_look_paints_inside_the_box_and_only_ascii_writes() {
        for look in PaintMode::ALL {
            let shapes = swarm().shapes(look, 300.0, 120.0);
            assert!(!shapes.is_empty(), "{look:?}");
            fx::inside(&shapes, 300.0, 120.0).unwrap_or_else(|e| panic!("{look:?}: {e}"));
            let text = shapes.iter().any(|s| matches!(s, Figure::Text { .. }));
            assert_eq!(text, look == PaintMode::Ascii, "{look:?}");
        }
    }
}

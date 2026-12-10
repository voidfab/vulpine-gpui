//! Where a cell look's grid sits in its chart's box. A dither cell, an LED, a pixel block and a glyph are whole cells,
//! and a box is rarely a whole number of them, so something is left over. Every look used to start its grid at the
//! box's (0, 0) and leave the whole remainder on the right and at the bottom: a ring drawn about the box's centre then
//! met the grid at a different phase on its left and its right, and a chart stopped short of its right edge.
//!
//! Here the remainder is placed on purpose:
//!
//! - [`Cells::middle`]: the grid centred in the box both ways (a heat map, a field);
//! - [`Cells::floor`]: centred across and standing on the box's bottom, the remainder on top (anything with a
//!   baseline: a curve, bars);
//! - [`ring_band`]: the cells of a ring's band on a grid with a line through the ring's centre both ways, so the band
//!   is its own mirror about the centre's vertical line; its outer edge and its thickness are whole cells (no lone
//!   cell where the circle touches a grid line, no thin spot on the diagonals) and it ends on a flat foot each side.
//!
//! Pure geometry: px in a chart's box in, px out. Nothing here animates.

use super::Figure;

/// A grid of whole cells in a `w` x `h` box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cells {
    /// The cell, px (across, down).
    pub cell: (f32, f32),
    pub cols: usize,
    pub rows: usize,
    /// The grid's top-left corner in the box, px.
    pub x0: f32,
    pub y0: f32,
}

/// How many whole `cell`s fit `len` (a hair of slack, so 96.0 / 3.0 computed as 31.999 still holds 32).
fn whole(len: f32, cell: f32) -> usize {
    if !(len > 0.0 && cell > 0.0) {
        return 0;
    }
    ((len + 0.01) / cell).floor() as usize
}

impl Cells {
    /// The grid centred in the box: the same remainder left and right, and top and bottom.
    pub fn middle(cell: (f32, f32), w: f32, h: f32) -> Cells {
        let (cols, rows) = (whole(w, cell.0), whole(h, cell.1));
        Cells {
            cell,
            cols,
            rows,
            x0: ((w - cols as f32 * cell.0) / 2.0).max(0.0),
            y0: ((h - rows as f32 * cell.1) / 2.0).max(0.0),
        }
    }

    /// The grid centred across the box and standing on its bottom: the same remainder left and right, the rows'
    /// remainder on top, so a chart still stands on its baseline.
    pub fn floor(cell: (f32, f32), w: f32, h: f32) -> Cells {
        let mut cells = Cells::middle(cell, w, h);
        cells.y0 = (h - cells.rows as f32 * cell.1).max(0.0);
        cells
    }

    /// Square cells of `cell` px, centred ([`Cells::middle`]).
    pub fn square(cell: f32, w: f32, h: f32) -> Cells {
        Cells::middle((cell, cell), w, h)
    }

    /// Square cells of `cell` px on the box's bottom ([`Cells::floor`]).
    pub fn square_floor(cell: f32, w: f32, h: f32) -> Cells {
        Cells::floor((cell, cell), w, h)
    }

    /// The grid's width and height, px.
    pub fn size(&self) -> (f32, f32) {
        (
            self.cols as f32 * self.cell.0,
            self.rows as f32 * self.cell.1,
        )
    }

    /// Column `c`'s left edge in the box, px.
    pub fn x(&self, c: usize) -> f32 {
        self.x0 + c as f32 * self.cell.0
    }

    /// Row `r`'s top edge in the box, px.
    pub fn y(&self, r: usize) -> f32 {
        self.y0 + r as f32 * self.cell.1
    }

    /// The centre of cell (`c`, `r`) in the box, px.
    pub fn centre(&self, c: usize, r: usize) -> (f32, f32) {
        (self.x(c) + self.cell.0 / 2.0, self.y(r) + self.cell.1 / 2.0)
    }

    /// The fraction (0..1) across the grid of column `c`'s centre: where a curve is sampled for that column.
    pub fn t(&self, c: usize) -> f32 {
        (c as f32 + 0.5) / self.cols.max(1) as f32
    }

    /// The first column whose left edge is at or right of `x` (box px), and the column after the last one whose right
    /// edge is at or left of `x1`: the whole columns inside `x..x1`. The same span for a mirrored pair of edges.
    pub fn columns_inside(&self, x: f32, x1: f32) -> (usize, usize) {
        let first = ((x - self.x0) / self.cell.0 - 1e-3).ceil().max(0.0) as usize;
        let end = ((x1 - self.x0) / self.cell.0 + 1e-3).floor().max(0.0) as usize;
        (
            first.min(self.cols),
            end.min(self.cols).max(first.min(self.cols)),
        )
    }

    /// The first of the `n` whole columns nearest a span centred at `mid` (box px). A span left of the grid's centre
    /// rounds a tie to the left and one right of it to the right, so a span and its mirror get mirrored columns.
    pub fn columns_about(&self, mid: f32, n: usize) -> usize {
        let m = (mid - self.x0) / self.cell.0;
        let u = m - n as f32 / 2.0;
        let first = if m < self.cols as f32 / 2.0 - 1e-3 {
            (u - 0.5 - 1e-3).ceil()
        } else {
            (u + 0.5 + 1e-3).floor()
        };
        (first.max(0.0) as usize).min(self.cols.saturating_sub(n))
    }

    /// Where slot `i` of `n` equal slots starts, in half columns from the grid's left: the grid shared out so the
    /// slots reach both of its ends and slot `i` is the mirror of slot `n - 1 - i` (`half_slot(n, n)` is the grid's
    /// end, twice its columns). Half columns, because an odd number of columns has no whole column at its middle.
    pub fn half_slot(&self, i: usize, n: usize) -> usize {
        let (n, halves) = (n.max(1), self.cols * 2);
        if i * 2 <= n {
            i * halves / n
        } else {
            halves - (n - i.min(n)) * halves / n
        }
    }

    /// The whole rows inside `y..y1` ([`Cells::columns_inside`], down the box).
    pub fn rows_inside(&self, y: f32, y1: f32) -> (usize, usize) {
        let first = ((y - self.y0) / self.cell.1 - 1e-3).ceil().max(0.0) as usize;
        let end = ((y1 - self.y0) / self.cell.1 + 1e-3).floor().max(0.0) as usize;
        (
            first.min(self.rows),
            end.min(self.rows).max(first.min(self.rows)),
        )
    }

    /// `shapes` drawn from the grid's own corner, moved to where the grid sits in the box.
    pub fn place(&self, shapes: Vec<Figure>) -> Vec<Figure> {
        shift(shapes, self.x0, self.y0)
    }
}

/// `shapes` moved by (`dx`, `dy`) px.
pub fn shift(mut shapes: Vec<Figure>, dx: f32, dy: f32) -> Vec<Figure> {
    if dx == 0.0 && dy == 0.0 {
        return shapes;
    }
    for shape in &mut shapes {
        match shape {
            Figure::Rect { x, y, .. } | Figure::Text { x, y, .. } | Figure::Dot { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Figure::Line { points, .. } | Figure::Area { points, .. } => {
                for p in points {
                    p.0 += dx;
                    p.1 += dy;
                }
            }
        }
    }
    shapes
}

/// One cell of a ring's band ([`ring_band`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandCell {
    /// The cell's top-left corner in the box, px.
    pub x: f32,
    pub y: f32,
    /// The cell's column and row counted from the ring's centre: column 0 is the first right of the centre line,
    /// column -1 its mirror; row 0 the first below the centre.
    pub col: i32,
    pub row: i32,
    /// How far round the ring the cell's centre is from 12 o'clock, in degrees (0 straight up, 180 straight down),
    /// the same for a cell and its mirror.
    pub from_top: f32,
}

impl BandCell {
    /// Whether the cell is right of the ring's centre line.
    pub fn right(&self) -> bool {
        self.col >= 0
    }

    /// The cell's place along a sweep that runs clockwise through 12 o'clock and is `sweep` degrees long, in degrees
    /// from the sweep's start (its lower left), held to `0..=sweep` (a cell of the ring's flat foot, a little past
    /// the sweep's end, reads as the end). Exactly mirrored: a cell at `a` has its mirror at `sweep - a`.
    pub fn along(&self, sweep: f32) -> f32 {
        let from_top = self.from_top.min(sweep / 2.0);
        if self.right() {
            sweep / 2.0 + from_top
        } else {
            sweep / 2.0 - from_top
        }
    }

    /// The cell's column mirrored onto the right half (column -1 reads as 0, -2 as 1): a threshold map read by this
    /// index gives a cell and its mirror the same grain.
    pub fn mirrored_col(&self) -> u32 {
        (if self.col < 0 {
            -self.col - 1
        } else {
            self.col
        }) as u32
    }

    /// The cell's row as an index from 0 for a threshold map (`reach` is [`ring_reach`]).
    pub fn row_index(&self, reach: i32) -> u32 {
        (self.row + reach).max(0) as u32
    }
}

/// The band's outer radius in whole cells: `outer` px rounded to the nearest cell, held inside the box (the centre's
/// distance to the box's left, right and top edges).
pub fn ring_reach(cell: f32, (cx, cy): (f32, f32), outer: f32, w: f32) -> i32 {
    if cell.is_nan() || cell <= 0.0 {
        return 0;
    }
    let room = (cx.min(w - cx).min(cy) / cell + 1e-3).floor();
    (outer / cell).round().min(room).max(1.0) as i32
}

/// The band's thickness in whole cells: `band` px rounded to the nearest cell, at least one. A band of a cell and a
/// half is two cells thick at the top and the sides and one on the diagonals; a whole number is the same all round.
pub fn ring_thickness(cell: f32, band: f32) -> i32 {
    if cell.is_nan() || cell <= 0.0 {
        return 1;
    }
    (band / cell).round().max(1.0) as i32
}

/// The cells of `cell` px in a ring's band about (`cx`, `cy`), open at the bottom: the grid has a line through the
/// centre both ways, the band's outer edge is `outer` px snapped to whole cells ([`ring_reach`]), it is `band` px
/// thick snapped to whole cells ([`ring_thickness`]), and it ends on a flat foot each side: the last row is the one
/// the stroke's end (`half_sweep` degrees from 12 o'clock) is in, so no lone cell trails round the corner. A cell is
/// in the band when its centre is. A cell and its mirror about the centre's vertical line are both in or both out
/// (their distances are the same number, not two that round apart), top row first, left to right.
pub fn ring_band(
    cell: f32,
    centre: (f32, f32),
    outer: f32,
    band: f32,
    half_sweep: f32,
    w: f32,
    h: f32,
) -> Vec<BandCell> {
    let mut out = Vec::new();
    if !(cell > 0.0 && w > 0.0 && h > 0.0) {
        return out;
    }
    let (cx, cy) = centre;
    let reach = ring_reach(cell, centre, outer, w);
    let far = reach as f32 * cell;
    let near = (far - ring_thickness(cell, band) as f32 * cell).max(0.0);
    // The foot: how far below the centre the middle of the stroke ends.
    let foot = -(far + near) / 2.0 * half_sweep.to_radians().cos();
    for row in -reach..reach {
        let dy = (row as f32 + 0.5) * cell;
        if dy > foot + 1e-3 || cy + dy + cell / 2.0 > h + 0.01 {
            break;
        }
        for col in -reach..reach {
            let dx = (col as f32 + 0.5) * cell;
            let d = (dx * dx + dy * dy).sqrt();
            if d > far + 1e-3 || d <= near + 1e-3 {
                continue;
            }
            out.push(BandCell {
                x: cx + col as f32 * cell,
                y: cy + row as f32 * cell,
                col,
                row,
                from_top: dx.abs().atan2(-dy).to_degrees(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_splits_its_remainder_evenly_and_a_floor_grid_stands_on_the_bottom() {
        // 100 px of 6 px cells: 16 cells and 4 px over, 2 px each side.
        let g = Cells::square(6.0, 100.0, 50.0);
        assert_eq!((g.cols, g.rows), (16, 8));
        assert_eq!((g.x0, g.y0), (2.0, 1.0));
        assert_eq!(g.x(16), 98.0);
        let f = Cells::square_floor(6.0, 100.0, 50.0);
        assert_eq!((f.x0, f.y0, f.y(f.rows)), (2.0, 2.0, 50.0));
        // A whole number of cells: no remainder, the grid is the box.
        let whole = Cells::square(3.0, 96.0, 96.0);
        assert_eq!((whole.cols, whole.x0, whole.y0), (32, 0.0, 0.0));
        // No room: no cells, never a negative corner.
        let none = Cells::square(6.0, 0.0, -4.0);
        assert_eq!((none.cols, none.rows, none.x0, none.y0), (0, 0, 0.0, 0.0));
    }

    #[test]
    fn whole_columns_inside_a_span_mirror() {
        let g = Cells::square(3.0, 100.0, 30.0);
        // 33 columns from 0.5 px. A span and its mirror about the box's centre hold mirrored columns.
        for (a, b) in [(7.0, 20.0), (0.0, 9.9), (41.3, 58.7), (12.5, 13.0)] {
            let (first, end) = g.columns_inside(a, b);
            let (m_first, m_end) = g.columns_inside(100.0 - b, 100.0 - a);
            assert_eq!((g.cols - end, g.cols - first), (m_first, m_end), "{a}..{b}");
            assert!(g.x(first) >= a - 0.01 && g.x(end) <= b + 0.01 || first == end);
        }
    }

    #[test]
    fn spans_and_slots_take_mirrored_columns() {
        let g = Cells::square(6.0, 100.0, 30.0);
        for (mid, n) in [(9.0, 2), (17.5, 3), (30.0, 1), (44.0, 4), (5.0, 2)] {
            let (a, b) = (g.columns_about(mid, n), g.columns_about(100.0 - mid, n));
            assert_eq!(a + n, g.cols - b, "{mid} {n}: {a} and {b}");
        }
        // 16 and 15 columns in 5, 12 and 24 slots: the starts mirror, run from 0 to the end and never go back.
        for g in [g, Cells::square(6.0, 94.0, 30.0)] {
            for n in [5, 7, 12, 16, 24] {
                let starts: Vec<usize> = (0..=n).map(|i| g.half_slot(i, n)).collect();
                assert_eq!((starts[0], starts[n]), (0, g.cols * 2), "{starts:?}");
                assert!(starts.windows(2).all(|w| w[1] >= w[0]), "{starts:?}");
                assert!(
                    (0..=n).all(|i| starts[i] + starts[n - i] == g.cols * 2),
                    "{starts:?}"
                );
            }
        }
    }

    #[test]
    fn a_ring_band_is_its_own_mirror_and_has_no_lone_cell_where_it_touches_the_grid() {
        for (cell, w, outer, band) in [
            (6.0, 72.0, 33.0, 9.0),
            (6.0, 77.0, 35.5, 9.0),
            (3.0, 72.0, 33.0, 7.5),
            (3.0, 85.3, 39.7, 7.5),
            (3.0, 61.0, 27.5, 7.5),
        ] {
            let cells = ring_band(cell, (w / 2.0, w / 2.0), outer, band, 135.0, w, w);
            assert!(cells.len() > 12, "{cell} {w}: {} cells", cells.len());
            for c in &cells {
                let twin = cells
                    .iter()
                    .find(|m| m.row == c.row && m.col == -c.col - 1)
                    .unwrap_or_else(|| panic!("{cell} {w}: no mirror of {c:?}"));
                assert_eq!(twin.from_top, c.from_top);
                assert!((twin.x + cell - (w - c.x)).abs() < 1e-3, "{twin:?} {c:?}");
                assert!(
                    c.x >= -0.01 && c.x + cell <= w + 0.01 && c.y >= -0.01,
                    "{c:?}"
                );
            }
            // The outermost column, the top row and the foot: a run of several cells, never one alone.
            let left = cells.iter().map(|c| c.col).min().unwrap();
            let top = cells.iter().map(|c| c.row).min().unwrap();
            let last = cells.iter().map(|c| c.row).max().unwrap();
            let run = cells.iter().filter(|c| c.col == left).count();
            let cap = cells.iter().filter(|c| c.row == top).count();
            let foot = cells.iter().filter(|c| c.row == last && c.col < 0).count();
            let thick = ring_thickness(cell, band) as usize;
            assert!(
                run >= 2 && cap >= 2 && foot >= thick,
                "{cell} {w}: side run {run}, top run {cap}, foot {foot} of {thick}"
            );
            // Open at the bottom: nothing straight under the centre.
            assert!(!cells
                .iter()
                .any(|c| c.row > 0 && (c.col == 0 || c.col == -1)));
            // The same thickness all round: every row through the ring's sides crosses `thick` cells a side.
            for c in cells.iter().filter(|c| c.row == 0 || c.row == -1) {
                let across = cells.iter().filter(|m| m.row == c.row && m.col < 0).count();
                assert_eq!(across, thick, "{cell} {w}: row {} is {across} thick", c.row);
            }
        }
    }

    #[test]
    fn a_band_cells_place_along_a_sweep_mirrors_about_its_middle() {
        let cells = ring_band(6.0, (36.0, 36.0), 33.0, 9.0, 135.0, 72.0, 72.0);
        for c in &cells {
            let twin = cells
                .iter()
                .find(|m| m.row == c.row && m.col == -c.col - 1)
                .unwrap();
            assert!((c.along(270.0) + twin.along(270.0) - 270.0).abs() < 1e-4);
            assert_eq!(c.mirrored_col(), twin.mirrored_col());
        }
        // Every cell is on the sweep (a foot cell reads as the sweep's end); the top is at its middle.
        assert!(cells
            .iter()
            .all(|c| (0.0..=270.0).contains(&c.along(270.0))));
        assert_eq!(ring_thickness(6.0, 9.0), 2);
        assert_eq!((ring_thickness(3.0, 7.5), ring_thickness(6.0, 2.0)), (3, 1));
        let top = cells
            .iter()
            .min_by(|a, b| a.from_top.total_cmp(&b.from_top))
            .unwrap();
        assert!((top.along(270.0) - 135.0).abs() < 12.0);
    }
}

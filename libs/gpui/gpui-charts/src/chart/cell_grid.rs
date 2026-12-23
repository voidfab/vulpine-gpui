//! Shared sampling for the small panel charts. Resolve exact halfway cases toward the outside of the box
//! on both sides, and keep a mark dead on the center line there even on an even grid.
use vulpine_gpui_components::look::{self, Cells};

pub(super) fn text(w: f32, h: f32) -> Cells {
    Cells::middle(look::AsciiTune::DEFAULT.cell, w, h)
}

/// A radial text plot needs one actual glyph at its pole. Shrink the type in a short box rather than cutting
/// the top or bottom off. Leave half a column on either side when the ordinary grid would have an even count.
pub(super) fn radial_text(w: f32, h: f32) -> Cells {
    let size = look::AsciiTune::DEFAULT.cell.0.min(w / 3.0).min(h / 6.0);
    let mut cells = Cells::middle((size, size * 2.0), w, h);
    if cells.cols.is_multiple_of(2) && cells.cols > 0 {
        cells.cols -= 1;
        cells.x0 += size / 2.0;
    }
    if cells.rows.is_multiple_of(2) && cells.rows > 0 {
        cells.rows -= 1;
        cells.y0 += size;
    }
    cells
}

pub(super) fn bin(cells: Cells, x: f32) -> usize {
    cells.columns_about(x, 1)
}

/// Sources represented by one tile. Magnification repeats a center sample, with ties toward
/// the middle. Minification partitions the entire input, including both edges.
pub(super) fn bucket(c: usize, cols: usize, n: usize) -> std::ops::Range<usize> {
    if n > cols {
        return c * n / cols..(c + 1) * n / cols;
    }
    let (num, den) = ((2 * c + 1) * n, 2 * cols);
    let i = num / den - usize::from(num.is_multiple_of(den) && 2 * c + 1 > cols);
    i..i + 1
}

/// Thin a row in time order. A pair of output columns carries the high and low of its source
/// interval, in the order they occurred. Work from both edges so a mirrored series stays mirrored.
/// An unpaired column on a side keeps its endpoint; an odd center carries the middle sample.
pub(super) fn envelope(n: usize, cols: usize, level: impl Fn(usize) -> f32) -> Vec<f32> {
    if n == 0 || cols == 0 {
        return Vec::new();
    }
    if n <= cols {
        return (0..cols).map(|c| level(bucket(c, cols, n).start)).collect();
    }
    let extremes = |range: std::ops::Range<usize>, right: bool| {
        let mut lo = range.start;
        let mut hi = lo;
        let mut low = level(lo);
        let mut high = low;
        for i in range.skip(1) {
            let v = level(i);
            // Resolve equal extrema toward the outside on both halves.
            if v < low || (right && v == low) {
                (lo, low) = (i, v);
            }
            if v > high || (right && v == high) {
                (hi, high) = (i, v);
            }
        }
        [lo.min(hi), lo.max(hi)]
    };
    if cols < 4 {
        if cols == 1 {
            return vec![(0..n).map(level).fold(0.0, f32::max)];
        }
        let mut indices = extremes(0..n, false).to_vec();
        if cols == 3 {
            indices.push(n / 2);
            indices.sort_unstable();
        }
        return indices.into_iter().map(level).collect();
    }
    let mut out = vec![0.0; cols];
    let half = cols / 2;
    let pairs = half / 2;
    let edge = half % 2;
    if edge != 0 {
        out[0] = level(0);
        out[cols - 1] = level(n - 1);
    }
    let middle = cols % 2;
    if middle != 0 {
        out[half] = level(n / 2);
    }
    let span = (n + 1 - middle) / 2;
    let boundary = |k: usize| edge + k * (span - edge) / pairs;
    for pair in 0..pairs {
        let (a, b) = (boundary(pair), boundary(pair + 1));
        let left = edge + 2 * pair;
        let right = cols - left - 2;
        out[left..left + 2].copy_from_slice(&extremes(a..b, false).map(&level));
        out[right..right + 2].copy_from_slice(&extremes(n - b..n - a, true).map(&level));
    }
    out
}

/// First x and number of aligned columns nearest the span. Keep narrow marks, including a central median.
pub(super) fn span(cells: Cells, x: f32, width: f32) -> (f32, usize) {
    let mid = x + width / 2.0;
    let n = ((width / cells.cell.0).round().max(1.0) as usize).min(cells.cols);
    let first = if (mid - (cells.x0 + cells.size().0 / 2.0)).abs() < 1e-3 {
        cells.x0 + (cells.cols - n) as f32 * cells.cell.0 / 2.0
    } else {
        cells.x(cells.columns_about(mid, n))
    };
    (first, n)
}

/// Full-circle counterpart of the open gauge: reflect the upper half instead of clipping the bottom at the
/// gauge's flat foot. Both sides use the same angular distances, even for cells on a sector boundary.
pub(super) fn wheel(
    mode: vulpine_gpui_looks::paint::PaintMode,
    size: (f32, f32),
    outer: f32,
    thickness: f32,
    slots: usize,
    mut ink: impl FnMut(usize, f32) -> gpui::Rgba,
) -> Vec<look::Figure> {
    use vulpine_gpui_looks::paint::PaintMode;
    let pitch = match mode {
        PaintMode::Dither => look::DITHER_CELL,
        PaintMode::DotMatrix => look::DOT_PITCH,
        PaintMode::Pixel => look::PIXEL,
        _ => return Vec::new(),
    };
    let (w, h) = size;
    if slots == 0 || w.min(h) < 2.0 * pitch {
        return Vec::new();
    }
    let centre = (w / 2.0, h / 2.0);
    let reach = look::ring_reach(pitch, centre, outer, w);
    let band = look::ring_thickness(pitch, thickness).min(reach);
    let inner = reach - band;
    let mut out = Vec::new();
    for c in look::ring_band(pitch, centre, outer, thickness, 90.0, w, h) {
        let dx = c.mirrored_col() as f32 + 0.5;
        let dy = c.row as f32 + 0.5;
        let radius = dx.hypot(dy);
        let depth = ((radius - inner as f32) / band as f32).clamp(0.0, 1.0);
        for (angle, y) in [(c.from_top, c.y), (180.0 - c.from_top, h - c.y - pitch)] {
            let slot = angle / 360.0 * slots as f32;
            let arc = std::f32::consts::TAU * radius / slots as f32;
            if arc > 2.0 && (slot.fract() - 0.5).abs() > 0.39 {
                continue;
            }
            let index = slot.floor() as usize;
            let color = ink(if c.right() { index } else { slots - 1 - index }, depth);
            let gap = if mode == PaintMode::Pixel {
                1.0
            } else {
                look::DitherTune::DEFAULT.gap
            };
            if mode == PaintMode::DotMatrix {
                out.push(look::Figure::Dot {
                    x: c.x + pitch / 2.0,
                    y: y + pitch / 2.0,
                    r: look::DOT_RADIUS,
                    color,
                });
            } else {
                out.push(look::Figure::Rect {
                    x: c.x + gap / 2.0,
                    y: y + gap / 2.0,
                    w: pitch - gap,
                    h: pitch - gap,
                    color,
                    radius: 0.0,
                });
            }
        }
    }
    out
}

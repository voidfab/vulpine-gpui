//! Box-drawing lines (light, heavy and double: `─ │ ┌ ┼ ━ ┃ ┏ ╋ ═ ║ ╔ ...`) drawn as rectangles on whole device pixels
//! instead of the font's glyphs, the way terminal emulators draw their own box glyphs, so a Term or ASCII frame's lines
//! run from cell to cell with no seam and no overlap at any scale. The technique follows kuai's built-in box drawing
//! (GPL-3: re-derived from the idea, no code taken).
//!
//! - A glyph is four arms (up, right, down and left), each none, light, heavy or double ([`box_arms`]).
//! - A cell's edges are its px box's edges rounded to device pixels, so two cells side by side share one device column:
//!   an arm runs to its cell's edge and the next cell's arm starts on it.
//! - A light stroke is one device pixel per point of scale (1 at 1x, 2 at 2x), heavy twice that, a double two light
//!   strokes a light stroke apart. Strokes are centered in the cell the same way in every cell of one size, so a column
//!   of cells keeps its line straight.
//! - The rectangles never overlap, so a translucent color paints every pixel of a line once.
//! - [`box_lines`] answers them as square-cornered [`Figure::Rect`]s in px, which [`paint`](super::paint) locks to the
//!   device pixels; `None` for a character not drawn here (the font draws it).

use gpui::Rgba;

use super::Figure;

/// How one arm of a box glyph is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxStroke {
    None,
    Light,
    Heavy,
    Double,
}

/// A box glyph's four arms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoxArms {
    pub up: BoxStroke,
    pub right: BoxStroke,
    pub down: BoxStroke,
    pub left: BoxStroke,
}

/// The arms of `ch`: the light, heavy and double lines and corners, and the light and heavy tees and crosses. Mixed
/// weights and double tees are left to the font.
pub fn box_arms(ch: char) -> Option<BoxArms> {
    use BoxStroke::{Double as D, Heavy as H, Light as L, None as O};
    let (up, right, down, left) = match ch {
        '─' => (O, L, O, L),
        '│' => (L, O, L, O),
        '┌' => (O, L, L, O),
        '┐' => (O, O, L, L),
        '└' => (L, L, O, O),
        '┘' => (L, O, O, L),
        '├' => (L, L, L, O),
        '┤' => (L, O, L, L),
        '┬' => (O, L, L, L),
        '┴' => (L, L, O, L),
        '┼' => (L, L, L, L),
        '━' => (O, H, O, H),
        '┃' => (H, O, H, O),
        '┏' => (O, H, H, O),
        '┓' => (O, O, H, H),
        '┗' => (H, H, O, O),
        '┛' => (H, O, O, H),
        '┣' => (H, H, H, O),
        '┫' => (H, O, H, H),
        '┳' => (O, H, H, H),
        '┻' => (H, H, O, H),
        '╋' => (H, H, H, H),
        '═' => (O, D, O, D),
        '║' => (D, O, D, O),
        '╔' => (O, D, D, O),
        '╗' => (O, O, D, D),
        '╚' => (D, D, O, O),
        '╝' => (D, O, O, D),
        _ => return None,
    };
    Some(BoxArms {
        up,
        right,
        down,
        left,
    })
}

/// A light stroke's thickness in device pixels at `scale`: one per point, at least one.
pub fn box_light_px(scale: f32) -> i32 {
    (scale.round() as i32).max(1)
}

/// A rectangle in device pixels: `[x0, x1) x [y0, y1)`.
pub type DevicePxRect = (i32, i32, i32, i32);

/// The device-pixel rectangles of `ch` in the px box `(x, y, w, h)` at `scale`; `None` for a character not drawn here.
pub fn box_rects(
    ch: char,
    (x, y, w, h): (f32, f32, f32, f32),
    scale: f32,
) -> Option<Vec<DevicePxRect>> {
    let arms = box_arms(ch)?;
    let snap = |v: f32| (v * scale).round() as i32;
    let cell = (snap(x), snap(x + w), snap(y), snap(y + h));
    let l = box_light_px(scale);
    let mut out = Vec::new();
    if arms.up == BoxStroke::Double
        || arms.down == BoxStroke::Double
        || arms.left == BoxStroke::Double
        || arms.right == BoxStroke::Double
    {
        double(arms, cell, l, &mut out);
    } else {
        single(arms, cell, l, &mut out);
    }
    out.retain(|(x0, x1, y0, y1)| x0 < x1 && y0 < y1);
    Some(out)
}

/// A stroke's band in device pixels: its strokes and the gaps between them.
fn band(stroke: BoxStroke, l: i32) -> i32 {
    match stroke {
        BoxStroke::None => 0,
        BoxStroke::Light => l,
        BoxStroke::Heavy => 2 * l,
        BoxStroke::Double => 3 * l,
    }
}

/// Where a band `width` device pixels wide starts when centered in `[lo, hi)`.
fn centred(lo: i32, hi: i32, width: i32) -> i32 {
    lo + (hi - lo - width).max(0) / 2
}

/// A light or heavy glyph: the vertical stroke is whole, the horizontal arms stop at it, so the crossing is painted
/// once and a corner has no notch.
fn single(a: BoxArms, (x0, x1, y0, y1): DevicePxRect, l: i32, out: &mut Vec<DevicePxRect>) {
    let vw = band(a.up, l).max(band(a.down, l));
    let hw = band(a.left, l).max(band(a.right, l));
    let vx = centred(x0, x1, vw.max(l));
    let hy = centred(y0, y1, hw.max(l));
    if vw > 0 {
        let top = if a.up != BoxStroke::None { y0 } else { hy };
        let bottom = if a.down != BoxStroke::None {
            y1
        } else {
            hy + hw
        };
        out.push((vx, vx + vw, top, bottom));
    }
    if hw > 0 {
        let (gap_from, gap_to) = if vw > 0 { (vx, vx + vw) } else { (vx, vx) };
        match (a.left != BoxStroke::None, a.right != BoxStroke::None) {
            (true, true) if gap_from == gap_to => out.push((x0, x1, hy, hy + hw)),
            (left, right) => {
                if left {
                    out.push((x0, gap_from, hy, hy + hw));
                }
                if right {
                    out.push((gap_to, x1, hy, hy + hw));
                }
            }
        }
    }
}

/// A double glyph: two light strokes per arm. A straight double runs both strokes the cell's length; a corner turns
/// its outer stroke round the outside and its inner stroke round the inside.
fn double(a: BoxArms, (x0, x1, y0, y1): DevicePxRect, l: i32, out: &mut Vec<DevicePxRect>) {
    let vx = centred(x0, x1, 3 * l);
    let hy = centred(y0, y1, 3 * l);
    let vertical = [vx, vx + 2 * l];
    let horizontal = [hy, hy + 2 * l];
    let has = |s: BoxStroke| s != BoxStroke::None;
    match (has(a.up), has(a.right), has(a.down), has(a.left)) {
        (true, false, true, false) => {
            for x in vertical {
                out.push((x, x + l, y0, y1));
            }
        }
        (false, true, false, true) => {
            for y in horizontal {
                out.push((x0, x1, y, y + l));
            }
        }
        (up, right, _, _) => {
            // The outer stroke of each arm is the one away from the corner's open side.
            let down = !up;
            let left = !right;
            let outer_x = if right { vertical[0] } else { vertical[1] };
            let inner_x = if right { vertical[1] } else { vertical[0] };
            let outer_y = if down { horizontal[0] } else { horizontal[1] };
            let inner_y = if down { horizontal[1] } else { horizontal[0] };
            for (sx, sy) in [(outer_x, outer_y), (inner_x, inner_y)] {
                // The horizontal stroke owns the turn's pixel; the vertical one stops beside it.
                if left {
                    out.push((x0, sx + l, sy, sy + l));
                } else {
                    out.push((sx, x1, sy, sy + l));
                }
                if down {
                    out.push((sx, sx + l, sy + l, y1));
                } else {
                    out.push((sx, sx + l, y0, sy));
                }
            }
        }
    }
}

/// `ch` in the px box `(x, y, w, h)` at `scale` as square-cornered rectangles in `color`, in px, every edge on a
/// device pixel; `None` for a character not drawn here.
pub fn box_lines(
    ch: char,
    cell: (f32, f32, f32, f32),
    scale: f32,
    color: Rgba,
) -> Option<Vec<Figure>> {
    let scale = scale.max(1.0);
    let rects = box_rects(ch, cell, scale)?;
    Some(
        rects
            .into_iter()
            .map(|(x0, x1, y0, y1)| Figure::Rect {
                x: x0 as f32 / scale,
                y: y0 as f32 / scale,
                w: (x1 - x0) as f32 / scale,
                h: (y1 - y0) as f32 / scale,
                color,
                radius: 0.0,
            })
            .collect(),
    )
}

#[cfg(test)]
#[path = "box_lines_tests.rs"]
mod tests;

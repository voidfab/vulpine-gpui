//! The CPU twin of the generating card's drawing: a [`Mosaic`] rasterized into RGBA bytes exactly as [`super::view`]
//! paints it (the same device-pixel edges, the same two colours a cell, the same blend), so the tests can read a
//! frame's pixels without a window and stills can be made without a GPU.

use super::frame::{Cell, Mosaic};
use super::Rgb;

/// A picture to compose with: RGBA bytes, four a pixel, row 0 at the top.
#[derive(Clone, Copy, Debug)]
pub struct Picture<'a> {
    pub rgba: &'a [u8],
    pub width: usize,
    pub height: usize,
}

impl Picture<'_> {
    /// The picture's pixel under device pixel (`x`, `y`) of a `w` by `h` canvas it fills (nearest; one to one when
    /// the sizes match).
    fn at(&self, x: usize, y: usize, w: usize, h: usize) -> [u8; 4] {
        if self.width == 0 || self.height == 0 {
            return [0, 0, 0, 0];
        }
        let px = (x * self.width / w.max(1)).min(self.width - 1);
        let py = (y * self.height / h.max(1)).min(self.height - 1);
        let i = (py * self.width + px) * 4;
        match self.rgba.get(i..i + 4) {
            Some(p) => [p[0], p[1], p[2], p[3]],
            None => [0, 0, 0, 0],
        }
    }
}

/// The device-pixel rectangles of a cell: the whole cell and its square, `[x0, x1) x [y0, y1)`. Both the view and the
/// twin take their rectangles from here.
pub fn cell_rects(cell: &Cell, xs: (f32, f32), ys: (f32, f32), scale: f32) -> ([i64; 4], [i64; 4]) {
    let d = |v: f32| (v * scale).round() as i64;
    let whole = [d(xs.0), d(ys.0), d(xs.1), d(ys.1)];
    let (w, h) = (xs.1 - xs.0, ys.1 - ys.0);
    let inner = [
        d(xs.0 + cell.inset * w),
        d(ys.0 + cell.inset * h),
        d(xs.1 - cell.inset * w),
        d(ys.1 - cell.inset * h),
    ];
    (whole, inner)
}

fn put(out: &mut [u8], w: usize, x: usize, y: usize, c: [u8; 4]) {
    let i = (y * w + x) * 4;
    out[i..i + 4].copy_from_slice(&c);
}

fn rgba(c: Rgb) -> [u8; 4] {
    let [r, g, b] = c.to_u8();
    [r, g, b, 255]
}

/// `frame` at `scale` device pixels a point, over `picture` (which fills the card): (width, height, RGBA bytes). A
/// [`Mosaic::whole`] frame is the picture's pixels themselves (the ground when there is none).
pub fn compose(
    frame: &Mosaic,
    picture: Option<Picture<'_>>,
    scale: f32,
) -> (usize, usize, Vec<u8>) {
    let w = (frame.size.0 * scale).round().max(0.0) as usize;
    let h = (frame.size.1 * scale).round().max(0.0) as usize;
    let mut out = vec![0u8; w * h * 4];
    let ground = rgba(frame.ground);
    if frame.whole {
        for y in 0..h {
            for x in 0..w {
                let c = picture.map_or(ground, |p| p.at(x, y, w, h));
                put(&mut out, w, x, y, c);
            }
        }
        return (w, h, out);
    }
    for y in 0..h {
        for x in 0..w {
            put(&mut out, w, x, y, ground);
        }
    }
    let (xe, ye) = frame.edges(scale);
    for row in 0..frame.rows {
        for col in 0..frame.cols {
            let Some(cell) = frame.cell(col, row) else {
                continue;
            };
            let (whole, inner) =
                cell_rects(cell, (xe[col], xe[col + 1]), (ye[row], ye[row + 1]), scale);
            let clampx = |v: i64| v.clamp(0, w as i64) as usize;
            let clampy = |v: i64| v.clamp(0, h as i64) as usize;
            for y in clampy(whole[1])..clampy(whole[3]) {
                for x in clampx(whole[0])..clampx(whole[2]) {
                    let inside = (x as i64) >= inner[0]
                        && (x as i64) < inner[2]
                        && (y as i64) >= inner[1]
                        && (y as i64) < inner[3];
                    let mosaic = if inside { cell.inner } else { cell.gap };
                    let c = if cell.shown <= 0.0 {
                        mosaic
                    } else {
                        let under = picture.map_or(cell.block_color, |p| {
                            let [r, g, b, _] = p.at(x, y, w, h);
                            Rgb::from_u8([r, g, b])
                        });
                        let layer = under.mix(cell.block_color, cell.block);
                        mosaic.mix(layer, cell.shown)
                    };
                    put(&mut out, w, x, y, rgba(c));
                }
            }
        }
    }
    (w, h, out)
}

//! A still diff that holds shapes exactly and lets text breathe: every pixel outside the text boxes must
//! be equal, and inside them at most [`MAX_TEXT_DIFF_RATIO`] of the pixels may differ. Font rasterization moves a few
//! glyph edge pixels between Macs and OS versions; with this rule that noise no longer fails a look's still, while a
//! shape that moves by one pixel still does.
//!
//! The method and its two numbers (exact outside the text boxes, at most 0.5 % inside them, the boxes grown by one
//! device pixel) follow codex-gpui's parity checker (<https://github.com/i098/codex-gpui>). No code is taken from it.

use image::{Rgba, RgbaImage};

use super::GateResult;

/// The share of the text boxes' pixels that may differ (0.5 %).
pub const MAX_TEXT_DIFF_RATIO: f64 = 0.005;
/// How far each text box grows on every side before it masks, in device pixels (a glyph's antialiasing reaches one
/// pixel past its box).
pub const TEXT_INFLATE_PX: u32 = 1;
/// The diff image's ink: a text box's outline.
pub const OUTLINE: Rgba<u8> = Rgba([0, 200, 220, 255]);
/// A moved pixel inside a text box (the rule allows a few).
pub const INSIDE: Rgba<u8> = Rgba([255, 176, 0, 255]);
/// A moved pixel outside every text box (the rule allows none).
pub const OUTSIDE: Rgba<u8> = Rgba([255, 0, 64, 255]);

/// A text box in device pixels: its top left corner, its width and its height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextBox {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Which pixels of a `width` x `height` still are text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextMask {
    width: u32,
    height: u32,
    text: Vec<bool>,
}

impl TextMask {
    /// The mask of `rects`, each grown by [`TEXT_INFLATE_PX`] and cut at the still's edge.
    pub fn from_rects(width: u32, height: u32, rects: &[TextBox]) -> TextMask {
        let mut text = vec![false; (width as usize) * (height as usize)];
        for r in rects {
            let x0 = r.x.saturating_sub(TEXT_INFLATE_PX);
            let y0 = r.y.saturating_sub(TEXT_INFLATE_PX);
            let x1 =
                r.x.saturating_add(r.w)
                    .saturating_add(TEXT_INFLATE_PX)
                    .min(width);
            let y1 =
                r.y.saturating_add(r.h)
                    .saturating_add(TEXT_INFLATE_PX)
                    .min(height);
            for y in y0..y1 {
                let row = (y as usize) * (width as usize);
                for x in x0..x1 {
                    text[row + x as usize] = true;
                }
            }
        }
        TextMask {
            width,
            height,
            text,
        }
    }

    /// Whether the pixel at (`x`, `y`) is text (false off the still).
    pub fn contains(&self, x: u32, y: u32) -> bool {
        x < self.width
            && y < self.height
            && self.text[(y as usize) * (self.width as usize) + x as usize]
    }

    /// How many pixels are text.
    pub fn text_pixels(&self) -> usize {
        self.text.iter().filter(|t| **t).count()
    }

    /// The still's size the mask was made for.
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

/// How two stills differ under a [`TextMask`].
#[derive(Clone, Debug, PartialEq)]
pub struct Masked {
    /// Pixels outside the text boxes with any channel moved: the rule wants none.
    pub diff_px_outside: usize,
    /// Pixels inside the text boxes with any channel moved.
    pub diff_px_inside: usize,
    /// Pixels inside the text boxes.
    pub text_px: usize,
    /// `diff_px_inside` over `text_px` (0 when there is no text).
    pub text_diff_ratio: f64,
}

impl Masked {
    /// Whether the rule admits this difference: nothing outside the text, at most [`MAX_TEXT_DIFF_RATIO`] inside.
    pub fn passes(&self) -> bool {
        self.diff_px_outside == 0 && self.text_diff_ratio <= MAX_TEXT_DIFF_RATIO
    }
}

/// Compares `got` with `reference` under `mask`; stills of another size than each other or the mask are a failure.
pub fn compare(reference: &RgbaImage, got: &RgbaImage, mask: &TextMask) -> GateResult<Masked> {
    if got.dimensions() != reference.dimensions() {
        return Err(format!(
            "size {}x{} where the reference is {}x{}",
            got.width(),
            got.height(),
            reference.width(),
            reference.height()
        ));
    }
    if mask.dimensions() != reference.dimensions() {
        let (w, h) = mask.dimensions();
        return Err(format!(
            "a text mask for a {w}x{h} still over a {}x{} one",
            reference.width(),
            reference.height()
        ));
    }
    let (mut outside, mut inside) = (0usize, 0usize);
    for (x, y, r) in reference.enumerate_pixels() {
        if got.get_pixel(x, y) == r {
            continue;
        }
        if mask.contains(x, y) {
            inside += 1;
        } else {
            outside += 1;
        }
    }
    let text_px = mask.text_pixels();
    Ok(Masked {
        diff_px_outside: outside,
        diff_px_inside: inside,
        text_px,
        text_diff_ratio: if text_px == 0 {
            0.0
        } else {
            inside as f64 / text_px as f64
        },
    })
}

/// Whether the pixel at (`x`, `y`) lies on the edge of the mask's text: text with a non-text (or off-still)
/// neighbor.
fn on_outline(mask: &TextMask, x: u32, y: u32) -> bool {
    mask.contains(x, y)
        && (x == 0
            || y == 0
            || !mask.contains(x - 1, y)
            || !mask.contains(x + 1, y)
            || !mask.contains(x, y - 1)
            || !mask.contains(x, y + 1))
}

/// What a reviewer opens: the reference dimmed, each text box outlined in cyan, a differing pixel inside one in amber
/// and a differing pixel outside every one in red.
pub fn diff_image(reference: &RgbaImage, got: &RgbaImage, mask: &TextMask) -> RgbaImage {
    let mut out = RgbaImage::new(reference.width(), reference.height());
    for (x, y, r) in reference.enumerate_pixels() {
        let moved = got.get_pixel_checked(x, y) != Some(r);
        let ink = match (moved, mask.contains(x, y)) {
            (true, true) => INSIDE,
            (true, false) => OUTSIDE,
            (false, _) if on_outline(mask, x, y) => OUTLINE,
            (false, _) => Rgba([r.0[0] / 4, r.0[1] / 4, r.0[2] / 4, 255]),
        };
        out.put_pixel(x, y, ink);
    }
    out
}

#[cfg(test)]
#[path = "masked_diff_tests.rs"]
mod tests;

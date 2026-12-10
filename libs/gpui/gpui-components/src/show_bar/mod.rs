//! The show bar's checks: named properties over drawn frames, pixels in and findings out.
//!
//! Every check here is pure: an RGBA picture (8-bit, row-major, not premultiplied) or a series of them goes in, and a
//! property answers `Ok(())` or `Err(why)` in words a receipt can print. Nothing here knows GPUI, a window, the gateway
//! or any vulpine type, so the module can leave with the kit's visuals as a library. The property names follow
//! bombadil's `always` properties (the harness's explore tier), so a web spec and a native row read the same words.
//!
//! - [`framing`]: where the drawn subject sits in its view (`modelCentred`, `modelFillsView`) and whether a look was
//!   shown both off and on (`shaderOnOffShown`), plus labels' rectangles inside their frame (`textWithinFrame`);
//! - [`motion`]: the subject over a sampled window of frames (`movesWhenPlaying`, `noTeleport`, `staysInView`), after
//!   diorama's per-entity FROZEN / TELEPORT / OFFSCREEN verdicts (`templates/qa/frames.mjs`, MIT);
//! - [`perceptual`]. It proves a look's on/off pair really differs, and it lets a baseline gate tell a subpixel edge
//!   shift from a change.

pub mod framing;
pub mod motion;
pub mod perceptual;

/// A rectangle in picture pixels (a mask, a label's box, a frame).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl PixelRect {
    /// Whether the pixel at (`x`, `y`) lies inside.
    #[must_use]
    pub fn contains_pixel(&self, x: u32, y: u32) -> bool {
        x >= self.x && y >= self.y && x - self.x < self.w && y - self.y < self.h
    }

    /// One past the last column (saturating).
    #[must_use]
    pub fn right(&self) -> u32 {
        self.x.saturating_add(self.w)
    }

    /// One past the last row (saturating).
    #[must_use]
    pub fn bottom(&self) -> u32 {
        self.y.saturating_add(self.h)
    }
}

/// An RGBA picture borrowed for a check: `rgba` holds `width * height * 4` bytes, top row first.
#[derive(Clone, Copy, Debug)]
pub struct Picture<'a> {
    pub rgba: &'a [u8],
    pub width: u32,
    pub height: u32,
}

impl<'a> Picture<'a> {
    /// A picture over `rgba`, `width` × `height`.
    #[must_use]
    pub fn new(rgba: &'a [u8], width: u32, height: u32) -> Self {
        Picture {
            rgba,
            width,
            height,
        }
    }

    /// The bytes a `width` × `height` RGBA picture holds.
    #[must_use]
    pub fn expected_len(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }

    /// The pixel's RGB at (`x`, `y`), or `None` outside the bytes held.
    #[must_use]
    pub fn rgb(&self, x: u32, y: u32) -> Option<[u8; 3]> {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.rgba.get(i..i + 3).map(|p| [p[0], p[1], p[2]])
    }
}

/// A property's answer on one state: `Err` is the violation, worded.
pub type Finding = Result<(), String>;

/// A share (0..1) as a percentage at one decimal, the HUD's `%` format.
#[must_use]
pub fn pct(share: f32) -> String {
    format!("{:.1} %", share * 100.0)
}

//! Continuous corners, a card's corner as a superellipse (Apple's continuous corner) rather than a circular arc. The
//! curve starts with no curvature and spreads along more of each side, so a card's edge runs into its corner without
//! the kink a circular arc leaves where it meets the straight side.
//!
//! The curve is the renderer's: gpui-fast's corner smoothing (`Styled::superellipse`,
//! `Window::paint_quad_with_smoothing`, on the voidfab/gpui-fast `squircle` branch, after Plays; the fork's NOTICE
//! credits it), drawn by the Metal renderer in the quad and image shaders. This module is its face:
//! [`Continuous::continuous`] for an element, [`paint_continuous_quad`] for a quad painted directly, [`SMOOTHING`] for
//! how far. No vulpine type, token or color lives here, and it builds on every target the kit does (the browser too).
//!
//! Without the `continuous-corners` feature (the published gpui-fast, or any pin without the branch) the face is
//! `.rounded` and `paint_quad`, drawn exactly as before, so a window can wear it on any pin and the curve arrives with
//! the feature. Where the curve is drawn and where it is not:
//!
//! - A radius as large as the element allows (a pill, a circle) stays circular.
//! - A dashed border stays circular (the dash layout walks a circular corner).
//! - The wgpu and DirectX renderers (Linux, Windows, the browser) draw the circular corner.
//! - The element's drop and inset shadows, its backdrop blur and an `overflow_hidden` clip stay circular. At
//!   [`SMOOTHING`] the superellipse leaves the circle by under a pixel near the 45 degree point of a 24 px radius
//!   (fuller there, slimmer where it meets the sides), so a frosted or clipping card shows the circular edge under its
//!   continuous fill only at large radii. Keep such cards on `.rounded` until those carry the smoothing.

use gpui::{AbsoluteLength, PaintQuad, Styled, Window};

/// How far a continuous corner is a superellipse: exponent 4 over 1.6 times the radius, close to Apple's.
pub const SMOOTHING: f32 = 0.6;

/// Whether this build draws continuous corners (the `continuous-corners` feature, on the fork's `squircle` branch).
pub const SUPPORTED: bool = cfg!(feature = "continuous-corners");

#[cfg(feature = "continuous-corners")]
const _: () = assert!(SMOOTHING == gpui::SUPERELLIPSE_SMOOTHING);

/// An element that can wear continuous corners.
pub trait Continuous: Styled + Sized {
    /// Rounds every corner by `radius` as a superellipse ([`SMOOTHING`]); `.rounded(radius)` without the
    /// `continuous-corners` feature.
    fn continuous(self, radius: impl Into<AbsoluteLength>) -> Self {
        let radius: AbsoluteLength = radius.into();
        #[cfg(feature = "continuous-corners")]
        {
            self.superellipse(radius)
        }
        #[cfg(not(feature = "continuous-corners"))]
        {
            self.rounded(radius)
        }
    }
}

impl<T: Styled> Continuous for T {}

/// Paints `quad` with its rounded corners drawn as superellipses ([`SMOOTHING`]); `window.paint_quad(quad)` without
/// the `continuous-corners` feature.
pub fn paint_continuous_quad(window: &mut Window, quad: PaintQuad) {
    #[cfg(feature = "continuous-corners")]
    window.paint_quad_with_smoothing(quad, SMOOTHING);
    #[cfg(not(feature = "continuous-corners"))]
    window.paint_quad(quad);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{div, px};

    #[test]
    fn continuous_rounds_every_corner_by_the_radius() {
        let mut element = div().continuous(px(12.));
        let corners = element.style().corner_radii.clone();
        for corner in [
            corners.top_left,
            corners.top_right,
            corners.bottom_right,
            corners.bottom_left,
        ] {
            assert_eq!(corner, Some(px(12.).into()));
        }
    }

    #[test]
    fn continuous_smooths_only_with_the_feature() {
        let mut element = div().continuous(px(12.));
        #[cfg(feature = "continuous-corners")]
        assert_eq!(element.style().corner_smoothing, Some(SMOOTHING));
        #[cfg(not(feature = "continuous-corners"))]
        {
            let rounded = div().rounded(px(12.)).style().clone();
            assert_eq!(element.style().corner_radii, rounded.corner_radii);
        }
        assert_eq!(SUPPORTED, cfg!(feature = "continuous-corners"));
    }
}

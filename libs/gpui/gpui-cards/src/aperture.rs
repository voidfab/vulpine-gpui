//! An aperture: a share (0 to 100) drawn as an iris of blades opened that far, inside a stop ring of ticks. Still: it
//! paints once and asks for no frame. Plain numbers and the host's colors in, a canvas out; no card format and no host
//! type. For instance, how much of what a link passed on was a real change.
//!
//! Geometry, for a square of side `side` whose top-left corner is the canvas's origin: the center is the square's;
//! the housing (a regular polygon of [`APERTURE_BLADES`] corners) sits [`RING_INSET`] inside the square's half; the
//! stop ring's 60 ticks stand just outside the housing, a longer one every thirty degrees; each blade runs from a
//! housing corner to the opening's corner a step round, as an iris's blades do; the opening is turned half a blade
//! against the housing and is never shut and never past the housing ([`opening`]); a dot marks the center.

use crate::gpui::{
    canvas, fill, point, px, size, App, Bounds, IntoElement, PathBuilder, Pixels, Rgba, Styled,
    Window,
};

/// The blades of the iris (and the corners of its housing and opening).
pub const APERTURE_BLADES: usize = 8;
/// How far inside the square's half the housing sits, points: room for the stop ring.
pub const RING_INSET: f32 = 14.0;
/// The ticks round the stop ring (one every six degrees).
const TICKS: usize = 60;
/// The center dot's diameter, points.
const CENTRE: f32 = 10.0;

/// The colors an aperture is drawn in: the host's, so it follows the host's look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ApertureInk {
    /// The stop ring's short ticks.
    pub tick: Rgba,
    /// The stop ring's long ticks (every thirty degrees).
    pub major_tick: Rgba,
    /// The housing's outline.
    pub housing: Rgba,
    /// The blades.
    pub blade: Rgba,
    /// The opening's outline and the center dot.
    pub opening: Rgba,
}

/// The `i`-th of `n` corners of a regular polygon of radius `r`, turned by `turn` radians, from the center (the first
/// corner straight up).
pub fn corner(i: usize, n: usize, r: f32, turn: f32) -> (f32, f32) {
    let a = std::f32::consts::TAU * i as f32 / n as f32 + turn - std::f32::consts::FRAC_PI_2;
    (a.cos() * r, a.sin() * r)
}

/// The opening's radius for a share (0 to 100, more is read as 100) of an iris whose housing has radius `outer`: never
/// shut (an eighth of the housing at 0), never past the housing (four fifths of it at 100).
pub fn opening(share: u64, outer: f32) -> f32 {
    outer * (0.12 + 0.68 * share.min(100) as f32 / 100.0)
}

/// The housing's radius in a square of side `side`.
pub fn housing(side: f32) -> f32 {
    side / 2.0 - RING_INSET
}

/// A stroked polyline through `pts`, offset by the center `c`.
fn stroke(window: &mut Window, c: (f32, f32), pts: &[(f32, f32)], w: f32, tone: Rgba) {
    let mut b = PathBuilder::stroke(px(w));
    for (i, &(x, y)) in pts.iter().enumerate() {
        let p = point(px(c.0 + x), px(c.1 + y));
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
    if let Ok(path) = b.build() {
        window.paint_path(path, tone);
    }
}

/// The aperture opened to `share` (0 to 100) in a square of side `side` at the canvas's origin, as a canvas that fills
/// its parent (give the parent the square's size, and the accessible name a reader should hear).
pub fn aperture(share: u64, side: f32, ink: ApertureInk) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let o = bounds.origin;
            let c = (f32::from(o.x) + side / 2.0, f32::from(o.y) + side / 2.0);
            let outer = housing(side);
            for i in 0..TICKS {
                let long = i % 5 == 0;
                let a = corner(i, TICKS, outer + 4.0, 0.0);
                let b = corner(i, TICKS, outer + if long { 12.0 } else { 8.0 }, 0.0);
                stroke(
                    window,
                    c,
                    &[a, b],
                    1.0,
                    if long { ink.major_tick } else { ink.tick },
                );
            }
            let r = opening(share, outer);
            let ring: Vec<_> = (0..=APERTURE_BLADES)
                .map(|i| corner(i % APERTURE_BLADES, APERTURE_BLADES, outer, 0.0))
                .collect();
            let turn = std::f32::consts::TAU / APERTURE_BLADES as f32 * 0.5;
            let open: Vec<_> = (0..=APERTURE_BLADES)
                .map(|i| corner(i % APERTURE_BLADES, APERTURE_BLADES, r, turn))
                .collect();
            stroke(window, c, &ring, 1.5, ink.housing);
            for i in 0..APERTURE_BLADES {
                stroke(
                    window,
                    c,
                    &[ring[i], open[(i + 1) % APERTURE_BLADES]],
                    1.0,
                    ink.blade,
                );
            }
            stroke(window, c, &open, 2.5, ink.opening);
            window.paint_quad(
                fill(
                    Bounds::new(
                        point(px(c.0 - CENTRE / 2.0), px(c.1 - CENTRE / 2.0)),
                        size(px(CENTRE), px(CENTRE)),
                    ),
                    ink.opening,
                )
                .corner_radii(px(CENTRE / 2.0)),
            );
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_opening_grows_with_the_share_and_never_shuts_or_spills() {
        assert!(opening(0, 100.0) > 0.0, "shut at 0");
        assert!(opening(50, 100.0) < opening(80, 100.0));
        assert!(opening(100, 100.0) < 100.0, "past the housing at 100");
        assert_eq!(
            opening(250, 100.0),
            opening(100, 100.0),
            "more than all is all"
        );
        assert!((opening(0, 100.0) - 12.0).abs() < 1e-4);
        assert!((opening(100, 100.0) - 80.0).abs() < 1e-4);
    }

    #[test]
    fn the_housing_leaves_room_for_the_ring_and_the_first_corner_is_up() {
        assert_eq!(housing(220.0), 96.0);
        let (x, y) = corner(0, APERTURE_BLADES, 10.0, 0.0);
        assert!(x.abs() < 1e-5 && (y + 10.0).abs() < 1e-5, "({x}, {y})");
        let (x, y) = corner(2, APERTURE_BLADES, 10.0, 0.0);
        assert!(
            (x - 10.0).abs() < 1e-5 && y.abs() < 1e-5,
            "a quarter round is to the right: ({x}, {y})"
        );
    }
}

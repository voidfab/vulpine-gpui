//! A radar: parts measured against a target, drawn still. Each part is a numbered spoke, the target is a ring, and the
//! parts' points make one filled shape; a point outside the ring is past its target and is marked (a larger diamond in
//! the `over` ink, its number in the same ink). Still: it paints once and asks for no frame. Plain numbers and the
//! host's colors in, an element out; no card format and no host type. For instance, each spoke a part
//! of a reply against its time budget.
//!
//! Geometry, for a square of side `side`: the center is the square's; the outer ring sits [`RADAR_RIM`] inside the
//! square's half (room for the numbers); a part's ratio (its measure over its target, 1 on target) is drawn
//! [`reach_share`] of the way out, capped at `reach` (a ratio of `reach` or more sits on the outer ring), so the target
//! ring is `1 / reach` of the outer one; spoke 0 points straight up and the rest go clockwise ([`spoke`]); each number
//! sits in a 16 pt box centered 9 pt inside the square's half on its spoke.

use std::f32::consts::{FRAC_PI_2, TAU};

use crate::gpui::{
    canvas, div, point, px, App, Bounds, IntoElement, ParentElement, PathBuilder, Pixels, Point,
    Rgba, Styled, Window,
};

/// How far inside the square's half the outer ring sits, points: room for the spokes' numbers.
pub const RADAR_RIM: f32 = 22.0;
/// How far inside the square's half a spoke's number is centered, points.
const NUMBER_INSET: f32 = 9.0;
/// A number's box, points.
const NUMBER_BOX: f32 = 16.0;
/// A spoke whose part is not measured yet is drawn in the frame's ink at this alpha.
const UNMEASURED: f32 = 0.4;
/// The shape's fill: the shape's ink at this alpha.
const FILL: f32 = 0.22;

/// The colors a radar is drawn in: the host's, so it follows the host's look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadarInk {
    /// The outer ring and the spokes.
    pub frame: Rgba,
    /// The target ring.
    pub target: Rgba,
    /// The shape's edge, its fill (at a fifth or so) and the points on target.
    pub shape: Rgba,
    /// A point past its target and its number.
    pub over: Rgba,
    /// The other numbers.
    pub number: Rgba,
}

/// One part of the radar: its measure over its target (1 on target), whether it has been measured at all, and whether
/// it is past its target (the host decides: a part may be past its target on a measure the ratio does not show).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadarSpoke {
    pub ratio: f32,
    pub measured: bool,
    pub over: bool,
}

/// Where spoke `i` of `n` points at radius `r`, from the center: the first straight up, going clockwise.
pub fn spoke(i: usize, n: usize, r: f32) -> (f32, f32) {
    let a = i as f32 * TAU / n.max(1) as f32 - FRAC_PI_2;
    (r * a.cos(), r * a.sin())
}

/// How far out a part's point sits, 0 at the center and 1 on the outer ring, for a `ratio` on a radar whose outer ring
/// is `reach` times the target. A ratio that is no number is not measured: the center.
pub fn reach_share(ratio: f32, reach: f32) -> f32 {
    if ratio.is_nan() || reach.is_nan() || reach <= 0.0 {
        return 0.0;
    }
    ratio.max(0.0).min(reach) / reach
}

/// The outer ring's radius in a square of side `side` (0 in one too small for the numbers' room).
pub fn outer(side: f32) -> f32 {
    (side / 2.0 - RADAR_RIM).max(0.0)
}

fn with(mut tone: Rgba, a: f32) -> Rgba {
    tone.a *= a;
    tone
}

/// A closed polygon through spoke ends at radius `r`, stroked `width` wide.
fn ring(
    window: &mut Window,
    at: &dyn Fn((f32, f32)) -> Point<Pixels>,
    n: usize,
    r: f32,
    width: f32,
    tone: Rgba,
) {
    let mut b = PathBuilder::stroke(px(width));
    for i in 0..=n {
        let p = at(spoke(i % n, n, r));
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

/// The radar of `spokes` in a square of side `side` whose outer ring is `reach` times the target, its numbers
/// `number_size` points tall, as an element that fills its parent (give the parent the square's size and the accessible
/// name a reader should hear). No spokes draw nothing.
pub fn radar(
    spokes: Vec<RadarSpoke>,
    side: f32,
    reach: f32,
    number_size: f32,
    ink: RadarInk,
) -> impl IntoElement {
    let n = spokes.len();
    let half = side / 2.0;
    let outer = outer(side);
    let numbers: Vec<bool> = spokes.iter().map(|s| s.over).collect();
    div()
        .relative()
        .size_full()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
                    if n == 0 {
                        return;
                    }
                    let c = (
                        f32::from(bounds.origin.x) + half,
                        f32::from(bounds.origin.y) + half,
                    );
                    let at =
                        |(x, y): (f32, f32)| -> Point<Pixels> { point(px(c.0 + x), px(c.1 + y)) };
                    ring(window, &at, n, outer, 1.0, ink.frame);
                    if reach > 0.0 {
                        ring(window, &at, n, outer / reach, 2.0, ink.target);
                    }
                    for (i, s) in spokes.iter().enumerate() {
                        let mut b = PathBuilder::stroke(px(1.0));
                        b.move_to(at((0.0, 0.0)));
                        b.line_to(at(spoke(i, n, outer)));
                        if let Ok(path) = b.build() {
                            window.paint_path(
                                path,
                                if s.measured {
                                    ink.frame
                                } else {
                                    with(ink.frame, UNMEASURED)
                                },
                            );
                        }
                    }
                    let shape: Vec<Point<Pixels>> = spokes
                        .iter()
                        .enumerate()
                        .map(|(i, s)| at(spoke(i, n, reach_share(s.ratio, reach) * outer)))
                        .collect();
                    let mut fill = PathBuilder::fill();
                    let mut edge = PathBuilder::stroke(px(2.0));
                    for (i, p) in shape.iter().enumerate() {
                        if i == 0 {
                            fill.move_to(*p);
                            edge.move_to(*p);
                        } else {
                            fill.line_to(*p);
                            edge.line_to(*p);
                        }
                    }
                    fill.close();
                    if let Some(first) = shape.first() {
                        edge.line_to(*first);
                    }
                    if let Ok(path) = fill.build() {
                        window.paint_path(path, with(ink.shape, FILL));
                    }
                    if let Ok(path) = edge.build() {
                        window.paint_path(path, ink.shape);
                    }
                    for (p, s) in shape.iter().zip(&spokes) {
                        let r = if s.over { 5.0 } else { 3.0 };
                        let mut dot = PathBuilder::fill();
                        dot.move_to(point(p.x - px(r), p.y));
                        dot.line_to(point(p.x, p.y - px(r)));
                        dot.line_to(point(p.x + px(r), p.y));
                        dot.line_to(point(p.x, p.y + px(r)));
                        dot.close();
                        if let Ok(path) = dot.build() {
                            window.paint_path(path, if s.over { ink.over } else { ink.shape });
                        }
                    }
                },
            )
            .size_full(),
        )
        .children(numbers.into_iter().enumerate().map(move |(i, over)| {
            let (x, y) = spoke(i, n, half - NUMBER_INSET);
            div()
                .absolute()
                .left(px(half + x - NUMBER_BOX / 2.0))
                .top(px(half + y - NUMBER_BOX / 2.0))
                .w(px(NUMBER_BOX))
                .h(px(NUMBER_BOX))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(number_size))
                .text_color(if over { ink.over } else { ink.number })
                .child((i + 1).to_string())
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_spoke_points_up_and_the_rest_go_clockwise() {
        let (x, y) = spoke(0, 4, 10.0);
        assert!(x.abs() < 1e-4 && (y + 10.0).abs() < 1e-4, "({x}, {y})");
        let (x, y) = spoke(1, 4, 10.0);
        assert!(
            (x - 10.0).abs() < 1e-4 && y.abs() < 1e-4,
            "right: ({x}, {y})"
        );
        let (x, y) = spoke(2, 4, 10.0);
        assert!(
            x.abs() < 1e-4 && (y - 10.0).abs() < 1e-4,
            "down: ({x}, {y})"
        );
        // No spokes is not a division by nothing.
        assert!(spoke(0, 0, 10.0).1.is_finite());
    }

    #[test]
    fn a_point_on_target_sits_on_the_target_ring_and_past_reach_on_the_outer_one() {
        assert_eq!(outer(240.0), 98.0);
        let reach = 1.5;
        assert!((reach_share(1.0, reach) * outer(240.0) - outer(240.0) / reach).abs() < 1e-4);
        assert_eq!(
            reach_share(4.0, reach),
            1.0,
            "past reach: on the outer ring"
        );
        assert_eq!(reach_share(reach, reach), 1.0);
        assert_eq!(reach_share(0.0, reach), 0.0, "not measured: the centre");
        assert!(reach_share(0.5, reach) < reach_share(0.9, reach));
    }

    #[test]
    fn an_unmeasured_spoke_and_the_fill_are_fainter_inks() {
        let tone = Rgba {
            r: 0.5,
            g: 0.5,
            b: 0.5,
            a: 0.8,
        };
        assert!((with(tone, UNMEASURED).a - 0.32).abs() < 1e-6);
        assert!((with(tone, FILL).a - 0.8 * 0.22).abs() < 1e-6);
        assert_eq!(with(tone, FILL).r, tone.r);
    }

    #[test]
    fn a_ratio_that_is_no_number_sits_in_the_center_not_past_the_target() {
        assert_eq!(reach_share(f32::NAN, 1.5), 0.0);
        assert_eq!(reach_share(-1.0, 1.5), 0.0);
        assert_eq!(reach_share(1.0, 0.0), 0.0);
        assert_eq!(reach_share(1.0, f32::NAN), 0.0);
        assert_eq!(outer(30.0), 0.0, "no room for a ring");
    }
}

//! A small line plot: lines over a box with fixed axes, guide lines and marked points, painted on a canvas.
//! Library-shaped: numbers and colors in, nothing about what they mean; the caller says the plot's name and what it
//! shows (the accessible node's name and value), and draws its own axis words beside it.
//!
//! - [`Plot`]: the axes' ranges, the [`Series`], the [`Guide`]s and the [`Mark`]s, and [`Plot::to_px`], the one
//!   mapping from data to the box (pure, so a test checks it without a window).
//! - [`plot`]: the element: `Role::Image` named by the caller, its value the caller's summary, the canvas inside.
//!
//! A point outside the axes' ranges is clamped to the box's edge, so a line never paints outside its box.

use gpui::{
    canvas, point, px, App, Bounds, ElementId, ParentElement, PathBuilder, Pixels, Point, Rgba,
    Role, Styled, Window,
};

use vulpine_gpui_components::a11y::{labeled, Name, Node};

// An append-only series with a min/max pyramid, decimated to a plot's width.
pub mod stream;

/// One line: its points in data units, in the order they are joined.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub points: Vec<(f32, f32)>,
    pub color: Rgba,
    /// The stroke's width, in px.
    pub width: f32,
}

/// A straight guide across the whole box at one data value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Guide {
    /// A vertical line at this x.
    X(f32, Rgba),
    /// A horizontal line at this y.
    Y(f32, Rgba),
}

/// A dot at one point, drawn over the lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub at: (f32, f32),
    pub color: Rgba,
    /// Its radius, in px.
    pub radius: f32,
}

/// What a plot draws.
#[derive(Clone, Debug, PartialEq)]
pub struct Plot {
    /// The x range shown, left to right.
    pub x: (f32, f32),
    /// The y range shown, bottom to top.
    pub y: (f32, f32),
    pub series: Vec<Series>,
    pub guides: Vec<Guide>,
    pub marks: Vec<Mark>,
}

impl Plot {
    /// Where the data point `at` falls in a `w` x `h` box (px from its top-left corner): x grows right, y grows up;
    /// a point outside the ranges sits on the edge it passed, and an empty range maps to the box's middle.
    pub fn to_px(&self, at: (f32, f32), w: f32, h: f32) -> (f32, f32) {
        Self::project(self.x, self.y, at, w, h)
    }

    pub(crate) fn project(
        x: (f32, f32),
        y: (f32, f32),
        at: (f32, f32),
        w: f32,
        h: f32,
    ) -> (f32, f32) {
        let share = |v: f32, (lo, hi): (f32, f32)| {
            let span = hi - lo;
            if !(span.is_finite() && span != 0.0 && v.is_finite()) {
                return 0.5;
            }
            ((v - lo) / span).clamp(0.0, 1.0)
        };
        (share(at.0, x) * w, (1.0 - share(at.1, y)) * h)
    }

    /// Paints the plot into `bounds`: guides, then lines, then marks.
    pub fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let (x0, y0) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let at = |p: (f32, f32)| -> Point<Pixels> {
            let (x, y) = self.to_px(p, w, h);
            point(px(x0 + x), px(y0 + y))
        };
        for guide in &self.guides {
            let (from, to, color) = match *guide {
                Guide::X(x, color) => (at((x, self.y.0)), at((x, self.y.1)), color),
                Guide::Y(y, color) => (at((self.x.0, y)), at((self.x.1, y)), color),
            };
            let mut builder = PathBuilder::stroke(px(1.0)).dash_array(&[px(3.0), px(3.0)]);
            builder.move_to(from);
            builder.line_to(to);
            if let Ok(path) = builder.build() {
                window.paint_path(path, color);
            }
        }
        for series in &self.series {
            let mut points = series.points.iter();
            let Some(first) = points.next() else {
                continue;
            };
            let mut builder = PathBuilder::stroke(px(series.width));
            builder.move_to(at(*first));
            for p in points {
                builder.line_to(at(*p));
            }
            if let Ok(path) = builder.build() {
                window.paint_path(path, series.color);
            }
        }
        for mark in &self.marks {
            let c = at(mark.at);
            let r = mark.radius.max(0.5);
            // A circle as four cubics (the usual 0.5523 handle).
            let k = 0.552_284_8 * r;
            let (cx, cy) = (f32::from(c.x), f32::from(c.y));
            let p = |x: f32, y: f32| point(px(x), px(y));
            let mut builder = PathBuilder::fill();
            builder.move_to(p(cx + r, cy));
            builder.cubic_bezier_to(p(cx, cy + r), p(cx + r, cy + k), p(cx + k, cy + r));
            builder.cubic_bezier_to(p(cx - r, cy), p(cx - k, cy + r), p(cx - r, cy + k));
            builder.cubic_bezier_to(p(cx, cy - r), p(cx - r, cy - k), p(cx - k, cy - r));
            builder.cubic_bezier_to(p(cx + r, cy), p(cx + k, cy - r), p(cx + r, cy - k));
            builder.close();
            if let Ok(path) = builder.build() {
                window.paint_path(path, mark.color);
            }
        }
    }
}

/// The plot as an element: `Role::Image` named `name`, its value `says` (what a screen reader hears: the plot's
/// point in words), the canvas filling it. Size it like any element.
pub fn plot(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    says: impl Into<String>,
    plot: Plot,
) -> Node {
    labeled(id, Role::Image, name).value(says.into()).child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window: &mut Window, _: &mut App| plot.paint(bounds, window),
        )
        .size_full(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::a11y::read_back;

    fn plot_of(x: (f32, f32), y: (f32, f32)) -> Plot {
        Plot {
            x,
            y,
            series: Vec::new(),
            guides: Vec::new(),
            marks: Vec::new(),
        }
    }

    #[test]
    fn data_maps_left_to_right_and_bottom_to_top() {
        let p = plot_of((0.0, 60.0), (0.0, 1500.0));
        assert_eq!(p.to_px((0.0, 0.0), 300.0, 100.0), (0.0, 100.0));
        assert_eq!(p.to_px((60.0, 1500.0), 300.0, 100.0), (300.0, 0.0));
        assert_eq!(p.to_px((30.0, 750.0), 300.0, 100.0), (150.0, 50.0));
    }

    #[test]
    fn points_outside_the_ranges_sit_on_the_edge_and_an_empty_range_in_the_middle() {
        let p = plot_of((0.0, 10.0), (0.0, 10.0));
        assert_eq!(p.to_px((-5.0, 20.0), 100.0, 100.0), (0.0, 0.0));
        assert_eq!(p.to_px((f32::NAN, 5.0), 100.0, 100.0), (50.0, 50.0));
        let flat = plot_of((3.0, 3.0), (0.0, 1.0));
        assert_eq!(flat.to_px((3.0, 1.0), 100.0, 100.0).0, 50.0);
    }

    #[test]
    fn the_plot_is_a_named_image_that_says_its_point() {
        let node = read_back(plot(
            "curve",
            "Operating curve",
            "3 lost, 756 dropped",
            plot_of((0.0, 1.0), (0.0, 1.0)),
        ))
        .expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (
                Role::Image,
                Some("Operating curve"),
                Some("3 lost, 756 dropped")
            )
        );
    }
}

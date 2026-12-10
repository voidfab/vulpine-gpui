//! Edges one device pixel wide.
//!
//! GPUI measures in points; a display at scale `s` draws a point as `s` device pixels, so a 1 pt edge is two device
//! pixels thick at 2x and one and a half at 150 %, where it cannot land on whole pixels at all. The finest line a
//! display can draw is one device pixel: `1 / s` points. This module gives that length for a window ([`for_window`],
//! from the window's own scale, so two windows on two displays each get their own) or for a scale ([`device_pixel`]),
//! puts it on chosen sides of any styled element ([`with_edges`]), and lays a lit top edge inside a raised element
//! ([`top_light`]). [`LIGHTING`] holds the numbers of the raised look a raised control wears;
//! a host's own design notes can be held equal to them.
//!
//! The width is exact; the placement is the layout's. GPUI does not snap an element's origin to the device grid, so at
//! a fractional scale an edge whose origin falls between two device pixels is still shared by both. At 1x and 2x a
//! point-aligned layout puts every edge on whole pixels.
//!
//! Written for this crate from a description of the technique (notification-gpui's depth helpers were read; that
//! repository carries no licence, so nothing of it is copied). Static styles: nothing here asks for a frame.

use gpui::{div, px, Div, Hsla, Pixels, Styled, Window};

/// The smallest scale taken: below it one device pixel would be more than two points.
pub const MIN_SCALE: f32 = 0.5;

/// One device pixel in points on a display of `scale`. A scale that is not a positive finite number reads as 1.
pub fn device_pixel(scale: f32) -> Pixels {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale.max(MIN_SCALE)
    } else {
        1.0
    };
    px(scale.recip())
}

/// One device pixel in points in `window`, at its own scale.
pub fn for_window(window: &Window) -> Pixels {
    device_pixel(window.scale_factor())
}

/// Which sides of an element carry an edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeSides {
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
    pub left: bool,
}

impl EdgeSides {
    pub const ALL: EdgeSides = EdgeSides {
        top: true,
        right: true,
        bottom: true,
        left: true,
    };
    pub const TOP: EdgeSides = EdgeSides {
        top: true,
        right: false,
        bottom: false,
        left: false,
    };
    pub const BOTTOM: EdgeSides = EdgeSides {
        top: false,
        right: false,
        bottom: true,
        left: false,
    };
}

/// `element` with edges `width` wide on `sides` (the other sides keep what they had). Give the color with
/// `border_color`.
pub fn with_edges<E: Styled>(mut element: E, width: Pixels, sides: EdgeSides) -> E {
    let widths = &mut element.style().border_widths;
    for (on, side) in [
        (sides.top, &mut widths.top),
        (sides.right, &mut widths.right),
        (sides.bottom, &mut widths.bottom),
        (sides.left, &mut widths.left),
    ] {
        if on {
            *side = Some(width.into());
        }
    }
    element
}

/// A lit top edge for a raised element whose corner is `corner` and whose own edge is `width`: a layer covering the
/// element inside its edge, rounded `width` tighter so it sits concentric, with only its top edge drawn, in `light`.
/// GPUI's shadows fall outside an element; this is the inner highlight they cannot draw. Put it first among a
/// `relative()` element's children. It does not follow the parent's hover.
pub fn top_light(corner: Pixels, width: Pixels, light: Hsla) -> Div {
    let inner = if corner > width {
        corner - width
    } else {
        px(0.0)
    };
    with_edges(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .rounded(inner)
            .border_color(light),
        width,
        EdgeSides::TOP,
    )
}

/// The raised look's numbers, white or black alphas over a dark ground, offsets and blurs in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lighting {
    /// A control's white fill at rest, hovered and pressed.
    pub fill_rest: f32,
    pub fill_hover: f32,
    pub fill_pressed: f32,
    /// The edge's white, its least and most.
    pub edge_low: f32,
    pub edge_high: f32,
    /// The lit top edge on an opaque (accent) fill, and on a see-through fill (least and most).
    pub light_on_solid: f32,
    pub light_on_clear_low: f32,
    pub light_on_clear_high: f32,
    /// A control's drop shadow: black alpha, drop and blur.
    pub shadow_alpha: f32,
    pub shadow_drop: f32,
    pub shadow_blur: f32,
    /// A floating surface's (a menu, a popover) drop shadow.
    pub float_alpha: f32,
    pub float_drop: f32,
    pub float_blur: f32,
    /// A disabled control's opacity.
    pub disabled_opacity: f32,
}

/// The values: coss ui's dark-theme lighting, read as numbers.
pub const LIGHTING: Lighting = Lighting {
    fill_rest: 0.07,
    fill_hover: 0.12,
    fill_pressed: 0.14,
    edge_low: 0.08,
    edge_high: 0.10,
    light_on_solid: 0.16,
    light_on_clear_low: 0.06,
    light_on_clear_high: 0.07,
    shadow_alpha: 0.35,
    shadow_drop: 1.0,
    shadow_blur: 2.0,
    float_alpha: 0.45,
    float_drop: 3.0,
    float_blur: 8.0,
    disabled_opacity: 0.64,
};

#[cfg(test)]
#[path = "hairline_tests.rs"]
mod tests;

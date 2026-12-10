//! One device pixel at every scale, from the scale given (no process-wide value), on the sides asked.

use super::*;

#[test]
fn a_device_pixel_is_the_scale_s_reciprocal() {
    for scale in [1.0f32, 1.5, 2.0, 3.0] {
        let width = device_pixel(scale);
        assert!(
            (f32::from(width) * scale - 1.0).abs() < 1e-6,
            "{scale}x: one device pixel"
        );
    }
    assert_eq!(device_pixel(2.0), px(0.5));
}

#[test]
fn a_scale_that_is_no_number_keeps_a_visible_line() {
    assert_eq!(device_pixel(0.1), px(2.0), "held at MIN_SCALE");
    for odd in [0.0, -2.0, f32::NAN, f32::INFINITY] {
        assert_eq!(device_pixel(odd), px(1.0), "{odd}");
    }
}

#[test]
fn edges_go_on_the_sides_asked_and_nowhere_else() {
    let mut all = with_edges(div(), px(0.5), EdgeSides::ALL);
    let widths = all.style().border_widths.clone();
    for side in [widths.top, widths.right, widths.bottom, widths.left] {
        assert_eq!(side, Some(px(0.5).into()));
    }
    let mut top = with_edges(div(), px(0.5), EdgeSides::TOP);
    let widths = top.style().border_widths.clone();
    assert_eq!(widths.top, Some(px(0.5).into()));
    assert!(widths.left.is_none() && widths.right.is_none() && widths.bottom.is_none());
}

#[test]
fn the_top_light_sits_inside_the_edge() {
    let mut light = top_light(px(8.0), px(0.5), gpui::hsla(0.0, 0.0, 1.0, 0.16));
    assert_eq!(light.style().border_widths.top, Some(px(0.5).into()));
    assert!(light.style().border_widths.bottom.is_none());
    let mut tight = top_light(px(0.25), px(0.5), gpui::hsla(0.0, 0.0, 1.0, 0.16));
    assert_eq!(tight.style().border_widths.top, Some(px(0.5).into()));
}

//! A dashed border that shows at card sizes. GPUI's own `border_dashed` draws a dash twice the border's width and a gap
//! of one width (gpui-fast-apple's `shaders.metal`, "Dash pattern: (2 * border width) dash, (1 * border width) gap"),
//! so a 1 px border is 2 px on, 1 px off, which at a 32 px glyph tile or a status item reads as a solid line
//! (a card header's glyph tile, a status item in trouble).
//!
//! Here the border is painted on a canvas as a stroked path along the box's rounded outline, with the dash and the
//! gap chosen (WebKit draws CSS `1px dashed` as about 3 px on, 3 px off), and the gap stretched so a whole number of
//! dashes goes round and the pattern closes where it starts (browsers even out their dashes the same way).
//!
//! ```ignore
//! div().relative().size(px(32.0)).p(px(1.0))       // the 1 px the border took, as padding: the layout is unchanged
//!     .child(icon)
//!     .child(dashed::frame(9.0, ink, Dash::CSS))     // last, so it paints over the box's own ground
//! ```
//!
//! The frame is absolutely placed over its parent (which must be `relative()`), takes no clicks and publishes no
//! accessibility node: it is drawing only. `probe` is the gate's pixel check that a border is dashed.

use gpui::{
    canvas, point, px, App, Bounds, IntoElement, PathBuilder, Pixels, Point, Rgba, Styled, Window,
};

/// A dash pattern: the stroke's width, the dash and the gap, in px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dash {
    pub width: f32,
    pub on: f32,
    pub off: f32,
}

impl Dash {
    /// CSS `1px dashed` as WebKit draws it: 1 px wide, about 3 px on and 3 px off.
    pub const CSS: Dash = Dash {
        width: 1.0,
        on: 3.0,
        off: 3.0,
    };
}

impl Default for Dash {
    fn default() -> Self {
        Dash::CSS
    }
}

/// The length of a `w` x `h` box's outline with corners of radius `r`, drawn `inset` px inside its edge (the
/// stroke's centre line).
pub fn perimeter(w: f32, h: f32, r: f32, inset: f32) -> f32 {
    let (w, h) = ((w - 2.0 * inset).max(0.0), (h - 2.0 * inset).max(0.0));
    let r = (r - inset).clamp(0.0, w.min(h) / 2.0);
    2.0 * (w + h) - 8.0 * r + 2.0 * std::f32::consts::PI * r
}

/// The dash and the gap that go round `length` a whole number of times: the dash is kept, the gap stretched or
/// shrunk to the nearest whole count (at least one). A length too short for one period is drawn solid.
pub fn fit(length: f32, dash: Dash) -> (f32, f32) {
    let period = dash.on + dash.off;
    // NaN compares false both ways: a length or a period that is not a positive number draws solid.
    let positive = |v: f32| v.is_finite() && v > 0.0;
    if !positive(length) || !positive(period) || length <= dash.on {
        return (length.max(0.0), 0.0);
    }
    let count = (length / period).round().max(1.0);
    let period = length / count;
    let on = dash.on.min(period);
    (on, period - on)
}

/// The rounded outline of `b`, `inset` px inside its edge, clockwise from the end of the top-left corner (so the
/// first dash starts on the top edge).
fn outline(builder: &mut PathBuilder, b: Bounds<Pixels>, r: f32, inset: f32) {
    let x0 = f32::from(b.origin.x) + inset;
    let y0 = f32::from(b.origin.y) + inset;
    let w = (f32::from(b.size.width) - 2.0 * inset).max(0.0);
    let h = (f32::from(b.size.height) - 2.0 * inset).max(0.0);
    let r = (r - inset).clamp(0.0, w.min(h) / 2.0);
    let (x1, y1) = (x0 + w, y0 + h);
    let p = |x: f32, y: f32| -> Point<Pixels> { point(px(x), px(y)) };
    // A quarter circle as a cubic (the usual 0.5523 handle), corner by corner.
    let k = 0.552_284_8 * r;
    builder.move_to(p(x0 + r, y0));
    builder.line_to(p(x1 - r, y0));
    if r > 0.0 {
        builder.cubic_bezier_to(p(x1, y0 + r), p(x1 - r + k, y0), p(x1, y0 + r - k));
    }
    builder.line_to(p(x1, y1 - r));
    if r > 0.0 {
        builder.cubic_bezier_to(p(x1 - r, y1), p(x1, y1 - r + k), p(x1 - r + k, y1));
    }
    builder.line_to(p(x0 + r, y1));
    if r > 0.0 {
        builder.cubic_bezier_to(p(x0, y1 - r), p(x0 + r - k, y1), p(x0, y1 - r + k));
    }
    builder.line_to(p(x0, y0 + r));
    if r > 0.0 {
        builder.cubic_bezier_to(p(x0 + r, y0), p(x0, y0 + r - k), p(x0 + r - k, y0));
    }
}

/// Paints `b`'s border dashed: the stroke lies wholly inside `b` (as a CSS border does), corners of radius `radius`.
pub fn paint(window: &mut Window, b: Bounds<Pixels>, radius: f32, ink: Rgba, dash: Dash) {
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    if dash.width <= 0.0 || w <= dash.width || h <= dash.width {
        return;
    }
    let inset = dash.width / 2.0;
    let (on, off) = fit(perimeter(w, h, radius, inset), dash);
    let mut builder = PathBuilder::stroke(px(dash.width));
    if off > 0.0 {
        builder = builder.dash_array(&[px(on), px(off)]);
    }
    outline(&mut builder, b, radius, inset);
    if let Ok(path) = builder.build() {
        window.paint_path(path, ink);
    }
}

/// A dashed border over its parent's whole box (the parent must be `relative()`; give it the border's width as
/// padding where a `border_1()` was). Add it as the parent's last child.
pub fn frame(radius: f32, ink: Rgba, dash: Dash) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window: &mut Window, _: &mut App| {
            paint(window, bounds, radius, ink, dash)
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// What a capture shows in one ink: how many pixels, the longest straight runs of them, and along the rows the
/// dash-long runs and the gap-long holes between runs (device pixels).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InkRuns {
    /// Pixels within the tolerance of the ink.
    pub pixels: u32,
    /// The longest horizontal and vertical runs of such pixels.
    pub longest_row: u32,
    pub longest_column: u32,
    /// Horizontal runs whose length is in the probe's span: the dashes the rows cross.
    pub dashes: u32,
    /// Holes between two runs on a row whose length is in the span: the gaps between dashes. GPUI's own
    /// `border_dashed` (2 on, 1 off per border width) has dashes but no gap this long.
    pub gaps: u32,
    /// A dash, a gap and a dash in a row along a row, each in the span: the pattern itself. Text's antialiased
    /// edges and a dot can pass for a dash or a gap; seldom for the three in a row.
    pub pairs: u32,
}

impl InkRuns {
    /// A border in this ink is dashed as CSS draws it: at least `n` dash-gap-dash pairs in the span, and no straight
    /// run longer than `max_run` in either direction (a solid border's edge is one long run).
    pub fn dashed(&self, n: u32, max_run: u32) -> bool {
        self.pairs >= n && self.longest_row <= max_run && self.longest_column <= max_run
    }
}

/// Counts `ink`'s pixels (each channel within `tolerance`) in `region` (x, y, w, h in device pixels; the whole image
/// with `None`), the longest runs of them, and the runs and the holes between runs from `span.0` to `span.1` long.
pub fn probe(
    image: &image::RgbaImage,
    region: Option<(u32, u32, u32, u32)>,
    ink: [u8; 3],
    tolerance: u8,
    span: (u32, u32),
) -> InkRuns {
    let (x0, y0, w, h) = region.unwrap_or((0, 0, image.width(), image.height()));
    let x1 = (x0 + w).min(image.width());
    let y1 = (y0 + h).min(image.height());
    let hit = |x: u32, y: u32| {
        let p = image.get_pixel(x, y).0;
        (0..3).all(|i| p[i].abs_diff(ink[i]) <= tolerance)
    };
    let within = |n: u32| n >= span.0 && n <= span.1;
    let mut out = InkRuns::default();
    for y in y0..y1 {
        // Where the current run started; where the last one ended and whether it was dash-long; whether the hole
        // before the current run was gap-long.
        let mut start: Option<u32> = None;
        let mut last: Option<(u32, bool)> = None;
        let mut gap_before = false;
        for x in x0..=x1 {
            let on = x < x1 && hit(x, y);
            match (on, start) {
                (true, None) => {
                    gap_before = last.is_some_and(|(end, _)| within(x - end));
                    out.gaps += u32::from(gap_before);
                    start = Some(x);
                }
                (false, Some(s)) => {
                    let run = x - s;
                    let dash = within(run);
                    out.longest_row = out.longest_row.max(run);
                    out.dashes += u32::from(dash);
                    out.pairs += u32::from(dash && gap_before && last.is_some_and(|(_, d)| d));
                    out.pixels += run;
                    last = Some((x, dash));
                    start = None;
                }
                _ => {}
            }
        }
    }
    for x in x0..x1 {
        let mut run = 0;
        for y in y0..y1 {
            if hit(x, y) {
                run += 1;
                out.longest_column = out.longest_column.max(run);
            } else {
                run = 0;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_perimeter_of_a_square_and_a_circle() {
        assert_eq!(perimeter(32.0, 32.0, 0.0, 0.0), 128.0);
        let circle = perimeter(32.0, 32.0, 16.0, 0.0);
        assert!(
            (circle - std::f32::consts::PI * 32.0).abs() < 1e-3,
            "{circle}"
        );
        // The stroke's centre line, half a pixel in: a 31 px square.
        assert_eq!(perimeter(32.0, 32.0, 0.0, 0.5), 124.0);
        // A radius over half the side is a circle, never a negative straight.
        assert!(perimeter(10.0, 40.0, 30.0, 0.0) > 0.0);
    }

    #[test]
    fn a_whole_number_of_dashes_goes_round() {
        for length in [24.0_f32, 100.0, 113.3, 461.7] {
            let (on, off) = fit(length, Dash::CSS);
            assert_eq!(on, 3.0);
            let turns = length / (on + off);
            assert!((turns - turns.round()).abs() < 1e-3, "{length}: {turns}");
            assert!(
                off > 1.5 && off < 4.5,
                "{length}: the gap stays near 3 ({off})"
            );
        }
        // Too short for a dash and a gap: solid.
        assert_eq!(fit(2.0, Dash::CSS), (2.0, 0.0));
        assert_eq!(fit(0.0, Dash::CSS), (0.0, 0.0));
        assert_eq!(fit(f32::NAN, Dash::CSS).1, 0.0);
    }

    #[test]
    fn a_tile_and_a_status_item_get_dashes_not_a_line() {
        // Two card sizes: the 32 px glyph tile (radius 9) and a status item about 180 x 70
        // (radius 9).
        for (w, h, r) in [(32.0, 32.0, 9.0), (180.0, 70.0, 9.0)] {
            let length = perimeter(w, h, r, 0.5);
            let (on, off) = fit(length, Dash::CSS);
            let dashes = (length / (on + off)).round();
            assert!(dashes >= 14.0, "{w}x{h}: {dashes} dashes");
            assert!(off >= 2.0, "{w}x{h}: a gap a reader sees ({off} px)");
        }
    }

    #[test]
    fn the_probe_tells_a_dashed_edge_from_a_solid_one() {
        let ground = image::Rgba([27, 28, 31, 255]);
        let ink = [90, 94, 102];
        let at = |img: &mut image::RgbaImage, x: u32| {
            img.put_pixel(x, 10, image::Rgba([ink[0], ink[1], ink[2], 255]))
        };
        let mut solid = image::RgbaImage::from_pixel(80, 40, ground);
        let (mut css, mut dense) = (solid.clone(), solid.clone());
        for x in 10..70 {
            at(&mut solid, x);
            // CSS: 6 on, 6 off; GPUI's border_dashed at scale 2: 4 on, 2 off.
            if (x - 10) % 12 < 6 {
                at(&mut css, x);
            }
            if (x - 10) % 6 < 4 {
                at(&mut dense, x);
            }
        }
        let span = (4, 12);
        let s = probe(&solid, None, ink, 3, span);
        let c = probe(&css, None, ink, 3, span);
        let d = probe(&dense, None, ink, 3, span);
        assert_eq!((s.pixels, s.longest_row, s.dashes, s.pairs), (60, 60, 0, 0));
        assert_eq!(
            (c.pixels, c.longest_row, c.dashes, c.gaps, c.pairs),
            (30, 6, 5, 4, 4)
        );
        assert_eq!((d.dashes, d.gaps, d.pairs, d.longest_row), (10, 0, 0, 4));
        assert!(c.dashed(4, 8));
        assert!(!s.dashed(4, 8), "solid");
        assert!(!d.dashed(4, 8), "dense dashes read as a line");
        let left = probe(&css, Some((0, 0, 30, 40)), ink, 3, span);
        assert_eq!((left.dashes, left.gaps, left.pairs), (2, 1, 1));
    }

    /// Two 32 px tiles side by side on Metal, headless: GPUI's own `border_dashed` on the left, this frame on the
    /// right, in the same ink and radius. The gate's row for the kit: the frame shows dashes where GPUI draws a line.
    #[cfg(target_os = "macos")]
    #[test]
    fn on_metal_the_frame_shows_dashes_where_border_dashed_draws_a_line() {
        use gpui::{div, AppContext, Context, ParentElement, Render};

        const INK: u32 = 0x5a5e66;
        struct Tiles;
        impl Render for Tiles {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let tile = || {
                    div()
                        .absolute()
                        .top(px(20.0))
                        .size(px(32.0))
                        .rounded(px(9.0))
                };
                div()
                    .size_full()
                    .bg(gpui::rgb(0x1b1c1f))
                    .child(
                        tile()
                            .left(px(20.0))
                            .border_1()
                            .border_dashed()
                            .border_color(gpui::rgb(INK)),
                    )
                    .child(tile().left(px(80.0)).p(px(1.0)).child(frame(
                        9.0,
                        gpui::rgb(INK),
                        Dash::CSS,
                    )))
            }
        }
        let mut gate = crate::test_gate::headless();
        let handle = gate
            .open("dashed", 140.0, 72.0, |_, cx| cx.new(|_| Tiles))
            .expect("opens headless");
        let shot = gate.capture(handle.into()).expect("capture");
        let ink = [0x5a, 0x5e, 0x66];
        // Scale 2: the left tile is device x 40..104, the right 160..224, both y 40..104.
        let gpui_dashed = probe(&shot, Some((36, 36, 72, 72)), ink, 6, (4, 12));
        let ours = probe(&shot, Some((156, 36, 72, 72)), ink, 6, (4, 12));
        eprintln!("border_dashed {gpui_dashed:?}\nframe        {ours:?}");
        assert!(ours.pixels > 100, "the frame is drawn: {ours:?}");
        assert!(ours.dashed(4, 12), "the frame is dashed: {ours:?}");
        assert!(
            !gpui_dashed.dashed(4, 12),
            "GPUI's border_dashed reads as a line at 32 px (if it dashes now, the kit's frame may go): {gpui_dashed:?}"
        );
    }
}

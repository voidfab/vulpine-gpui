//! The drawing parts every block shares: the words (sans and mono, as Vigil's `--panel-sans` and `--panel-mono`),
//! the chips, the state dots, the value with its unit, and the shapes a canvas paints (circles, rings, lines, dashes,
//! hatching, a bar with its top corners rounded). GPUI's `canvas` paints in window coordinates, so every shape helper
//! takes the canvas's own bounds and draws at an offset into them.

use std::sync::Arc;

use crate::gpui::{
    canvas, div, img, point, px, quad, size, transparent_black, App, Background, BorderStyle,
    Bounds, ContentMask, Corners, Div, Image, ImageFormat, IntoElement, ParentElement, PathBuilder,
    Pixels, Point, Rgba, Styled, Window,
};

use crate::format::ValueParts;
use crate::look::{color, PanelTokens};
use crate::tone::StateTone;

/// The panel kit's sans (Vigil's `-apple-system`).
#[cfg(not(target_family = "wasm"))]
pub const SANS: &str = ".AppleSystemUIFont";
/// The panel kit's mono (Vigil's `ui-monospace`, SF Mono).
#[cfg(not(target_family = "wasm"))]
pub const MONO: &str = ".AppleSystemUIFontMonospaced";
/// On wasm32: Vigil's first `--panel-sans` face that can ship, bundled ([`crate::fonts`]).
#[cfg(target_family = "wasm")]
pub const SANS: &str = crate::fonts::SANS;
/// On wasm32: Vigil's first `--panel-mono` face that can ship, bundled ([`crate::fonts`]).
#[cfg(target_family = "wasm")]
pub const MONO: &str = crate::fonts::MONO;

/// What a block draws in: the look and the width of the card's well (its inner width).
#[derive(Clone, Copy, Debug)]
pub struct Ctx {
    pub look: PanelTokens,
    pub w: f32,
    /// The width of a rule or an edge, points ([`crate::CardLook::hair`]).
    pub hair: f32,
}

impl Ctx {
    /// A block's context in `look` at the well width `w`, its rules one point (the width a card's own frame passes in
    /// [`Ctx::hair`] when it knows its window's scale).
    pub fn new(look: PanelTokens, w: f32) -> Ctx {
        Ctx { look, w, hair: 1.0 }
    }
}

/// Words in the sans face.
pub fn sans(text: impl Into<crate::gpui::SharedString>, size: f32, ink: Rgba) -> Div {
    div()
        .font_family(SANS)
        .text_size(px(size))
        .line_height(px((size * 1.32).round()))
        .text_color(ink)
        .child(text.into())
}

/// Words or figures in the mono face.
pub fn mono(text: impl Into<crate::gpui::SharedString>, size: f32, ink: Rgba) -> Div {
    div()
        .font_family(MONO)
        .text_size(px(size))
        .line_height(px((size * 1.3).round()))
        .text_color(ink)
        .child(text.into())
}

/// A box of `w` x `h` px (`w` `None` fills the row) that paints with `paint(bounds, window)`.
pub fn painted(
    w: Option<f32>,
    h: f32,
    paint: impl FnOnce(Bounds<Pixels>, &mut Window) + 'static,
) -> impl IntoElement {
    let c = canvas(
        |_, _, _| (),
        move |bounds, (), window: &mut Window, _: &mut App| paint(bounds, window),
    )
    .h(px(h))
    .flex_none();
    match w {
        Some(w) => c.w(px(w)),
        None => c.w_full(),
    }
}

/// A point `x, y` px into `b`.
pub fn at(b: Bounds<Pixels>, x: f32, y: f32) -> Point<Pixels> {
    point(b.origin.x + px(x), b.origin.y + px(y))
}

/// The bounds `x, y, w, h` px into `b`.
pub fn sub(b: Bounds<Pixels>, x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds {
        origin: at(b, x, y),
        size: size(px(w.max(0.0)), px(h.max(0.0))),
    }
}

/// The width and height of `b` in px.
pub fn wh(b: Bounds<Pixels>) -> (f32, f32) {
    (f32::from(b.size.width), f32::from(b.size.height))
}

/// A filled box with rounded corners.
pub fn fill_rect(window: &mut Window, r: Bounds<Pixels>, radius: f32, ink: Rgba) {
    window.paint_quad(quad(
        r,
        px(radius.min(f32::from(r.size.height) / 2.0).max(0.0)),
        ink,
        px(0.0),
        transparent_black(),
        BorderStyle::Solid,
    ));
}

/// A box's outline (`width` px inside its edge).
pub fn stroke_rect(window: &mut Window, r: Bounds<Pixels>, radius: f32, ink: Rgba, width: f32) {
    window.paint_quad(quad(
        r,
        px(radius),
        Background::from(transparent_black()),
        px(width),
        ink,
        BorderStyle::Solid,
    ));
}

/// A box with only its top corners rounded (a bar's cap).
pub fn top_rounded(window: &mut Window, r: Bounds<Pixels>, radius: f32, ink: Rgba) {
    let (w, h) = (f32::from(r.size.width), f32::from(r.size.height));
    let radius = px(radius.min(w / 2.0).min(h).max(0.0));
    window.paint_quad(quad(
        r,
        Corners {
            top_left: radius,
            top_right: radius,
            bottom_left: px(0.0),
            bottom_right: px(0.0),
        },
        ink,
        px(0.0),
        transparent_black(),
        BorderStyle::Solid,
    ));
}

/// A filled circle.
pub fn circle(window: &mut Window, c: Point<Pixels>, r: f32, ink: Rgba) {
    let b = Bounds {
        origin: point(c.x - px(r), c.y - px(r)),
        size: size(px(2.0 * r), px(2.0 * r)),
    };
    fill_rect(window, b, r, ink);
}

/// A ring `width` px wide whose outer radius is `r` (the well inside it shows through).
pub fn ring(window: &mut Window, c: Point<Pixels>, r: f32, ink: Rgba, width: f32) {
    let b = Bounds {
        origin: point(c.x - px(r), c.y - px(r)),
        size: size(px(2.0 * r), px(2.0 * r)),
    };
    stroke_rect(window, b, r, ink, width);
}

/// A stroked polyline.
pub fn polyline(window: &mut Window, points: &[Point<Pixels>], ink: Rgba, width: f32) {
    stroke_path(window, points, ink, width, None);
}

/// A dashed polyline (`on` px drawn, `off` px skipped).
pub fn dashed(
    window: &mut Window,
    points: &[Point<Pixels>],
    ink: Rgba,
    width: f32,
    on: f32,
    off: f32,
) {
    stroke_path(window, points, ink, width, Some((on, off)));
}

fn stroke_path(
    window: &mut Window,
    points: &[Point<Pixels>],
    ink: Rgba,
    width: f32,
    dash: Option<(f32, f32)>,
) {
    if points.len() < 2 {
        return;
    }
    let mut builder = PathBuilder::stroke(px(width));
    if let Some((on, off)) = dash {
        builder = builder.dash_array(&[px(on), px(off)]);
    }
    builder.move_to(points[0]);
    for p in &points[1..] {
        builder.line_to(*p);
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, ink);
    }
}

/// A filled polygon (an area under a line).
pub fn polygon(window: &mut Window, points: &[Point<Pixels>], ink: Rgba) {
    if points.len() < 3 {
        return;
    }
    let mut builder = PathBuilder::fill();
    builder.move_to(points[0]);
    for p in &points[1..] {
        builder.line_to(*p);
    }
    builder.close();
    if let Ok(path) = builder.build() {
        window.paint_path(path, ink);
    }
}

/// Diagonal hatching across `area` (CSS `repeating-linear-gradient(135deg, …)`): lines `gap` px apart, clipped.
pub fn hatch(window: &mut Window, area: Bounds<Pixels>, ink: Rgba, line: f32, gap: f32) {
    let (w, h) = wh(area);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
        let mut x = -h;
        while x < w {
            polyline(window, &[at(area, x, h), at(area, x + h, 0.0)], ink, line);
            x += gap;
        }
    });
}

/// A state's dot (11 px box; pending is a ring, active carries a halo).
pub fn state_dot(look: PanelTokens, tone: StateTone) -> impl IntoElement {
    painted(Some(11.0), 11.0, move |b, window| {
        let c = at(b, 5.5, 5.5);
        match tone {
            StateTone::Pending => ring(window, c, 3.6, color(look.quiet), 1.5),
            StateTone::Active => {
                circle(window, c, 5.5, color(look.accent_tint));
                circle(window, c, 3.5, color(look.accent));
            }
            other => circle(window, c, 3.5, look.tone(other)),
        }
    })
}

/// A chip: mono words on a tint (a flag, a change).
pub fn chip(
    text: impl Into<crate::gpui::SharedString>,
    ink: Rgba,
    ground: Option<Rgba>,
    look: &PanelTokens,
    size: f32,
) -> Div {
    let chip = div()
        .flex_none()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(look.chip_radius.min(10.0)))
        .child(mono(text, size, ink).whitespace_nowrap());
    match ground {
        Some(ground) => chip.bg(ground),
        None => chip,
    }
}

/// A value drawn as Vigil draws it: the figures in mono, the unit beside them, smaller.
pub fn value_row(parts: &ValueParts, size: f32, unit_scale: f32, ink: Rgba, unit_ink: Rgba) -> Div {
    let figures = parts.figures();
    let row = div()
        .flex()
        .flex_row()
        .items_end()
        .flex_none()
        .gap(px(if parts.spaced { 4.0 } else { 1.0 }))
        .child(if parts.numeric {
            mono(figures, size, ink)
        } else {
            sans(figures, size, ink)
        });
    if parts.suffix.is_empty() {
        row
    } else {
        row.child(div().pb(px(size * 0.08)).child(sans(
            parts.suffix.clone(),
            size * unit_scale,
            unit_ink,
        )))
    }
}

/// An SVG document as an image `w` x `h` px (resvg in GPUI's image cache, keyed by the bytes).
pub fn svg_image(svg: String, w: f32, h: f32) -> impl IntoElement {
    img(Arc::new(Image::from_bytes(
        ImageFormat::Svg,
        svg.into_bytes(),
    )))
    .w(px(w))
    .h(px(h))
    .flex_none()
}

/// A line icon (an [`crate::icons`] path set) `size` px square in `ink` (a token).
pub fn icon(paths: &[String], ink: u32, width: f32, size: f32) -> impl IntoElement {
    svg_image(crate::icons::icon_svg(paths, ink, width, size), size, size)
}

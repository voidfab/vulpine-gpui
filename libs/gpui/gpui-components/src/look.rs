//! Looks as painter modes: one chart, drawn flat, dithered, as a dot matrix, through a CRT, in pixels or as ASCII. A
//! look changes how the numbers are painted, never the numbers or the words beside them.
//!
//! Library-shaped: a chart (libs/gpui/gpui-charts' `chart`, the kit's) turns its numbers into [`Figure`]s for a look
//! (pure, so a test checks the geometry without a window) and [`paint`] draws them on a canvas, every square cell, LED
//! and glyph locked to the window's device pixels (a 2.4 px cell at a fractional origin drew blurred and uneven). The
//! helpers here are the looks' shared pieces:
//!
//! - [`PaintMode`](vulpine_gpui_looks::paint::PaintMode) (vulpine-gpui-looks' `paint`): the six modes, their words and
//!   their keys (a remembered choice is the key);
//! - the four signature looks' painters and their tuning ([`sharp`]): [`DitherTune`] with [`dither_area`] and
//!   [`dither_column`], [`CrtTune`] with [`crt`], [`DotTune`] with [`led_column`], [`AsciiTune`] with [`ascii_curve`],
//!   [`ascii_blocks`] and [`ascii_rows`];
//! - [`snap`]: the pixel look's 6 px grid;
//! - [`Cells`] and [`ring_band`]: where a cell look's grid sits in its chart's box: centred, never from the box's
//!   corner, and through a ring's centre;
//! - [`ascii_grid`], [`block`], [`shade`], [`ascii_columns`]: the block glyphs of the first ASCII look, kept for
//!   callers that paint them as text;
//! - [`box_lines`]: light, heavy and double box-drawing glyphs as rectangles on device pixels, so a frame drawn cell
//!   by cell meets with no seam.
//!
//! Every look rests at 0 frames: nothing here animates.

use gpui::{
    fill, font, point, px, size, App, Bounds, PathBuilder, Rgba, SharedString, TextAlign, TextRun,
    Window,
};

use crate::theme;

#[cfg(target_os = "macos")]
#[path = "panel_grade.rs"]
mod panel_grade;
#[cfg(target_os = "macos")]
pub use panel_grade::PanelGradeLayer;

mod box_lines;
mod grid;
mod sharp;
pub use box_lines::*;
pub use grid::*;
pub use sharp::*;

/// Four positive intensity steps, sampled once from the same colormap as
/// the surface and panel passes. Zero and the peak are semantic inks, not
/// extra stops. Starting at 1/4 keeps an unlit LED distinct from a low value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InkScale {
    map: vulpine_gpui_looks::palette::Colormap,
    stops: [u32; 4],
}

impl InkScale {
    /// Resolve a case-sensitive palette id; unknown names are not aliases.
    pub fn parse(id: &str) -> Option<Self> {
        let map = vulpine_gpui_looks::palette::Colormap::parse(id)?;
        let stops = std::array::from_fn(|i| {
            let [r, g, b] = map
                .at((i + 1) as f32 / 4.0)
                .map(|v| (v * 255.0).round() as u32);
            (r << 16) | (g << 8) | b
        });
        Some(Self { map, stops })
    }

    /// The source colormap's stable id.
    pub fn id(self) -> &'static str {
        self.map.id()
    }

    /// The four sRGB inks as 0xRRGGBB, low to high.
    pub fn stops(self) -> [u32; 4] {
        self.stops
    }
}

/// One thing to paint, in px from the chart box's top-left corner.
#[derive(Clone, Debug, PartialEq)]
pub enum Figure {
    /// A polyline; dashed 3 px on, 3 px off when `dashed`.
    Line {
        points: Vec<(f32, f32)>,
        width: f32,
        color: Rgba,
        dashed: bool,
    },
    /// A closed polygon, filled.
    Area {
        points: Vec<(f32, f32)>,
        color: Rgba,
    },
    /// A rectangle, its corners rounded by `radius`.
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: Rgba,
        radius: f32,
    },
    /// A filled circle.
    Dot { x: f32, y: f32, r: f32, color: Rgba },
    /// One line of text in the mono face, its top-left at (x, y).
    Text {
        x: f32,
        y: f32,
        text: String,
        size: f32,
        color: Rgba,
    },
}

/// `color` with its alpha set to `a`.
pub fn with_alpha(mut color: Rgba, a: f32) -> Rgba {
    color.a = a;
    color
}

/// A dot this small (its diameter, px) is an LED: [`paint`] locks it to the device pixels.
pub const LED_MAX_DIAMETER: f32 = 4.5;

/// `v` (window px) on the device pixel grid of a window at `scale`.
pub fn on_device(v: f32, scale: f32) -> f32 {
    (v * scale).round() / scale
}

/// A span `from..from + len` (window px) with both ends on the device grid, at least one device pixel long.
pub fn device_span(from: f32, len: f32, scale: f32) -> (f32, f32) {
    let a = on_device(from, scale);
    let b = on_device(from + len, scale).max(a + 1.0 / scale);
    (a, b - a)
}

/// Paints `shapes` with their box's top-left corner at `origin` (window px), in order. A square-cornered rect, an
/// LED-sized dot and a text row are locked to the window's device pixels (every dither cell, beam row, block and glyph
/// the same size and phase, none blurred across a pixel edge); lines, areas, rounded rects and large dots are painted
/// where they fall, as the flat look always was.
pub fn paint(shapes: &[Figure], origin: (f32, f32), window: &mut Window, cx: &mut App) {
    let (ox, oy) = origin;
    let scale = window.scale_factor().max(1.0);
    let at = |(x, y): (f32, f32)| point(px(ox + x), px(oy + y));
    for shape in shapes {
        match shape {
            Figure::Line {
                points,
                width,
                color,
                dashed,
            } => {
                let Some(first) = points.first() else {
                    continue;
                };
                let mut builder = PathBuilder::stroke(px(*width));
                if *dashed {
                    builder = builder.dash_array(&[px(3.0), px(3.0)]);
                }
                builder.move_to(at(*first));
                for p in &points[1..] {
                    builder.line_to(at(*p));
                }
                if let Ok(path) = builder.build() {
                    window.paint_path(path, *color);
                }
            }
            Figure::Area { points, color } => {
                let Some(first) = points.first() else {
                    continue;
                };
                let mut builder = PathBuilder::fill();
                builder.move_to(at(*first));
                for p in &points[1..] {
                    builder.line_to(at(*p));
                }
                builder.close();
                if let Ok(path) = builder.build() {
                    window.paint_path(path, *color);
                }
            }
            Figure::Rect {
                x,
                y,
                w,
                h,
                color,
                radius,
            } => {
                if *w <= 0.0 || *h <= 0.0 {
                    continue;
                }
                let bounds = if *radius == 0.0 {
                    let (bx, bw) = device_span(ox + x, *w, scale);
                    let (by, bh) = device_span(oy + y, *h, scale);
                    Bounds {
                        origin: point(px(bx), px(by)),
                        size: size(px(bw), px(bh)),
                    }
                } else {
                    Bounds {
                        origin: at((*x, *y)),
                        size: size(px(*w), px(*h)),
                    }
                };
                window.paint_quad(fill(bounds, *color).corner_radii(px(*radius)));
            }
            Figure::Dot { x, y, r, color } => {
                let r = r.max(0.5);
                let bounds = if 2.0 * r <= LED_MAX_DIAMETER {
                    // An LED: a whole number of device pixels across, its box on the grid.
                    let d = on_device(2.0 * r, scale).max(1.0 / scale);
                    let left = on_device(ox + x - d / 2.0, scale);
                    let top = on_device(oy + y - d / 2.0, scale);
                    Bounds {
                        origin: point(px(left), px(top)),
                        size: size(px(d), px(d)),
                    }
                } else {
                    Bounds {
                        origin: at((x - r, y - r)),
                        size: size(px(2.0 * r), px(2.0 * r)),
                    }
                };
                let corner = f32::from(bounds.size.width) / 2.0;
                window.paint_quad(fill(bounds, *color).corner_radii(px(corner)));
            }
            Figure::Text {
                x,
                y,
                text,
                size: text_size,
                color,
            } => {
                if text.is_empty() {
                    continue;
                }
                let run = TextRun {
                    len: text.len(),
                    font: font(theme::MONO),
                    color: (*color).into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = window.text_system().shape_line(
                    SharedString::from(text.clone()),
                    px(*text_size),
                    &[run],
                    None,
                );
                let _ = line.paint(
                    point(px(on_device(ox + x, scale)), px(on_device(oy + y, scale))),
                    px(text_size * ASCII_LINE),
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
        }
    }
}

/// The dither look's cell, in px.
pub const DITHER_CELL: f32 = DitherTune::DEFAULT.cell;

/// Whether a two-level dither cell at grid (`cx`, `cy`) is lit for `coverage` (0..1) against Bayer 8x8 (the first
/// dither look's threshold, kept as a choice: [`DitherTune::pattern`]): coverage 0 lights nothing and coverage 1 lights
/// every cell.
pub fn dither_lit(coverage: f32, cx: u32, cy: u32) -> bool {
    coverage > (vulpine_gpui_looks::dither::bayer(3, cx % 8, cy % 8) as f32 + 0.5) / 64.0
}

/// The dither cells of one column `cx` (grid index), from its top edge `top` down to `bottom`, in the default tuning:
/// the edge cell solid, the cells under it at three levels against blue noise, from `peak` under the edge to nothing
/// at the bottom. (`x` is the column's left edge, `cx` cells of [`DITHER_CELL`] across.)
pub fn dither_column(
    cx: u32,
    x: f32,
    top: f32,
    bottom: f32,
    peak: f32,
    color: Rgba,
) -> Vec<Figure> {
    let tune = DitherTune {
        peak,
        ..DitherTune::chosen()
    };
    let dx = x - cx as f32 * tune.cell;
    let mut cells = dither_column_tuned(&tune, cx, top, bottom, color);
    if dx != 0.0 {
        for cell in &mut cells {
            if let Figure::Rect { x, .. } = cell {
                *x += dx;
            }
        }
    }
    cells
}

/// Neighbouring dither columns `cx0..` (grid indices), column `i`'s top edge `tops[i]`, as one grid in the default
/// tuning with `peak` ([`dither_column`]'s rule; `x` is the first column's left edge). Under Atkinson the columns
/// diffuse together.
pub fn dither_span(
    cx0: u32,
    x: f32,
    tops: &[f32],
    bottom: f32,
    peak: f32,
    color: Rgba,
) -> Vec<Figure> {
    let tune = DitherTune {
        peak,
        ..DitherTune::chosen()
    };
    let dx = x - cx0 as f32 * tune.cell;
    let columns: Vec<(u32, f32)> = tops
        .iter()
        .enumerate()
        .map(|(i, t)| (cx0 + i as u32, *t))
        .collect();
    let mut cells = dither_columns_tuned(&tune, &columns, bottom, color);
    if dx != 0.0 {
        for cell in &mut cells {
            if let Figure::Rect { x, .. } = cell {
                *x += dx;
            }
        }
    }
    cells
}

/// The dot-matrix look's pitch, in px.
pub const DOT_PITCH: f32 = DotTune::DEFAULT.pitch;
/// An LED's radius, in px.
pub const DOT_RADIUS: f32 = DotTune::DEFAULT.radius;

/// A column of `rows` LEDs centred on `x`, its bottom LED's cell ending at `bottom`, the lower `lit` of them on, in the
/// default tuning ([`led_column_tuned`]).
pub fn led_column(x: f32, bottom: f32, rows: u32, lit: u32, color: Rgba) -> Vec<Figure> {
    led_column_tuned(&DotTune::DEFAULT, x, bottom, rows, lit, color)
}

/// The CRT's scanline pitch, in px.
pub const SCANLINE: f32 = CrtTune::DEFAULT.pitch;

/// The CRT look over `shapes` in a `w` x `h` box, in the default tuning ([`crt_tuned`]).
pub fn crt(shapes: Vec<Figure>, w: f32, h: f32) -> Vec<Figure> {
    crt_tuned(&CrtTune::DEFAULT, shapes, w, h)
}

/// The pixel look's block, in px.
pub const PIXEL: f32 = 6.0;

/// `v` on the pixel look's grid (the nearest multiple of [`PIXEL`]).
pub fn snap(v: f32) -> f32 {
    (v / PIXEL).round() * PIXEL
}

/// The mono face's advance, as a share of the text size (Menlo's 0.602 em).
pub const ASCII_ADVANCE: f32 = 0.602;
/// The ASCII look's text size, in px: the size whose advance is the cell's whole 8 px.
pub const ASCII_SIZE: f32 = AsciiTune::DEFAULT.cell.0 / ASCII_ADVANCE;
/// The ASCII look's line height, as a share of the text size: the cell's whole 16 px.
pub const ASCII_LINE: f32 = AsciiTune::DEFAULT.cell.1 / ASCII_SIZE;

/// How many glyph columns and rows of `text_size` fit a `w` x `h` box: (columns, rows, advance, line height).
pub fn ascii_grid(w: f32, h: f32, text_size: f32) -> (usize, usize, f32, f32) {
    let (advance, line) = (text_size * ASCII_ADVANCE, text_size * ASCII_LINE);
    if !(w > 0.0 && h > 0.0 && advance > 0.0) {
        return (0, 0, advance, line);
    }
    (
        (w / advance).floor() as usize,
        (h / line).floor() as usize,
        advance,
        line,
    )
}

/// The eight lower blocks, an eighth to a full cell.
pub const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
/// Four shades and a blank, empty to full.
pub const SHADES: [char; 5] = [' ', '░', '▒', '▓', '█'];

/// The lower block for a share (0..1) of one cell: a blank at 0, a full block at 1.
pub fn block(share: f32) -> char {
    let eighths = (unit(share) * 8.0).round() as usize;
    if eighths == 0 {
        ' '
    } else {
        BLOCKS[eighths - 1]
    }
}

/// The shade for a share (0..1): a blank at 0, a full block at 1.
pub fn shade(share: f32) -> char {
    SHADES[(unit(share) * 4.0).round() as usize]
}

/// Columns of block glyphs `rows` tall, one per share (0..1), top row first: each column filled from the bottom to
/// its share of the rows, its top cell a partial block.
pub fn ascii_columns(shares: &[f32], rows: usize) -> Vec<String> {
    (0..rows)
        .map(|row| {
            // `from_bottom` counts the cells under this one.
            let from_bottom = (rows - 1 - row) as f32;
            shares
                .iter()
                .map(|s| block(unit(*s) * rows as f32 - from_bottom))
                .collect()
        })
        .collect()
}

/// Text shapes for `lines` (top row first) on the ASCII grid, in `color`, from the box's top-left.
pub fn ascii_text(lines: Vec<String>, text_size: f32, color: Rgba) -> Vec<Figure> {
    let line = text_size * ASCII_LINE;
    lines
        .into_iter()
        .enumerate()
        .filter(|(_, text)| !text.trim().is_empty())
        .map(|(i, text)| Figure::Text {
            x: 0.0,
            y: i as f32 * line,
            text,
            size: text_size,
            color,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ink() -> Rgba {
        theme::rgb(0xff7a3d)
    }

    fn lit_rows(cells: &[Figure]) -> Vec<f32> {
        cells
            .iter()
            .filter_map(|s| match s {
                Figure::Rect { y, .. } => Some(*y),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_dither_area_thins_toward_the_bottom() {
        // 32 columns under a line along the top of a 96 px box: the top quarter is dense, the bottom quarter sparse.
        let (top, bottom) = (0.0, 96.0);
        let mut ys = Vec::new();
        for cx in 0..32 {
            ys.extend(lit_rows(&dither_column(
                cx,
                cx as f32 * DITHER_CELL,
                top,
                bottom,
                0.9,
                ink(),
            )));
        }
        let upper = ys.iter().filter(|y| **y < 24.0).count();
        let lower = ys.iter().filter(|y| **y >= 72.0).count();
        assert!(upper > 3 * lower.max(1), "upper {upper}, lower {lower}");
        // Every cell inside the area, on the grid.
        assert!(ys
            .iter()
            .all(|y| *y >= top && *y + DITHER_CELL <= bottom + 0.01));
        assert!(ys.iter().all(|y| (y / DITHER_CELL).fract() == 0.0));
    }

    #[test]
    fn the_dither_threshold_lights_none_at_zero_and_all_at_one() {
        let all = (0..8).flat_map(|x| (0..8).map(move |y| (x, y)));
        assert!(all.clone().all(|(x, y)| !dither_lit(0.0, x, y)));
        assert!(all.clone().all(|(x, y)| dither_lit(1.0, x, y)));
        assert_eq!(all.filter(|(x, y)| dither_lit(0.5, *x, *y)).count(), 32);
        assert!(dither_column(0, 0.0, 50.0, 40.0, 1.0, ink()).is_empty());
    }

    #[test]
    fn an_led_column_lights_from_the_bottom_ramping_up_to_a_full_top_led_over_its_bloom() {
        let dots = led_column(10.0, 50.0, 10, 4, ink());
        // Ten LEDs and one bloom under the top lit one.
        assert_eq!(dots.len(), 11);
        let leds: Vec<(f32, f32, f32)> = dots
            .iter()
            .map(|d| match d {
                Figure::Dot { y, r, color, .. } => (*y, *r, color.a),
                _ => unreachable!(),
            })
            .collect();
        let t = DotTune::DEFAULT;
        // The body ramps up from the bottom; the bloom (wider, faint) sits right under the full top LED.
        assert_eq!(leds[0].2, t.body.0);
        assert!(leds[1].2 > leds[0].2 && leds[2].2 > leds[1].2);
        assert!(
            leds[3].1 > t.radius && leds[3].2 < 0.3,
            "the bloom: {:?}",
            leds[3]
        );
        assert_eq!((leds[4].1, leds[4].2), (t.radius, 1.0));
        assert!(leds[5..].iter().all(|l| l.2 == t.off));
        // The bottom LED sits lowest.
        assert!(leds[0].0 > leds[10].0 && leds[0].0 < 50.0);
    }

    #[test]
    fn crt_keeps_a_line_core_crisp_over_a_graded_halo_and_rasters_the_glass_faintly() {
        let line = Figure::Line {
            points: vec![(0.0, 10.0), (30.0, 5.0)],
            width: 1.4,
            color: ink(),
            dashed: false,
        };
        let out = crt(vec![line.clone()], 30.0, 12.0);
        // Four raster lines (centres 1.5, 4.5, 7.5, 10.5), three halos widest first, then the line itself, last.
        assert_eq!(out.len(), 4 + 3 + 1);
        assert!(out[..4].iter().all(
            |s| matches!(s, Figure::Rect { w, h, color, .. } if *w == 30.0 && *h == 0.5 && color.a <= 0.06)
        ));
        let widths: Vec<f32> = out[4..7]
            .iter()
            .map(|s| match s {
                Figure::Line { width, .. } => *width,
                _ => unreachable!(),
            })
            .collect();
        assert!(widths[0] > widths[1] && widths[1] > widths[2] && widths[2] > 1.4);
        assert_eq!(out[7], line);
    }

    #[test]
    fn a_crt_beam_widens_with_the_inks_brightness_and_stays_inside_its_rect() {
        let rows = |color: Rgba| -> Vec<(f32, f32)> {
            crt_tuned(
                &CrtTune {
                    raster: 0.0,
                    ..CrtTune::DEFAULT
                },
                vec![Figure::Rect {
                    x: 2.0,
                    y: 3.0,
                    w: 10.0,
                    h: 12.0,
                    color,
                    radius: 0.0,
                }],
                20.0,
                20.0,
            )
            .into_iter()
            .filter_map(|s| match s {
                Figure::Rect {
                    y, h, radius: 0.0, ..
                } => Some((y, h)),
                _ => None,
            })
            .collect()
        };
        let bright = rows(theme::rgb(0xffffff));
        let dim = rows(theme::rgb(0x40302a));
        // Four scan lines cross the rect (pitch 3 from y 3 to 15), each a beam row inside it.
        assert_eq!((bright.len(), dim.len()), (4, 4));
        assert!(bright.iter().zip(&dim).all(|(b, d)| b.1 > d.1));
        assert!(bright
            .iter()
            .all(|(y, h)| *y >= 3.0 && y + h <= 15.0 + 1e-4 && *h < 3.0));
    }

    #[test]
    fn the_dither_has_three_levels_and_no_crumbs_under_its_floor() {
        let t = DitherTune::DEFAULT;
        let cells = (0..16).flat_map(|x| (0..16).map(move |y| (x, y)));
        let levels = |c: f32| -> Vec<u8> {
            cells
                .clone()
                .map(|(x, y)| dither_level(&t, c, x, y))
                .collect()
        };
        assert!(levels(0.0).iter().all(|l| *l == 0));
        assert!(levels(t.floor * 0.9).iter().all(|l| *l == 0));
        assert!(levels(0.5).iter().all(|l| *l == 1));
        assert!(levels(1.0).iter().all(|l| *l == 2));
        let quarter = levels(0.25);
        let lit = quarter.iter().filter(|l| **l == 1).count();
        assert!(
            quarter.iter().all(|l| *l < 2) && (100..156).contains(&lit),
            "{lit} of 256"
        );
        // The middle level is the ink at the tune's alpha; a full cell the ink.
        let Some(Figure::Rect { color, w, .. }) = dither_cell(&t, 0, 0, 1, ink()) else {
            unreachable!()
        };
        assert_eq!((color.a, w), (t.mid, t.cell - t.gap));
        assert!(dither_cell(&t, 0, 0, 0, ink()).is_none());
    }

    #[test]
    fn a_dithered_areas_edge_is_solid_and_joined_across_a_steep_step() {
        let t = DitherTune::DEFAULT;
        // Two columns, the first's edge at the top row, the second's ten rows lower.
        let cells = dither_area(&t, &[0.5, 30.5], 36.0, ink());
        let full_rows = |gx: f32| -> Vec<u32> {
            let mut rows: Vec<u32> = cells
                .iter()
                .filter_map(|s| match s {
                    Figure::Rect { x, y, color, .. } if *x == gx * t.cell && color.a == 1.0 => {
                        Some((y / t.cell) as u32)
                    }
                    _ => None,
                })
                .collect();
            rows.sort_unstable();
            rows
        };
        let (left, right) = (full_rows(0.0), full_rows(1.0));
        // Together the two columns' solid cells run unbroken from row 0 to row 10.
        let mut both: Vec<u32> = left.iter().chain(&right).copied().collect();
        both.sort_unstable();
        both.dedup();
        assert!((0..=10).all(|r| both.contains(&r)), "{left:?} {right:?}");
    }

    #[test]
    fn edge_glyphs_follow_slope_then_height_and_the_ramp_runs_empty_to_full() {
        assert_eq!(edge_glyph(0.5, 1.0), '/');
        assert_eq!(edge_glyph(0.5, -1.0), '\\');
        assert_eq!(edge_glyph(0.5, 3.0), '|');
        assert_eq!(edge_glyph(0.1, 0.0), '_');
        assert_eq!(edge_glyph(0.5, 0.1), '-');
        assert_eq!(edge_glyph(0.9, -0.2), '¯');
        assert_eq!((ramp(0.0), ramp(1.0), ramp(f32::NAN)), (' ', '@', ' '));
    }

    #[test]
    fn an_ascii_curve_puts_one_edge_glyph_per_column_over_its_fill() {
        let t = AsciiTune::DEFAULT;
        let (edge, fill) = ascii_curve(&t, 12, 4, |x| 0.2 + 0.6 * x);
        assert_eq!((edge.len(), fill.len()), (4, 4));
        for c in 0..12 {
            let col: Vec<char> = edge.iter().map(|r| r.chars().nth(c).unwrap()).collect();
            assert!(col.iter().any(|g| *g != ' '), "column {c} has no edge");
            // Nothing in the fill above the column's edge, something under it once the curve is a row up.
            let top_edge = col.iter().position(|g| *g != ' ').unwrap();
            let fills: Vec<char> = fill.iter().map(|r| r.chars().nth(c).unwrap()).collect();
            assert!(fills[..=top_edge].iter().all(|g| *g == ' '));
        }
        assert!(fill[3].chars().skip(6).all(|g| g != ' '), "{:?}", fill[3]);
        // A rising curve draws its rise in rising glyphs or low-to-high ticks, never a falling one.
        assert!(edge.iter().all(|r| !r.contains('\\')));
    }

    #[test]
    fn ascii_blocks_tile_their_cells_in_eighths_from_the_grids_bottom() {
        let t = AsciiTune::DEFAULT;
        // 1.5 of 2 rows: one full cell (its seam kept) and one at four eighths.
        let blocks = ascii_blocks(&t, 3, 2, 2, 0.75, ink());
        assert_eq!(blocks.len(), 2);
        let Figure::Rect { x, y, w, h, .. } = blocks[0] else {
            unreachable!()
        };
        assert_eq!(
            (x, y, w, h),
            (24.0, 16.0 + t.seam, 16.0 - t.seam, 16.0 - t.seam)
        );
        let Figure::Rect { y, h, .. } = blocks[1] else {
            unreachable!()
        };
        assert_eq!((y, h), (8.0, 8.0));
        assert!(ascii_blocks(&t, 0, 1, 2, 0.0, ink()).is_empty());
    }

    #[test]
    fn device_spans_land_on_whole_device_pixels() {
        assert_eq!(on_device(10.3, 2.0), 10.5);
        let (a, len) = device_span(0.3, 2.5, 2.0);
        assert_eq!((a, len), (0.5, 2.5));
        // Never thinner than one device pixel.
        assert_eq!(device_span(1.0, 0.1, 2.0), (1.0, 0.5));
        assert!(brightness(theme::rgb(0xffffff)) > 0.99 && brightness(theme::rgb(0x000000)) < 0.01);
    }

    #[test]
    fn pixels_snap_to_six() {
        assert_eq!(snap(0.0), 0.0);
        assert_eq!(snap(8.0), 6.0);
        assert_eq!(snap(10.0), 12.0);
    }

    #[test]
    fn blocks_and_shades_cover_empty_to_full() {
        assert_eq!(block(0.0), ' ');
        assert_eq!(block(1.0), '█');
        assert_eq!(block(0.5), '▄');
        assert_eq!(block(f32::NAN), ' ');
        assert_eq!(shade(0.0), ' ');
        assert_eq!(shade(1.0), '█');
        assert_eq!(shade(0.5), '▒');
        let cols = ascii_columns(&[0.0, 0.5, 1.0], 2);
        assert_eq!(cols, vec!["  █".to_string(), " ██".to_string()]);
        let (c, r, _, _) = ascii_grid(100.0, 40.0, 10.0);
        assert_eq!((c, r), (16, 3));
    }
}

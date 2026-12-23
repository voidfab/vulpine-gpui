//! Box-drawing lines (`vulpine_gpui_components::look::box_lines`) drawn headless on Metal at 2x.
//!
//! - **One unbroken line.** A frame of light box glyphs on a grid whose cells are a fractional number of px wide, at
//!   a fractional origin, draws its top line as one run of lit device pixels from the first corner to the last: no
//!   seam where two cells meet.
//! - `box_lines_stills` (ignored, by name): the same frames as the font draws them beside the rectangles, light, heavy
//!   and double.
//!
//! The captures land under the test target's temp folder, or under `VULPINE_NATIVE_GATE_OUT`.

mod common;

use std::path::Path;

use vulpine_gpui_components::gpui::{
    canvas, div, rgb, rgba, AppContext, Context, IntoElement, ParentElement, Render, Rgba, Styled,
    Window,
};
use vulpine_gpui_components::look::{box_lines, paint, Figure};
use vulpine_gpui_gate::capture::save_png;
use vulpine_gpui_gate::gate::out_dir;

const GROUND: u32 = 0x000b_0d12;
const INK: u32 = 0xe8ecf2ff;
/// A cell a fractional number of px wide and tall, at a fractional origin, as a terminal's grid lands.
const CELL: (f32, f32) = (9.3, 19.1);
const ORIGIN: (f32, f32) = (12.4, 14.6);
/// The panel beside: where the second frame of each pair starts, in cells.
const BESIDE: usize = 10;
const W: f32 = 230.0;
const H: f32 = 300.0;

const LIGHT: [&str; 4] = ["┌──┬──┐", "│  │  │", "├──┼──┤", "└──┴──┘"];
const HEAVY: [&str; 4] = ["┏━━┳━━┓", "┃  ┃  ┃", "┣━━╋━━┫", "┗━━┻━━┛"];
const DOUBLE: [&str; 3] = ["╔═════╗", "║     ║", "╚═════╝"];

/// Draws each frame twice: by the font on the left, by `box_lines` on the right.
struct Stage {
    frames: Vec<&'static [&'static str]>,
    font_too: bool,
}

fn cell(row: usize, col: usize) -> (f32, f32, f32, f32) {
    (
        ORIGIN.0 + col as f32 * CELL.0,
        ORIGIN.1 + row as f32 * CELL.1,
        CELL.0,
        CELL.1,
    )
}

fn figures(frames: &[&[&str]], font_too: bool, scale: f32) -> Vec<Figure> {
    let ink: Rgba = rgba(INK);
    let mut out = Vec::new();
    let mut row0 = 0;
    for frame in frames {
        for (r, line) in frame.iter().enumerate() {
            for (c, ch) in line.chars().enumerate() {
                let at = if font_too { c + BESIDE } else { c };
                if let Some(rects) = box_lines(ch, cell(row0 + r, at), scale, ink) {
                    out.extend(rects);
                }
                if font_too {
                    let (x, y, _, h) = cell(row0 + r, c);
                    out.push(Figure::Text {
                        x,
                        y,
                        text: ch.to_string(),
                        size: h * 0.8,
                        color: ink,
                    });
                }
            }
        }
        row0 += frame.len() + 1;
    }
    out
}

impl Render for Stage {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let frames = self.frames.clone();
        let font_too = self.font_too;
        div().size_full().bg(rgb(GROUND)).child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    let scale = window.scale_factor();
                    let shapes = figures(&frames, font_too, scale);
                    let origin = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                    paint(&shapes, origin, window, cx);
                },
            )
            .size_full(),
        )
    }
}

#[test]
fn a_box_frame_draws_its_top_line_as_one_unbroken_run_of_device_pixels() {
    let mut gate = common::kit_headless();
    let window = gate
        .open("vulpine · box lines", W, H, |_, cx| {
            cx.new(|_| Stage {
                frames: vec![&LIGHT],
                font_too: false,
            })
        })
        .expect("the stage opens headless");
    gate.draw(window.into()).unwrap();
    let image = gate.capture(window.into()).unwrap();
    let scale = (image.width() as f32 / W).round();
    assert_eq!(scale, 2.0, "the gate's windows draw at 2x");
    // The top line's device row: the one lit row of the first cell's right arm, read from the geometry.
    let first = cell(0, 0);
    let last = cell(0, LIGHT[0].chars().count() - 1);
    let lit = |x: u32, y: u32| image.get_pixel(x, y).0[0] > 0x80;
    let mid_x = ((first.0 + first.2 * 0.75) * scale) as u32;
    let row = (0..image.height())
        .find(|y| lit(mid_x, *y))
        .expect("the top line is drawn");
    let corner = ((first.0 + first.2 / 2.0) * scale).floor() as u32;
    let far = ((last.0 + last.2 / 2.0) * scale).floor() as u32;
    let gaps: Vec<u32> = (corner + 2..far).filter(|x| !lit(*x, row)).collect();
    assert!(
        gaps.is_empty(),
        "seams in the top line at device columns {gaps:?}"
    );
    // A light line at 2x is two device rows, the rows above and below it dark.
    assert!(lit(mid_x, row + 1) && !lit(mid_x, row + 2) && !lit(mid_x, row - 1));
}

#[test]
#[ignore = "writes stills; run by name"]
fn box_lines_stills() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "box-lines-stills");
    let mut gate = common::kit_headless();
    let window = gate
        .open("vulpine · box lines", W * 2.0, H * 1.4, |_, cx| {
            cx.new(|_| Stage {
                frames: vec![&LIGHT, &HEAVY, &DOUBLE],
                font_too: true,
            })
        })
        .expect("the stage opens headless");
    gate.draw(window.into()).unwrap();
    save_png(
        &dir,
        "box-lines-font-vs-rects.png",
        &gate.capture(window.into()).unwrap(),
    )
    .unwrap();
    eprintln!("box lines stills: {}", dir.display());
}

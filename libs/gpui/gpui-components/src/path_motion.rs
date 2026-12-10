//! vulpine-gpui-motion's paths painted in GPUI: the seven-shape thinking mark, the wavy indeterminate bar and a vector
//! mark written on, each a canvas that asks for the next frame only while it moves.
//!
//! The motion is vulpine-gpui-motion's ([`vulpine_gpui_motion::morph`], [`vulpine_gpui_motion::write`]), pure and std only; this file only
//! turns its cubics and commands into `gpui::Path`s. The host owns the clock: it passes the seconds (or the write's
//! progress) each frame, and the canvas asks for the next frame while the host says it moves
//! ([`vulpine_gpui_motion::morph::Thinking::wants_frame`], [`vulpine_gpui_motion::write::Write::wants_frame`]), so a mark at rest
//! (not thinking, written, Reduce Motion) draws once and asks for nothing.

use std::rc::Rc;

use gpui::{
    canvas, point, px, Bounds, IntoElement, Path, PathBuilder, Pixels, Point, Rgba, Styled, Window,
};
use morph::{Cubic, Indeterminate, Thinking};
use vulpine_gpui_motion::{morph, write};
use write::{Cmd, Write, Writing};

/// The unit box laid on the largest square centred in `bounds`.
fn unit_to(bounds: Bounds<Pixels>) -> impl Fn(morph::Point) -> Point<Pixels> {
    let side = bounds.size.width.min(bounds.size.height);
    let origin = bounds.center() - point(side / 2.0, side / 2.0);
    move |p: morph::Point| origin + point(side * p.x, side * p.y)
}

/// A closed outline of cubics as a path, its points mapped by `to`.
pub fn cubics_path(
    cubics: &[Cubic],
    to: impl Fn(morph::Point) -> Point<Pixels>,
    mut builder: PathBuilder,
) -> Option<Path<Pixels>> {
    let first = cubics.first()?;
    builder.move_to(to(first.p0));
    for c in cubics {
        builder.cubic_bezier_to(to(c.p1), to(c.c0), to(c.c1));
    }
    builder.close();
    builder.build().ok()
}

/// A morph outline (the unit box) filled in `color` in the largest square of `bounds`, turned `turn` radians.
pub fn paint_shape(
    window: &mut Window,
    cubics: &[Cubic],
    turn: f32,
    bounds: Bounds<Pixels>,
    color: Rgba,
) {
    let (s, c) = turn.sin_cos();
    let place = unit_to(bounds);
    let turned = |p: morph::Point| {
        let (dx, dy) = (p.x - 0.5, p.y - 0.5);
        place(morph::Point::new(
            0.5 + dx * c - dy * s,
            0.5 + dx * s + dy * c,
        ))
    };
    if let Some(path) = cubics_path(cubics, turned, PathBuilder::fill()) {
        window.paint_path(path, color);
    }
}

/// The thinking mark: the form `seconds` into thinking (the first shape, still, when not thinking or under Reduce
/// Motion), filling its box; it asks for the next frame only while `thinking` and motion is allowed.
pub fn thinking_mark(
    form: Rc<Thinking>,
    seconds: f32,
    thinking: bool,
    reduce_motion: bool,
    color: Rgba,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let moving = Thinking::wants_frame(thinking, reduce_motion);
            let (outline, turn) = form.at(if moving { seconds } else { 0.0 }, !moving);
            paint_shape(window, &outline, turn, bounds, color);
            if moving {
                window.request_animation_frame();
            }
        },
    )
    .size_full()
}

/// A path's commands as a GPUI path, its points mapped by `to`.
pub fn cmds_path(
    cmds: &[Cmd],
    to: impl Fn(write::Point) -> Point<Pixels>,
    mut builder: PathBuilder,
) -> Option<Path<Pixels>> {
    let mut drew = false;
    for cmd in cmds {
        match *cmd {
            Cmd::Move(p) => builder.move_to(to(p)),
            Cmd::Line(p) => {
                builder.line_to(to(p));
                drew = true;
            }
            Cmd::Quad { c, to: end } => {
                builder.curve_to(to(end), to(c));
                drew = true;
            }
            Cmd::Cubic { c1, c2, to: end } => {
                builder.cubic_bezier_to(to(end), to(c1), to(c2));
                drew = true;
            }
            Cmd::Close => builder.close(),
        }
    }
    if drew {
        builder.build().ok()
    } else {
        None
    }
}

/// What a written mark is drawn in: each path's fill (the last one repeats for any path past the list), the pen's
/// color and width (points).
#[derive(Clone, Debug, PartialEq)]
pub struct WriteInk {
    pub fills: Vec<Rgba>,
    pub pen: Rgba,
    pub pen_width: f32,
}

/// Where a writing's own units (`view_box`: x, y, width, height) land in `bounds` (fitted, centred).
fn view_to(
    view_box: (f32, f32, f32, f32),
    bounds: Bounds<Pixels>,
) -> impl Fn(write::Point) -> Point<Pixels> {
    let (vx, vy, vw, vh) = view_box;
    let (bw, bh) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let k = (bw / vw.max(1e-3)).min(bh / vh.max(1e-3));
    let (ox, oy) = (
        f32::from(bounds.origin.x) + (bw - vw * k) / 2.0,
        f32::from(bounds.origin.y) + (bh - vh * k) / 2.0,
    );
    move |p: write::Point| point(px(ox + (p.x - vx) * k), px(oy + (p.y - vy) * k))
}

/// One frame of a write: each path's fill at its opacity, then its partial stroke.
pub fn paint_write(
    window: &mut Window,
    writing: &Writing,
    write: &Write,
    view_box: (f32, f32, f32, f32),
    bounds: Bounds<Pixels>,
    ink: &WriteInk,
) {
    let place = view_to(view_box, bounds);
    let spans = writing.frame(write);
    for span in &spans {
        if span.fill <= 0.0 {
            continue;
        }
        let Some(fill) = ink.fills.get(span.path).or(ink.fills.last()).copied() else {
            continue;
        };
        let cmds = &writing.paths()[span.path].cmds;
        if let Some(path) = cmds_path(cmds, &place, PathBuilder::fill()) {
            window.paint_path(
                path,
                Rgba {
                    a: fill.a * span.fill,
                    ..fill
                },
            );
        }
    }
    for span in &spans {
        if span.stroke.is_empty() || span.stroke_opacity <= 0.0 {
            continue;
        }
        if let Some(path) = cmds_path(&span.stroke, &place, PathBuilder::stroke(px(ink.pen_width)))
        {
            window.paint_path(
                path,
                Rgba {
                    a: ink.pen.a * span.stroke_opacity,
                    ..ink.pen
                },
            );
        }
    }
}

/// A writing drawn at `write`'s progress, fitted into its box; it asks for the next frame while the write moves.
pub fn written(
    writing: Rc<Writing>,
    write: Write,
    view_box: (f32, f32, f32, f32),
    ink: Rc<WriteInk>,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            paint_write(window, &writing, &write, view_box, bounds, &ink);
            if write.wants_frame() {
                window.request_animation_frame();
            }
        },
    )
    .size_full()
}

/// The wavy indeterminate bar `seconds` in while `busy`: the track in `track`, the moving segment waving in `ink`,
/// `width` points thick; under Reduce Motion a still, straight segment; not busy, the track alone. It asks for the next
/// frame only while busy and motion is allowed, so a bar at rest asks for nothing.
pub fn wavy_bar(
    seconds: f32,
    busy: bool,
    reduce_motion: bool,
    ink: Rgba,
    track: Rgba,
    width: f32,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let w = f32::from(bounds.size.width);
            let (x0, y0) = (f32::from(bounds.origin.x), f32::from(bounds.center().y));
            let bar = Indeterminate::default();
            let (from, to) = bar.segment(seconds, reduce_motion);
            let phase = Indeterminate::phase(seconds, reduce_motion);
            let line = |a: f32, b: f32, amp: f32| morph::wavy(w, a, b, amp, 28.0, phase, 2.0);
            let gap = (2.0 * width / w.max(1.0)).min(0.1);
            let amp = if reduce_motion { 0.0 } else { width * 0.75 };
            let spans: Vec<(f32, f32, f32, Rgba)> = if busy {
                vec![
                    (0.0, from - gap, 0.0, track),
                    (to + gap, 1.0, 0.0, track),
                    (from, to, amp, ink),
                ]
            } else {
                vec![(0.0, 1.0, 0.0, track)]
            };
            for (a, b, amp, color) in spans {
                let points = line(a, b, amp);
                let Some(first) = points.first() else {
                    continue;
                };
                let mut path = PathBuilder::stroke(px(width));
                path.move_to(point(px(x0 + first.x), px(y0 + first.y)));
                for p in &points[1..] {
                    path.line_to(point(px(x0 + p.x), px(y0 + p.y)));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
            if busy && !reduce_motion {
                window.request_animation_frame();
            }
        },
    )
    .size_full()
}

#[cfg(test)]
#[path = "path_motion_tests.rs"]
mod tests;

//! [`InteractivePlot`]: a line [`Plot`] of long live series the pointer can read and zoom, the
//! plot sibling of [`super::interact::InteractiveSpark`] on the same pure state ([`Interact`]). Each line is a
//! [`Stream`] drawn through [`Stream::series`] at the plot's pixel width, so a zoom reads the stream's min/max pyramid
//! and every peak survives at any width, whatever the stream's length.
//!
//! - hover snaps a crosshair to the nearest drawn point of the nearest line ([`snap_point`]) and says it in a tooltip;
//! - Command or Control with the wheel (or a pinch) zooms around the pointer, on whole units of x; a plain wheel is the
//!   page's and scrolls it;
//! - a drag brushes a span that maps through the x range drawn ([`super::interact::brushed`] over the window shown)
//!   and becomes the
//!   window when the button comes up, also outside the plot; a double click shows everything.
//! - Tab reaches the plot. Left/Right read adjacent visible points, Home/End the ends,
//!   Up/Down zoom around the reading, and Escape clears the inspection.
//!
//! No animation: a zoom or a brush jumps, nothing asks a frame at rest. Library-shaped: numbers, colors and words in.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, px, App, Bounds, ElementId, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement, PinchEvent, Pixels, Rgba, ScrollDelta,
    ScrollEvent, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::interact::{
    nearest_by, tooltip_at, wheel_lines, Interact, InteractInk, PX_PER_LINE, ZOOM_STEP,
};
use super::{chart, Chart};
use crate::plot::stream::Stream;
use crate::plot::{Guide, Plot};
use vulpine_gpui_components::focus_ring::Ringed;
use vulpine_gpui_components::look::Figure;
use vulpine_gpui_components::theme;
use vulpine_gpui_looks::paint::PaintMode;

#[path = "plot_loupe.rs"]
mod loupe;

/// One line of the plot: a stream, its color and its stroke width (px).
#[derive(Clone, Debug)]
pub struct StreamLine {
    pub stream: Arc<Stream>,
    pub color: Rgba,
    pub width: f32,
}

impl StreamLine {
    pub fn new(stream: Arc<Stream>, color: Rgba) -> StreamLine {
        StreamLine {
            stream,
            color,
            width: 1.5,
        }
    }
}

/// The drawn point nearest `pointer` (px): for each line the point nearest in x, then the line whose point is
/// nearest the pointer. (line, point) in `lines` (each line's points in px, ascending x). None with no points or a
/// pointer that is not a number.
pub fn snap_point(lines: &[Vec<(f32, f32)>], pointer: (f32, f32)) -> Option<(usize, usize)> {
    if !(pointer.0.is_finite() && pointer.1.is_finite()) {
        return None;
    }
    let mut best: Option<(f32, usize, usize)> = None;
    for (k, points) in lines.iter().enumerate() {
        let Some(i) = nearest_by(points, pointer.0, |p| p.0) else {
            continue;
        };
        // A vertical stroke can contain both bucket extrema. Keep the nearest
        // x rule, then use height to disambiguate readings in that column.
        let x = points[i].0;
        let first = points[..i].partition_point(|p| p.0 < x);
        for (j, &(_, y)) in points
            .iter()
            .enumerate()
            .skip(first)
            .take_while(|(_, p)| p.0 == x)
        {
            let d = (x - pointer.0).powi(2) + (y - pointer.1).powi(2);
            if d.is_finite() && best.is_none_or(|(b, _, _)| d < b) {
                best = Some((d, k, j));
            }
        }
    }
    best.map(|(_, k, i)| (k, i))
}

/// The x of everything the lines hold (the first to the last sample of any line).
pub fn full_x(lines: &[StreamLine]) -> Option<(f64, f64)> {
    lines
        .iter()
        .filter_map(|l| l.stream.x_range())
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// The inspection frame: one set of extrema per input line, even across gaps.
/// Only paint splits that line into strokes, never pointer selection.
pub fn framed(
    lines: &[StreamLine],
    window: (f64, f64),
    width_px: f32,
    y: (f32, f32),
    guides: &[Guide],
) -> Plot {
    Plot {
        x: (0.0, (window.1 - window.0) as f32),
        y,
        series: lines
            .iter()
            .map(|l| l.stream.series(window, width_px, l.color, l.width))
            .collect(),
        guides: guides.to_vec(),
        marks: Vec::new(),
    }
}

/// Each series of `plot` in px across a `w` x `h` box.
pub fn points_px(plot: &Plot, w: f32, h: f32) -> Vec<Vec<(f32, f32)>> {
    plot.series
        .iter()
        .map(|s| s.points.iter().map(|p| plot.to_px(*p, w, h)).collect())
        .collect()
}

/// A reading in words by default: "25: 1130.0".
pub fn reading_words(x: f64, y: f32) -> String {
    format!("{x:.0}: {y:.1}")
}

/// The window shown in words by default: "showing 25\u{2013}61" (whole units).
pub fn span_words((lo, hi): (f64, f64)) -> String {
    format!("showing {lo:.0}\u{2013}{hi:.0}")
}

/// A plot of long series the pointer can read and zoom (see the module).
#[derive(IntoElement)]
pub struct InteractivePlot {
    pub id: SharedString,
    pub name: SharedString,
    pub says: String,
    pub look: PaintMode,
    pub lines: Vec<StreamLine>,
    /// The y range drawn, bottom to top.
    pub y: (f32, f32),
    pub guides: Vec<Guide>,
    /// A reading in words (the tooltip's text): its x and y.
    pub word: fn(f64, f32) -> String,
    /// The window shown in words, while zoomed ("showing readings 25\u{2013}61").
    pub span: fn((f64, f64)) -> String,
    pub ink: InteractInk,
    /// The narrowest window, in units of x.
    pub min_span: f64,
}

impl InteractivePlot {
    pub fn new(
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        says: impl Into<String>,
        look: PaintMode,
        lines: Vec<StreamLine>,
        y: (f32, f32),
        ink: InteractInk,
    ) -> Self {
        InteractivePlot {
            id: id.into(),
            name: name.into(),
            says: says.into(),
            look,
            lines,
            y,
            guides: Vec::new(),
            word: reading_words,
            span: span_words,
            ink,
            min_span: 4.0,
        }
    }

    /// A reading in words (the tooltip's text), from its x and y.
    pub fn word(mut self, word: fn(f64, f32) -> String) -> Self {
        self.word = word;
        self
    }

    /// The window shown in words, while zoomed.
    pub fn span(mut self, span: fn((f64, f64)) -> String) -> Self {
        self.span = span;
        self
    }

    pub fn guide(mut self, guide: Guide) -> Self {
        self.guides.push(guide);
        self
    }
}

/// The window state: the pure half, the hovered point (line, point drawn) and where the plot was last laid out.
struct Held {
    interact: Interact,
    // The pointer is stable; a decimated point index is not. Re-snap when
    // updates, zoom or resize change which extrema survive.
    pointer: Option<(f32, f32)>,
    focus: gpui::FocusHandle,
    selected: Option<(f64, f32)>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl Held {
    fn key(&mut self, key: &str, lines: &[StreamLine], min_span: f64) -> bool {
        let Some(full) = full_x(lines) else {
            return false;
        };
        let (lo, hi) = self.interact.window(full);
        match key {
            "escape" => {
                let reset = self.interact.reset();
                if self.selected.is_none() && self.pointer.is_none() && !reset {
                    return false;
                }
                self.selected = None;
            }
            "up" | "down" => {
                let anchor = self
                    .selected
                    .filter(|_| hi > lo)
                    .map_or(0.5, |(x, _)| ((x - lo) / (hi - lo)) as f32);
                let delta = if key == "up" { -5. } else { 10. };
                self.interact.wheel(full, delta, anchor, min_span);
            }
            "left" | "right" | "home" | "end" => {
                let Some(bounds) = self.bounds.get() else {
                    return false;
                };
                // Walk the same extrema as paint, not every raw reading. Use
                // height to order coincident timestamps across series.
                let width = f32::from(bounds.size.width);
                let points = lines
                    .iter()
                    .flat_map(|line| line.stream.decimate_px((lo, hi), width, 2.));
                let forward = matches!(key, "home" | "right");
                let from = self.selected.filter(|_| matches!(key, "left" | "right"));
                let order = |a: &(f64, f32), b: &(f64, f32)| {
                    let cmp = a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1));
                    if forward {
                        cmp
                    } else {
                        cmp.reverse()
                    }
                };
                self.selected = points
                    .filter(|p| from.is_none_or(|start| order(p, &start).is_gt()))
                    .min_by(order)
                    .or(from);
            }
            _ => return false,
        }
        self.pointer = None;
        true
    }

    fn release(&mut self, full: (f64, f64), min_span: f64, cx: &mut gpui::Context<Self>) {
        let w = self.bounds.get().map_or(0.0, |b| f32::from(b.size.width));
        if self.interact.release(full, w, min_span) {
            cx.notify();
        }
    }

    fn local(&self, at: gpui::Point<Pixels>) -> Option<((f32, f32), (f32, f32))> {
        let b = self.bounds.get()?;
        if !b.contains(&at) {
            return None;
        }
        Some((
            (f32::from(at.x - b.origin.x), f32::from(at.y - b.origin.y)),
            (f32::from(b.size.width), f32::from(b.size.height)),
        ))
    }
}

impl gpui::RenderOnce for InteractivePlot {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let held = window.use_keyed_state(
            ElementId::Name(format!("{}-interact", self.id).into()),
            cx,
            |_, cx| Held {
                interact: Interact::default(),
                pointer: None,
                focus: cx.focus_handle().tab_stop(true),
                selected: None,
                bounds: Rc::default(),
            },
        );
        let (interact, pointer, bounds, focus, selected) = {
            let h = held.read(cx);
            (
                h.interact.clone(),
                h.pointer,
                h.bounds.clone(),
                h.focus.clone(),
                h.selected,
            )
        };
        let full = full_x(&self.lines).unwrap_or((0.0, 1.0));
        let shown = interact.window(full);
        let size = bounds
            .get()
            .map(|b| (f32::from(b.size.width), f32::from(b.size.height)));
        let (w, h) = size.unwrap_or((0.0, 0.0));
        // The decimation needs the width: the paint draws at its own box (`Overlay`), the pointer reads the last laid
        // out one (the same box after the first frame, when nothing is hovered yet).
        let selection = selected.filter(|(x, _)| {
            focus.is_focused(window) && pointer.is_none() && (shown.0..=shown.1).contains(x)
        });
        let hovered = selection
            .map(|(x, y)| {
                let range = (0., (shown.1 - shown.0) as f32);
                (
                    Plot::project(range, self.y, ((x - shown.0) as f32, y), w, h),
                    (x, y),
                )
            })
            .or_else(|| {
                pointer.and_then(|pointer| {
                    let plot = framed(&self.lines, shown, w, self.y, &self.guides);
                    let drawn = points_px(&plot, w, h);
                    let (k, i) = snap_point(&drawn, pointer)?;
                    let at = drawn[k][i];
                    let data = plot.series[k].points[i];
                    Some((at, (shown.0 + f64::from(data.0), data.1)))
                })
            });
        let reading = hovered.map(|(_, (x, y))| (self.word)(x, y));
        let mut says = self.says.clone();
        if interact.view.is_some() {
            says.push_str("; ");
            says.push_str(&(self.span)(shown));
        }
        if let Some(r) = &reading {
            says.push_str(if selection.is_some() {
                "; selected "
            } else {
                "; at the pointer "
            });
            says.push_str(r);
        }
        let ink = self.ink;
        let keys = held.clone();
        let key_lines = self.lines.clone();
        let painted = Overlay {
            lines: self.lines,
            shown,
            y: self.y,
            guides: self.guides,
            hover: hovered.map(|(at, _)| at),
            brush: interact.brush_px(),
            ink,
        };
        let tip = reading.zip(hovered).map(|(text, ((x, y), sample))| {
            if h < 56.
                && let Some(cell) = bounds.get()
            {
                return loupe::readout(&painted, cell, text, sample).into_any_element();
            }
            let tw = text.chars().count() as f32 * 7.0 + 12.0;
            let (left, top) = tooltip_at((x, y), (tw, 18.0), (w, h.max(18.0)));
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .px(px(6.0))
                .rounded(px(3.0))
                .bg(ink.tooltip_ground)
                .text_color(ink.tooltip_text)
                .text_size(px(theme::SIZE_TINY))
                .font_family(theme::MONO)
                .child(SharedString::from(text))
                .into_any_element()
        });
        let (on_move, on_scroll, on_pinch, on_down, on_up, on_up_out, on_leave) = (
            held.clone(),
            held.clone(),
            held.clone(),
            held.clone(),
            held.clone(),
            held.clone(),
            held.clone(),
        );
        let min_span = self.min_span;
        let keep = bounds.clone();
        div()
            .id(ElementId::Name(format!("{}-pointer", self.id).into()))
            .relative()
            .size_full()
            .child(
                chart(self.id.clone(), self.name.clone(), says, self.look, painted)
                    .track_focus(&focus)
                    .ringed(Some(ink.crosshair))
                    .description("Left and right read points. Up and down zoom. Escape resets.")
                    .on_key_down(move |e: &gpui::KeyDownEvent, _, cx| {
                        let m = e.keystroke.modifiers;
                        if m.platform || m.control || m.alt || m.shift {
                            return;
                        }
                        keys.update(cx, |h, cx| {
                            if h.key(&e.keystroke.key, &key_lines, min_span) {
                                cx.notify();
                                cx.stop_propagation();
                            }
                        });
                    })
                    .size_full()
                    .child(
                        canvas(move |b, _, _| keep.set(Some(b)), |_, (), _, _| ())
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                    ),
            )
            .when_some(tip, |el, tip| el.child(tip))
            .on_mouse_move(move |e: &MouseMoveEvent, _, cx| {
                on_move.update(cx, |h, cx| {
                    let changed = match h.local(e.position) {
                        Some((at, _)) => {
                            h.selected = None;
                            let dragged = e.dragging() && h.interact.drag_to(at.0);
                            let moved = h.pointer.replace(at) != Some(at);
                            moved | dragged
                        }
                        None => h.pointer.take().is_some(),
                    };
                    if changed {
                        cx.notify();
                    }
                })
            })
            .on_hover(move |inside, _, cx| {
                if !*inside {
                    on_leave.update(cx, |h, cx| {
                        if h.pointer.take().is_some() {
                            cx.notify();
                        }
                    })
                }
            })
            .on_scroll(move |e: &ScrollEvent, _, cx| {
                let dy = match e.delta {
                    ScrollDelta::Pixels(p) => f32::from(p.y) / PX_PER_LINE,
                    ScrollDelta::Lines(l) => l.y,
                };
                // A plain wheel is the page's: only a held Command or Control zooms (and keeps the scroll).
                let Some(lines) = wheel_lines(dy, &e.modifiers) else {
                    return;
                };
                let zoomed = on_scroll.update(cx, |h, cx| {
                    let ((x, _), (w, _)) = h.local(e.position)?;
                    if h.interact.wheel(full, lines, x / w.max(1.0), min_span) {
                        h.pointer = None;
                        h.selected = None;
                        cx.notify();
                    }
                    Some(())
                });
                if zoomed.is_some() {
                    cx.stop_propagation();
                }
            })
            .on_pinch(move |e: &PinchEvent, _, cx| {
                let lines = -e.delta / ZOOM_STEP as f32;
                on_pinch.update(cx, |h, cx| {
                    if let Some(((x, _), (w, _))) = h.local(e.position)
                        && lines.is_finite()
                        && lines != 0.0
                        && h.interact.wheel(full, lines, x / w.max(1.0), min_span)
                    {
                        h.pointer = None;
                        h.selected = None;
                        cx.notify();
                    }
                });
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
                on_down.update(cx, |h, cx| {
                    window.focus(&h.focus, cx);
                    h.selected = None;
                    if e.click_count >= 2 {
                        if h.interact.reset() {
                            cx.notify();
                        }
                    } else if let Some(((x, _), _)) = h.local(e.position) {
                        h.interact.press(x);
                    }
                })
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                on_up.update(cx, |h, cx| h.release(full, min_span, cx))
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                on_up_out.update(cx, |h, cx| h.release(full, min_span, cx))
            })
    }
}

/// The plot (decimated to the box it paints in), then the brush and the crosshair over it.
#[derive(Clone)]
struct Overlay {
    lines: Vec<StreamLine>,
    shown: (f64, f64),
    y: (f32, f32),
    guides: Vec<Guide>,
    /// The hovered point, px.
    hover: Option<(f32, f32)>,
    brush: Option<(f32, f32)>,
    ink: InteractInk,
}

impl Overlay {
    fn strokes(&self, span: (f64, f64), width: f32) -> Plot {
        if self.lines.iter().all(|l| l.stream.gaps() == 0) {
            return framed(&self.lines, span, width, self.y, &self.guides);
        }
        let mut plot = framed(&[], span, width, self.y, &self.guides);
        plot.series = self
            .lines
            .iter()
            .flat_map(|l| l.stream.runs(span, width, l.color, l.width))
            .collect();
        plot
    }
}

impl Chart for Overlay {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let plot = self.strokes(self.shown, w);
        let mut out = if self.lines.iter().any(|l| l.stream.gaps() > 0) {
            plot.run_shapes(look, w, h)
        } else {
            plot.shapes(look, w, h)
        };
        if let Some((a, b)) = self.brush {
            out.push(Figure::Rect {
                x: a.clamp(0.0, w),
                y: 0.0,
                w: (b.min(w) - a.max(0.0)).max(0.0),
                h,
                color: self.ink.brush,
                radius: 0.0,
            });
        }
        if let Some((x, y)) = self.hover {
            out.push(Figure::Line {
                points: vec![(x, 0.0), (x, h)],
                width: 1.0,
                color: self.ink.crosshair,
                dashed: false,
            });
            out.push(Figure::Dot {
                x,
                y,
                r: 3.0,
                color: self.ink.crosshair,
            });
        }
        out
    }
}

#[cfg(test)]
#[path = "interact_plot_tests.rs"]
mod tests;

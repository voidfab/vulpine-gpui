//! Zoom, brush and a snapping crosshair on a chart, after fission's chart interaction (Apache-2.0; the technique,
//! re-derived here: a wheel zooms the window around the point under the pointer, a drag brushes a span that becomes the
//! window, the crosshair snaps to the nearest sample and its reading sits in a tooltip flipped to stay inside the
//! chart).
//!
//! Two halves:
//!
//! - pure ([`Interact`], [`snap`], [`nearest`], [`zoomed`], [`brushed`], [`whole`], [`wheel_lines`],
//!   [`tooltip_at`]): pointer px in, the window shown and the hovered sample out, every change reported as a bool so a
//!   host notifies only when something it draws changed. The window is kept on whole samples, so a brush or a zoom
//!   maps through exactly the samples drawn;
//! - [`InteractiveSpark`]: a [`Sparkline`] wrapped in the pure half, its state kept in the window under its id.
//!
//! The wheel zooms only with Command or Control held (or a trackpad pinch); a plain wheel scrolls the page the chart
//! sits on. A brush released outside the chart ends where the pointer last was inside it.
//! [`InteractiveSpark::instrument`] opts into a finite lens glide in the flat look.

#[path = "instrument.rs"]
mod instrument;
use instrument::{Glide, Instrument, Lens};
use vulpine_gpui_components::presence;

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, px, App, Bounds, ElementId, InteractiveElement, IntoElement, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, PinchEvent, Pixels, Rgba,
    ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::spark::Sparkline;
use super::{chart, Chart};
use vulpine_gpui_components::look::Figure;
use vulpine_gpui_components::theme;
use vulpine_gpui_looks::paint::PaintMode;

/// How much one wheel line zooms (a tenth of the window).
pub const ZOOM_STEP: f64 = 0.1;
/// Trackpad px that count as one wheel line.
pub const PX_PER_LINE: f32 = 40.0;
/// A drag shorter than this (px) is a click, not a brush.
pub const MIN_BRUSH_PX: f32 = 4.0;
/// The tooltip's distance from the pointer and from the chart's edge (px).
pub const TOOLTIP_OFFSET: f32 = 10.0;
pub const EDGE_INSET: f32 = 2.0;

/// The sample nearest `x` among `xs` (px, ascending): the crosshair's snap. None for no samples or a pointer that is
/// not a number.
pub fn nearest(xs: &[f32], x: f32) -> Option<usize> {
    nearest_by(xs, x, |v| *v)
}

pub(super) fn nearest_by<T>(xs: &[T], x: f32, at: impl Fn(&T) -> f32) -> Option<usize> {
    if xs.is_empty() || !x.is_finite() {
        return None;
    }
    let i = xs.partition_point(|v| at(v) < x);
    match i {
        0 => Some(0),
        i if i == xs.len() => Some(xs.len() - 1),
        // A tie snaps left.
        i => Some(if x - at(&xs[i - 1]) <= at(&xs[i]) - x {
            i - 1
        } else {
            i
        }),
    }
}

/// The sample under `x` px across a `w` px chart drawing samples `lo..=hi` evenly from edge to edge (the spark's
/// own spacing): the crosshair's snap, with no list of positions. None for no samples, a pointer that is not a
/// number or a box with no width.
pub fn snap(x: f32, w: f32, (lo, hi): (usize, usize), n: usize) -> Option<usize> {
    if n == 0 || !(x.is_finite() && w > 0.0) {
        return None;
    }
    let hi = hi.min(n - 1);
    let lo = lo.min(hi);
    let t = f64::from((x / w).clamp(0.0, 1.0));
    Some(lo + (t * (hi - lo) as f64).round() as usize)
}

/// Wheel lines to zoom by for a scroll of `dy` lines (a positive delta scrolls up, which zooms in), only while the
/// zoom modifier is held; none otherwise, and the page scrolls.
pub fn wheel_lines(dy: f32, modifiers: &Modifiers) -> Option<f32> {
    ((modifiers.platform || modifiers.control) && dy.is_finite() && dy != 0.0).then_some(-dy)
}

/// `v` on whole samples inside `full` (rounded ends), at least `least` and at least one sample wide.
pub fn whole(v: (f64, f64), full: (f64, f64), least: f64) -> (f64, f64) {
    let whole = (full.1 - full.0).max(0.0);
    let least = least.ceil().clamp(1.0_f64.min(whole), whole);
    let (mut lo, mut hi) = (v.0.round(), v.1.round());
    if hi - lo < least {
        let mid = ((v.0 + v.1) / 2.0).round();
        lo = (mid - (least / 2.0).floor()).max(full.0);
        hi = lo + least;
    }
    let span = (hi - lo).min(whole);
    let lo = lo.clamp(full.0, full.1 - span);
    (lo, lo + span)
}

/// The window `view` (inside `full`) after `lines` wheel lines around `focus` (the pointer's share across the
/// chart, 0..1); positive lines zoom out. Never narrower than `min_span`, never outside `full`.
pub fn zoomed(
    view: (f64, f64),
    full: (f64, f64),
    lines: f32,
    focus: f32,
    min_span: f64,
) -> (f64, f64) {
    let whole = full.1 - full.0;
    if !(whole.is_finite() && whole > 0.0 && lines.is_finite()) {
        return full;
    }
    let span = (view.1 - view.0).clamp(0.0, whole);
    let next = (span * (1.0 + f64::from(lines) * ZOOM_STEP)).clamp(min_span.min(whole), whole);
    let focus = f64::from(focus.clamp(0.0, 1.0));
    let pivot = view.0 + span * focus;
    let lo = (pivot - next * focus).clamp(full.0, full.1 - next);
    (lo, lo + next)
}

/// The data span a brush from `from` to `to` (px, either order) covers across a `w` px chart showing `view`; none
/// for a brush under [`MIN_BRUSH_PX`] (a click).
pub fn brushed(view: (f64, f64), w: f32, from: f32, to: f32) -> Option<(f64, f64)> {
    if !(w > 0.0 && from.is_finite() && to.is_finite()) || (to - from).abs() < MIN_BRUSH_PX {
        return None;
    }
    let at = |x: f32| view.0 + (view.1 - view.0) * (f64::from(x) / f64::from(w)).clamp(0.0, 1.0);
    let (a, b) = (at(from.min(to)), at(from.max(to)));
    Some((a, b))
}

/// Where a `size` tooltip's top-left goes for a pointer at `pointer` in an `area` box: right of and below the
/// pointer, flipped left or up when it would cross the edge, never past the top-left.
pub fn tooltip_at(pointer: (f32, f32), size: (f32, f32), area: (f32, f32)) -> (f32, f32) {
    let mut left = pointer.0 + TOOLTIP_OFFSET;
    if left + size.0 > area.0 - EDGE_INSET {
        left = pointer.0 - TOOLTIP_OFFSET - size.0;
    }
    let mut top = pointer.1 + TOOLTIP_OFFSET;
    if top + size.1 > area.1 - EDGE_INSET {
        top = pointer.1 - TOOLTIP_OFFSET - size.1;
    }
    (left.max(EDGE_INSET), top.max(EDGE_INSET))
}

/// What the pointer has done to a chart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Interact {
    /// The window shown (data x); none: everything.
    pub view: Option<(f64, f64)>,
    /// The sample under the crosshair.
    pub hover: Option<usize>,
    /// A press and where the drag has reached (px), while the button is down.
    pub brush: Option<(f32, f32)>,
}

impl Interact {
    /// The window shown inside `full`.
    pub fn window(&self, full: (f64, f64)) -> (f64, f64) {
        self.view.unwrap_or(full)
    }

    /// The crosshair on sample `i` (or off); whether that changed what is drawn.
    pub fn hover(&mut self, i: Option<usize>) -> bool {
        let changed = self.hover != i;
        self.hover = i;
        changed
    }

    /// The button went down at `x` px.
    pub fn press(&mut self, x: f32) -> bool {
        self.brush = Some((x, x));
        false
    }

    /// The drag reached `x` px; whether the brush drawn changed.
    pub fn drag_to(&mut self, x: f32) -> bool {
        match &mut self.brush {
            Some((_, to)) if *to != x => {
                *to = x;
                true
            }
            _ => false,
        }
    }

    /// The button came up across a `w` px chart: a brush becomes the window, on whole samples and at least
    /// `min_span` wide. A brush whose pointer left the chart ends where it last was inside (`drag_to` is only told
    /// inside). Whether anything drawn changed.
    pub fn release(&mut self, full: (f64, f64), w: f32, min_span: f64) -> bool {
        let Some((from, to)) = self.brush.take() else {
            return false;
        };
        let drawn = (to - from).abs() >= MIN_BRUSH_PX;
        if let Some(span) = brushed(self.window(full), w, from, to) {
            return self.show(whole(span, full, min_span), full) || drawn;
        }
        drawn
    }

    /// `lines` wheel lines at `focus` (0..1 across the chart); whether the window changed. The window stays on
    /// whole samples, and a line always moves it by at least one sample until it reaches `min_span` or everything.
    pub fn wheel(&mut self, full: (f64, f64), lines: f32, focus: f32, min_span: f64) -> bool {
        let now = self.window(full);
        let mut next = whole(zoomed(now, full, lines, focus, min_span), full, min_span);
        if next == now && lines != 0.0 {
            let span = (now.1 - now.0) + if lines < 0.0 { -1.0 } else { 1.0 };
            let focus = f64::from(focus.clamp(0.0, 1.0));
            let lo = now.0 + (now.1 - now.0) * focus - span * focus;
            next = whole((lo, lo + span), full, min_span);
        }
        self.show(next, full)
    }

    fn show(&mut self, next: (f64, f64), full: (f64, f64)) -> bool {
        let next = (next != full).then_some(next);
        let changed = next != self.view;
        self.view = next;
        changed
    }

    /// Back to everything, cancelling any unfinished drag.
    pub fn reset(&mut self) -> bool {
        let brushed = self.brush.take().is_some();
        self.view.take().is_some() || brushed
    }

    /// The brush drawn (px, left to right), while one is being dragged.
    pub fn brush_px(&self) -> Option<(f32, f32)> {
        self.brush
            .filter(|(a, b)| (b - a).abs() >= MIN_BRUSH_PX)
            .map(|(a, b)| (a.min(b), a.max(b)))
    }
}

/// The colors the interaction draws with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InteractInk {
    pub crosshair: Rgba,
    pub brush: Rgba,
    pub tooltip_ground: Rgba,
    pub tooltip_text: Rgba,
}

impl InteractInk {
    /// A tile's inks: the plain value ink for the crosshair and the tooltip's words, the chart line faint under a
    /// brush, the card under the tooltip.
    pub fn of(tile: &crate::tile::TileInk) -> InteractInk {
        InteractInk {
            crosshair: tile.value,
            brush: vulpine_gpui_components::look::with_alpha(tile.accent, 0.18),
            tooltip_ground: tile.card,
            tooltip_text: tile.value,
        }
    }
}

/// The samples `lo..=hi` of a series of `n` that a window shows (at least two when there are two).
pub fn shown(window: (f64, f64), n: usize) -> (usize, usize) {
    if n == 0 {
        return (0, 0);
    }
    let last = n - 1;
    let lo = (window.0.floor().max(0.0) as usize).min(last);
    let hi = (window.1.ceil().max(0.0) as usize).clamp(lo, last);
    if hi == lo && last > 0 {
        return if hi == last {
            (last - 1, last)
        } else {
            (lo, lo + 1)
        };
    }
    (lo, hi)
}

/// A sparkline the pointer can read and zoom: hover snaps a crosshair to the nearest reading and says it in a
/// tooltip, the wheel zooms around the pointer, a drag brushes a span into view, a double click shows everything.
#[derive(IntoElement)]
pub struct InteractiveSpark {
    pub id: SharedString,
    pub name: SharedString,
    pub says: String,
    pub look: PaintMode,
    pub spark: Sparkline,
    /// A reading in words (the tooltip's text).
    pub word: fn(f32) -> String,
    pub ink: InteractInk,
    /// The narrowest window, in samples.
    pub min_span: f64,
}

/// The window state: the pure half and where the chart was last laid out.
struct Held {
    interact: Interact,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    glide: Cell<Option<Glide>>,
}

impl Held {
    fn release(&mut self, full: (f64, f64), min_span: f64, cx: &mut gpui::Context<Self>) {
        let w = self.bounds.get().map_or(0.0, |b| f32::from(b.size.width));
        if self.interact.release(full, w, min_span) {
            cx.notify();
        }
    }
}

impl InteractiveSpark {
    pub fn new(
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        says: impl Into<String>,
        look: PaintMode,
        spark: Sparkline,
        word: fn(f32) -> String,
        ink: InteractInk,
    ) -> Self {
        InteractiveSpark {
            id: id.into(),
            name: name.into(),
            says: says.into(),
            look,
            spark,
            word,
            ink,
            min_span: 4.0,
        }
    }
}

/// Where the sample `i` of `lo..=hi` falls across `w` px (the spark's own spacing).
fn sample_x(i: usize, (lo, hi): (usize, usize), w: f32) -> f32 {
    if hi <= lo {
        w / 2.0
    } else {
        w * (i - lo) as f32 / (hi - lo) as f32
    }
}

/// The pointer's x across the chart's laid-out box, when it is inside it.
pub(super) fn local_x(
    bounds: &Cell<Option<Bounds<Pixels>>>,
    at: gpui::Point<Pixels>,
) -> Option<(f32, f32)> {
    let b = bounds.get()?;
    if !b.contains(&at) {
        return None;
    }
    Some((f32::from(at.x - b.origin.x), f32::from(b.size.width)))
}

impl gpui::RenderOnce for InteractiveSpark {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.draw(false, true, window, cx)
    }
}

#[derive(IntoElement)]
struct Reader(InteractiveSpark, bool);

impl gpui::RenderOnce for Reader {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.0.draw(true, self.1, window, cx)
    }
}

impl InteractiveSpark {
    /// An illuminated cursor and pointer-anchored zoom. Only paint is animated:
    /// the named reading and the brush always use real sample indices.
    pub fn instrument(self, reduced: bool) -> impl IntoElement {
        Reader(self, reduced)
    }

    fn draw(
        self,
        enhanced: bool,
        reduced: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement {
        let held = window.use_keyed_state(
            ElementId::Name(format!("{}-interact", self.id).into()),
            cx,
            |_, _| Held {
                interact: Interact::default(),
                bounds: Rc::default(),
                glide: Cell::new(None),
            },
        );
        let (interact, bounds) = {
            let h = held.read(cx);
            (h.interact.clone(), h.bounds.clone())
        };
        let n = self.spark.values.len();
        let full = (0.0, n.saturating_sub(1) as f64);
        let (lo, hi) = shown(interact.window(full), n);
        let hover = interact
            .hover
            .filter(|i| (lo..=hi).contains(i))
            .and_then(|i| self.spark.values.get(i).map(|v| (i, *v)));
        let reading = hover.map(|(_, v)| (self.word)(v));
        let mut says = self.says.clone();
        if interact.view.is_some() && n > 0 {
            says.push_str(&format!(
                "; showing readings {}\u{2013}{} of {n}",
                lo + 1,
                hi + 1
            ));
        }
        if let Some(r) = &reading {
            says.push_str(&format!("; at the pointer {r}"));
        }
        let lens = if enhanced && self.look == PaintMode::Flat && n > 1 {
            let target = Lens {
                span: (lo as f32, hi as f32),
                cursor: hover.map(|(i, _)| i as f32),
            };
            let cell = &held.read(cx).glide;
            let mut glide = cell
                .get()
                .filter(|g| g.fits(n))
                .unwrap_or_else(|| Glide::landed(target));
            let (pose, moving) = glide.update(
                target,
                presence::clock_secs(),
                reduced || presence::lands_at_once(cx),
            );
            cell.set(Some(glide));
            if moving {
                window.request_animation_frame();
            }
            Some(pose)
        } else {
            held.read(cx).glide.set(None);
            None
        };
        // Keep all samples for the fractional edges of a moving lens.
        let Sparkline {
            values,
            range,
            line,
            area,
            guide,
        } = self.spark;
        let values = if lens.is_some() || (lo == 0 && hi + 1 >= values.len()) {
            values
        } else {
            values.get(lo..=hi).map_or_else(Vec::new, <[f32]>::to_vec)
        };
        let (look, ink, brush) = (self.look, self.ink, interact.brush_px());
        let painted = Overlay {
            spark: Sparkline {
                values,
                range,
                line,
                area,
                guide,
            },
            hover: hover.map(|(i, v)| (if lens.is_some() { i } else { i - lo }, v)),
            brush,
            ink,
        };
        let size = bounds
            .get()
            .map(|b| (f32::from(b.size.width), f32::from(b.size.height)));
        // Never label an in-flight cursor with a sample it hasn't reached.
        let tip_reading = lens
            .and_then(|l| l.cursor)
            .and_then(|at| painted.spark.values.get(at.round() as usize))
            .map(|v| (self.word)(*v))
            .or(reading);
        let tip = tip_reading
            .zip(hover)
            .zip(size)
            .map(|((text, (i, _)), (w, h))| {
                let focus = lens
                    .and_then(|l| l.focus(&painted.spark, w, h))
                    .unwrap_or_else(|| (sample_x(i, (lo, hi), w), h / 2.));
                let tw = text.chars().count() as f32 * 7.0 + 12.0;
                let (left, top) = tooltip_at(focus, (tw, 18.0), (w, h.max(18.0)));
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .px(px(6.0))
                    .rounded(px(3.0))
                    .when(lens.is_some(), |tip| {
                        tip.border_1().border_color(ink.crosshair)
                    })
                    .bg(ink.tooltip_ground)
                    .text_color(ink.tooltip_text)
                    .text_size(px(theme::SIZE_TINY))
                    .font_family(theme::MONO)
                    .child(SharedString::from(text))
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
                chart(
                    self.id.clone(),
                    self.name.clone(),
                    says,
                    look,
                    Instrument {
                        overlay: painted,
                        lens,
                    },
                )
                .size_full()
                .child(
                    canvas(move |b, _, _| keep.set(Some(b)), |_, (), _, _| ())
                        // Over the spark's own box: an absolute child with no inset sits after it.
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                ),
            )
            .when_some(tip, |el, tip| el.child(tip))
            .on_mouse_move(move |e: &MouseMoveEvent, _, cx| {
                on_move.update(cx, |h, cx| {
                    let changed = match local_x(&h.bounds, e.position) {
                        Some((x, w)) => {
                            let i = snap(x, w, (lo, hi), n);
                            let dragged = e.dragging() && h.interact.drag_to(x);
                            h.interact.hover(i) | dragged
                        }
                        None => h.interact.hover(None),
                    };
                    if changed {
                        cx.notify();
                    }
                })
            })
            .on_hover(move |inside, _, cx| {
                if !*inside {
                    on_leave.update(cx, |h, cx| {
                        if h.interact.hover(None) {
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
                    let (x, w) = local_x(&h.bounds, e.position)?;
                    if h.interact.wheel(full, lines, x / w.max(1.0), min_span) {
                        cx.notify();
                    }
                    Some(())
                });
                if zoomed.is_some() {
                    cx.stop_propagation();
                }
            })
            .on_pinch(move |e: &PinchEvent, _, cx| {
                // A pinch of 0.1 is one wheel line in.
                let lines = -e.delta / ZOOM_STEP as f32;
                on_pinch.update(cx, |h, cx| {
                    if let Some((x, w)) = local_x(&h.bounds, e.position)
                        && lines.is_finite()
                        && lines != 0.0
                        && h.interact.wheel(full, lines, x / w.max(1.0), min_span)
                    {
                        cx.notify();
                    }
                });
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, _, cx| {
                on_down.update(cx, |h, cx| {
                    if e.click_count >= 2 {
                        if h.interact.reset() {
                            cx.notify();
                        }
                    } else if let Some((x, _)) = local_x(&h.bounds, e.position) {
                        h.interact.press(x);
                    }
                })
            })
            .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                on_up.update(cx, |h, cx| h.release(full, min_span, cx))
            })
            // Released outside the chart (GPUI tells `on_mouse_up` only inside it): the brush ends where the pointer
            // last was inside, and is never left drawn.
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                on_up_out.update(cx, |h, cx| h.release(full, min_span, cx))
            })
    }
}

/// The spark, then the brush and the crosshair over it.
#[derive(Clone)]
struct Overlay {
    spark: Sparkline,
    /// The hovered sample's place in the shown values and its value.
    hover: Option<(usize, f32)>,
    brush: Option<(f32, f32)>,
    ink: InteractInk,
}

impl Chart for Overlay {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let mut out = self.spark.shapes(look, w, h);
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
        if let Some((j, _)) = self.hover {
            let (x, y) = self.spark.to_px(j, w, h);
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
#[path = "interact_tests.rs"]
mod tests;

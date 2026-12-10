//! The focus trail: on a keyboard move of the focus, a tapered blaze from the old focus ring to the new one, half a
//! second, then nothing.
//!
//! The technique is after ghostty-shaders' `cursor_blaze` (no licence, so nothing is carried: re-derived here as plain
//! geometry): a quad from the new box's edge to the old box's, as wide as the new box (held to its shorter side) at the
//! head and narrowed to a tenth at the tail,
//! whose tail runs in to the head while it fades; none for a move under 1.5 times the new box's shorter side (a UI
//! control, not ghostty's text cell, so a step to the next tile or the next row's switch still blazes).
//!
//! It is built in every kit (no feature) and inert until a window attaches a trail: the settings group's controls are
//! always wrapped in [`spot`], and in a window with no trail a spot pushes no id, keeps the control's layout and focus
//! handle and forwards its paint, so the control is as it was.
//!
//! - [`Trail`]: the pure state: which spot holds the focus and where, when it moved, and the [`Blaze`] at a time.
//!   [`Trail::wants_frame`] is false once the blaze has burnt out (`t >= 1`), for a short move, under Reduce Motion and
//!   at rest: the trail asks for no frame of its own between moves.
//! - [`FocusTrail`]: the trail a window holds, on a clock (an `Instant`, or a pinned time for a gate or a reel), opted
//!   in per window ([`FocusTrail::attach`]): a window that attaches none draws and changes nothing.
//! - [`spot`]: a focusable control that reports its box to its window's trail while the keyboard holds the focus. It
//!   gives the control a focus handle of its own (a tab stop) only in a window with a trail; elsewhere it is the
//!   control as it was.
//! - [`layer`]: the blaze, painted over a window's content; it asks for the next frame only while the blaze burns.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::{Rc, Weak};
use std::time::Instant;

use gpui::{
    canvas, point, px, AnyElement, App, Bounds, Element, ElementId, FocusHandle, Global,
    GlobalElementId, InspectorElementId, InteractiveElement, IntoElement, LayoutId, PathBuilder,
    Pixels, Rgba, Styled, Window, WindowId,
};

/// How long a blaze burns, seconds.
pub const DURATION: f32 = 0.5;
/// A move shorter than this many times the new box's shorter side draws no blaze.
pub const DRAW_THRESHOLD: f32 = 1.5;
/// The blaze's width at the old box, as a share of its width at the new one.
pub const TAPER: f32 = 0.1;

/// A box in window points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn centre(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// How far from the centre the box's edge is along the unit direction `(ux, uy)`.
    fn edge_along(&self, ux: f32, uy: f32) -> f32 {
        let across = |half: f32, u: f32| {
            if u.abs() > 1e-6 {
                half / u.abs()
            } else {
                f32::INFINITY
            }
        };
        across(self.w / 2.0, ux).min(across(self.h / 2.0, uy))
    }

    fn of(bounds: Bounds<Pixels>) -> Rect {
        Rect::new(
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        )
    }
}

/// The blaze at one moment: the four corners (the new box's two first, then the tail's two), how far it has burnt
/// (`t`, 0..1) and its opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blaze {
    pub corners: [(f32, f32); 4],
    pub t: f32,
    pub alpha: f32,
    /// The share of the line from the new box to the old still lit (1 at the move, 0 when it is out).
    pub reach: f32,
}

/// The trail's state: the spot that holds the focus and its box, and the move the blaze is burning.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trail {
    at: Option<(u64, Rect)>,
    from: Option<Rect>,
    to: Option<Rect>,
    since: Option<f32>,
    reduce_motion: bool,
}

impl Trail {
    pub fn new(reduce_motion: bool) -> Trail {
        Trail {
            reduce_motion,
            ..Trail::default()
        }
    }

    /// Reduce Motion on puts out a burning blaze and lights none after.
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.reduce_motion = on;
        if on {
            self.since = None;
        }
    }

    /// The spot `key` holds the focus in `rect` at `now` (seconds); true when that lit a blaze. The first focus, the
    /// same spot again (its box may move: a scroll), a move under [`DRAW_THRESHOLD`] times the new box's shorter side
    /// and Reduce Motion light none.
    pub fn focus(&mut self, key: u64, rect: Rect, now: f32) -> bool {
        let before = self.at.replace((key, rect));
        let Some((was, old)) = before else {
            return false;
        };
        if was == key {
            return false;
        }
        let ((ax, ay), (bx, by)) = (old.centre(), rect.centre());
        let size = rect.w.min(rect.h);
        let near = (bx - ax).hypot(by - ay) <= DRAW_THRESHOLD * size;
        if self.reduce_motion || near {
            self.since = None;
            return false;
        }
        self.from = Some(old);
        self.to = Some(rect);
        self.since = Some(now);
        true
    }

    /// The focus left every spot (a control that reports none holds it): the next spot it lands on is a first focus,
    /// so no blaze runs from a spot left long ago. A blaze already burning burns out.
    pub fn leave(&mut self) {
        self.at = None;
    }

    /// Where the focus is.
    pub fn at(&self) -> Option<Rect> {
        self.at.map(|(_, r)| r)
    }

    /// The blaze at `now`, or none: no move, a short one, burnt out (`t >= 1`), or a time before the move.
    pub fn blaze(&self, now: f32) -> Option<Blaze> {
        let (since, from, to) = (self.since?, self.from?, self.to?);
        let t = (now - since) / DURATION;
        if !(0.0..1.0).contains(&t) {
            return None;
        }
        let ((cx, cy), (fx, fy)) = (to.centre(), from.centre());
        let len = (fx - cx).hypot(fy - cy);
        if len <= 0.0 {
            return None;
        }
        // From the new box's edge facing the old to the old box's edge facing the new: the boxes stay clear.
        let (ux, uy) = ((fx - cx) / len, (fy - cy) / len);
        let (out_of_new, out_of_old) = (to.edge_along(ux, uy), from.edge_along(ux, uy));
        let span = len - out_of_new - out_of_old;
        if span <= 0.0 {
            return None;
        }
        let (hx, hy) = (cx + ux * out_of_new, cy + uy * out_of_new);
        // Across the line: the new box's extent that way, held to its shorter side, is the head's width.
        let (nx, ny) = (-uy, ux);
        let head = 0.5 * (nx.abs() * to.w + ny.abs() * to.h).min(to.w.min(to.h));
        let reach = (1.0 - t).powi(3);
        let (ex, ey) = (hx + ux * span * reach, hy + uy * span * reach);
        let tail = head + (head * TAPER - head) * reach;
        Some(Blaze {
            corners: [
                (hx + nx * head, hy + ny * head),
                (ex + nx * tail, ey + ny * tail),
                (ex - nx * tail, ey - ny * tail),
                (hx - nx * head, hy - ny * head),
            ],
            t,
            alpha: (1.0 - t) * (1.0 - t),
            reach,
        })
    }

    /// Whether the host asks for a frame at `now`: only while a blaze burns.
    pub fn wants_frame(&self, now: f32) -> bool {
        self.blaze(now).is_some()
    }
}

struct TrailState {
    trail: Trail,
    /// The focus the trail's spot holds, so the layer can tell when the focus has left every spot.
    holder: Option<FocusHandle>,
    epoch: Instant,
    pinned: Option<f32>,
}

/// A window's focus trail, on its clock; clones share it.
#[derive(Clone)]
pub struct FocusTrail(Rc<RefCell<TrailState>>);

impl FocusTrail {
    pub fn new(reduce_motion: bool) -> FocusTrail {
        FocusTrail(Rc::new(RefCell::new(TrailState {
            trail: Trail::new(reduce_motion),
            holder: None,
            epoch: Instant::now(),
            pinned: None,
        })))
    }

    /// The spots drawn in `window` report to this trail from now on (until it is dropped).
    pub fn attach(&self, window: &Window, cx: &mut App) {
        let id = window.window_handle().window_id();
        let registry = cx.default_global::<Registry>();
        registry.0.retain(|_, weak| weak.strong_count() > 0);
        registry.0.insert(id, Rc::downgrade(&self.0));
    }

    /// A fixed clock (seconds), for a gate or a reel; `None` goes back to the wall clock.
    pub fn pin_clock(&self, seconds: Option<f32>) {
        self.0.borrow_mut().pinned = seconds;
    }

    pub fn set_reduce_motion(&self, on: bool) {
        self.0.borrow_mut().trail.set_reduce_motion(on);
    }

    /// The trail's time, seconds.
    pub fn now(&self) -> f32 {
        let state = self.0.borrow();
        state
            .pinned
            .unwrap_or_else(|| state.epoch.elapsed().as_secs_f32())
    }

    /// The pure state as it is now.
    pub fn trail(&self) -> Trail {
        self.0.borrow().trail.clone()
    }

    pub fn wants_frame(&self) -> bool {
        let now = self.now();
        self.0.borrow().trail.wants_frame(now)
    }

    fn focused(&self, key: u64, rect: Rect, holder: &FocusHandle) {
        let now = self.now();
        let mut state = self.0.borrow_mut();
        state.trail.focus(key, rect, now);
        state.holder = Some(holder.clone());
    }

    /// The window's focus now: anywhere but the spot that last reported is leaving the spots.
    fn check_holder(&self, focused: Option<FocusHandle>) {
        let mut state = self.0.borrow_mut();
        if state.holder.is_some() && state.holder != focused {
            state.holder = None;
            state.trail.leave();
        }
    }

    fn of(window: &Window, cx: &App) -> Option<FocusTrail> {
        let id = window.window_handle().window_id();
        cx.try_global::<Registry>()?
            .0
            .get(&id)?
            .upgrade()
            .map(FocusTrail)
    }
}

/// Which window's spots report to which trail.
#[derive(Default)]
struct Registry(HashMap<WindowId, Weak<RefCell<TrailState>>>);

impl Global for Registry {}

/// A focusable control that reports its box to its window's [`FocusTrail`] while the keyboard holds the focus; `key`
/// names it among its neighbours (its own element id serves).
pub fn spot<E>(key: impl Into<ElementId>, control: E) -> Spot<E>
where
    E: InteractiveElement + IntoElement + 'static,
{
    Spot {
        key: key.into(),
        control: Some(control),
    }
}

/// See [`spot`].
pub struct Spot<E> {
    key: ElementId,
    control: Option<E>,
}

/// What a spot keeps from its layout to its paint: the control, and in a window with a trail the trail, the control's
/// focus handle and the spot's key.
pub struct SpotLayout {
    control: AnyElement,
    reports: Option<(FocusTrail, FocusHandle, u64)>,
}

impl<E: InteractiveElement + IntoElement + 'static> Element for Spot<E> {
    type RequestLayoutState = SpotLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, SpotLayout) {
        let control = self.control.take().expect("a spot lays out once a frame");
        let (mut control, reports) = match FocusTrail::of(window, cx) {
            Some(trail) => {
                // The spot's key is its global id (its parents' ids and its own), so two spots with the same local id
                // under different parents are two spots.
                let (handle, key) = window.with_global_id(self.key.clone(), |id, window| {
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    id.hash(&mut hasher);
                    let handle = window.with_element_state::<FocusHandle, _>(id, |kept, _| {
                        let handle = kept.unwrap_or_else(|| cx.focus_handle().tab_stop(true));
                        (handle.clone(), handle)
                    });
                    (handle, hasher.finish())
                });
                (
                    control.track_focus(&handle).into_any_element(),
                    Some((trail, handle, key)),
                )
            }
            None => (control.into_any_element(), None),
        };
        let layout = control.request_layout(window, cx);
        (layout, SpotLayout { control, reports })
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut SpotLayout,
        window: &mut Window,
        cx: &mut App,
    ) {
        // The control's own focus answer is GPUI's; the spot reads its handle below.
        let _ = layout.control.prepaint(window, cx);
        if let Some((trail, handle, key)) = &layout.reports
            && handle.is_focused(window)
            && window.last_input_was_keyboard()
        {
            trail.focused(*key, Rect::of(bounds), handle);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        layout: &mut SpotLayout,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        layout.control.paint(window, cx);
    }
}

/// The blaze over a window's content in `color` (a soft halo, then the core), laid over the whole window; place it
/// last so every spot has reported before it paints. It asks for the next frame only while the blaze burns.
pub fn layer(trail: &FocusTrail, color: Rgba) -> impl IntoElement {
    let trail = trail.clone();
    canvas(
        |_, _, _| (),
        move |_, (), window, cx| {
            trail.check_holder(window.focused(cx));
            let now = trail.now();
            let Some(blaze) = trail.0.borrow().trail.blaze(now) else {
                return;
            };
            paint_blaze(
                &blaze,
                1.6,
                Rgba {
                    a: color.a * blaze.alpha * 0.25,
                    ..color
                },
                window,
            );
            paint_blaze(
                &blaze,
                1.0,
                Rgba {
                    a: color.a * blaze.alpha,
                    ..color
                },
                window,
            );
            window.request_animation_frame();
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The blaze's parallelogram widened `spread` times about its spine, filled in `color`.
fn paint_blaze(blaze: &Blaze, spread: f32, color: Rgba, window: &mut Window) {
    let [a, b, c, d] = blaze.corners;
    let mid = |p: (f32, f32), q: (f32, f32)| ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
    let widen = |p: (f32, f32), m: (f32, f32)| {
        point(
            px(m.0 + (p.0 - m.0) * spread),
            px(m.1 + (p.1 - m.1) * spread),
        )
    };
    let (head, tail) = (mid(a, d), mid(b, c));
    let mut path = PathBuilder::fill();
    path.move_to(widen(a, head));
    path.line_to(widen(b, tail));
    path.line_to(widen(c, tail));
    path.line_to(widen(d, head));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

#[cfg(test)]
#[path = "focus_trail_tests.rs"]
mod tests;

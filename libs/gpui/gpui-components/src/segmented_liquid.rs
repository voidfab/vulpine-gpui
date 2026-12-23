//! The segmented strip's liquid indicator (feature `goo`): the chosen segment's fill slides to a new choice as a blob
//! trailing a droplet (`vulpine_gpui_motion::goo::Trail` drawn by [`crate::goo`]), and follows the pointer when it is
//! dragged along the strip, letting go on the nearest segment.
//!
//! - **The fill is its own view, one per drawn copy.** A small view under the segments ([`Layer`], one per place the
//!   strip is drawn: a page and its look hand-over's picture of it are two) draws that copy's fill: at rest the same
//!   rounded quad the segment drew itself, while it moves the goo. Each copy keeps its own segments, slide and drag, so
//!   each fill sits under its own segments and finishes its own slide. A press and every move of a drag tell the
//!   copy's view to draw again, and only it draws; a slide asks frames of that view alone. A strip that never changes
//!   asks no frame.
//! - **A drag ends without a pick** when the release is lost: a move with no button held, Escape, or the window going
//!   inactive; the fill slides back to the choice.
//! - **Reduce Motion** (`App::reduce_motion`): no travel, no drag; the old fill fades out and the new one in over
//!   [`FADE`]. A native gate (`presence::land_at_once`) lands it at once.
//! - The choice is kept per strip (its id and its keys) on the UI thread, so `segmented` keeps its signature: every
//!   caller's strip turns liquid with the feature, none of them changes. A strip's entry leaves with its last copy.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use gpui::{
    canvas, div, fill, px, AnyElement, App, Bounds, Context, DispatchPhase, Element, ElementId,
    EntityId, GlobalElementId, InspectorElementId, InteractiveElement, IntoElement, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Render, Rgba, SharedString,
    Styled, Subscription, WeakEntity, Window, WindowId,
};
use vulpine_gpui_motion::goo::{Blob, Trail};

use crate::a11y::Node;
use crate::goo::{self, Goo, GooItem, GooLook};
use crate::theme;

use super::OnPick;

/// How long Reduce Motion's crossfade takes, seconds.
pub const FADE: f64 = 0.15;
/// The goo's reach between the body and its droplets, px.
const K: f32 = 6.0;
/// How far the pointer moves before a press on the strip is a drag, px.
const DRAG_SLOP: f32 = 3.0;

struct Drag {
    start: f32,
    x: f32,
    /// Where it was pressed, down the strip (a wrapped strip's drag keeps to that line).
    y: f32,
    moved: bool,
}

/// One drawn copy of a strip: where it was laid out and how its fill moves.
struct Drawn {
    layer: WeakEntity<Layer>,
    window: Option<WindowId>,
    /// The strip's box and each segment's, from the copy's last prepaint (window px).
    strip: Option<Bounds<Pixels>>,
    segments: Vec<Option<Bounds<Pixels>>>,
    /// The choice this copy's fill rests on, or slides to.
    shown: Option<usize>,
    /// The segment its fill left (the trail starts on it).
    from: Option<usize>,
    moving: bool,
    trail: Option<Trail>,
    last: Option<f64>,
    fade_from: Option<f64>,
    drag: Option<Drag>,
}

#[derive(Default)]
struct State {
    chosen: Option<usize>,
    n: usize,
    /// The last press ended a drag: the segment's own click is swallowed.
    dragged: bool,
    copies: HashMap<EntityId, Drawn>,
    /// The copy being laid out now (its probes write its segments).
    current: Option<EntityId>,
    /// The copy laid out last (what a gate reads).
    latest: Option<EntityId>,
}

impl State {
    fn latest(&self) -> Option<&Drawn> {
        self.latest
            .and_then(|id| self.copies.get(&id))
            .or_else(|| self.copies.values().next())
    }
}

thread_local! {
    static STRIPS: RefCell<HashMap<SharedString, State>> = RefCell::new(HashMap::new());
}

static FRAMES: AtomicUsize = AtomicUsize::new(0);

/// Animation frames the liquid strips have asked for (only while an indicator moves).
pub fn frames_asked() -> usize {
    FRAMES.load(Relaxed)
}

fn with<T>(key: &SharedString, f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STRIPS.with(|strips| strips.borrow_mut().get_mut(key).map(f))
}

fn with_copy<T>(key: &SharedString, id: EntityId, f: impl FnOnce(&mut Drawn) -> T) -> Option<T> {
    with(key, |s| s.copies.get_mut(&id).map(f)).flatten()
}

/// The strip's state as a test reads it: the chosen segment, whether a copy's fill is moving, how many segments the
/// last copy laid out, whether a copy holds a trail.
#[cfg(test)]
pub(super) fn state_of(key: &SharedString) -> Option<(Option<usize>, bool, usize, bool)> {
    with(key, |s| {
        (
            s.chosen,
            s.copies.values().any(|c| c.moving),
            s.latest()
                .map_or(0, |c| c.segments.iter().filter(|b| b.is_some()).count()),
            s.copies.values().any(|c| c.trail.is_some()),
        )
    })
}

/// The strip's drag as a test reads it: the pointer's x, whether it moved past the slop, and whether the fill's own
/// view is made.
#[cfg(test)]
pub(super) fn drag_of(key: &SharedString) -> Option<(f32, bool, bool)> {
    with(key, |s| {
        s.copies.values().find_map(|c| {
            c.drag
                .as_ref()
                .map(|d| (d.x, d.moved, c.layer.upgrade().is_some()))
        })
    })
    .flatten()
}

/// How many strips the map holds (a test that strips no longer drawn leave it).
#[cfg(test)]
pub(super) fn strips_held() -> usize {
    STRIPS.with(|strips| strips.borrow().len())
}

/// Each segment's last laid-out bounds, in the copy laid out last.
pub(super) fn segments(key: &SharedString) -> Vec<Option<Bounds<Pixels>>> {
    with(key, |s| s.latest().map(|c| c.segments.clone()))
        .flatten()
        .unwrap_or_default()
}

pub(super) fn segment_in(
    key: &SharedString,
    index: usize,
    window: &Window,
) -> Option<Bounds<Pixels>> {
    let id = copy_in(key, window, |_| true)?;
    with_copy(key, id, |c| c.segments.get(index).copied().flatten()).flatten()
}

/// The strip's key: its id and its keys (a strip of other choices under the same id is another strip).
pub(super) fn key(id: &ElementId, items: &[(SharedString, SharedString)]) -> SharedString {
    let keys: Vec<&str> = items.iter().map(|(k, _)| k.as_ref()).collect();
    format!("{id:?}|{}", keys.join(",")).into()
}

/// At render: the chosen segment now (each copy's fill slides to it when it next draws).
pub(super) fn observe(key: &SharedString, chosen: Option<usize>, n: usize) {
    STRIPS.with(|strips| {
        let mut strips = strips.borrow_mut();
        let state = strips.entry(key.clone()).or_default();
        state.chosen = chosen;
        state.n = n;
    })
}

/// Whether a segment's click is the end of a drag (the drag picked already).
pub(super) fn swallow_click(key: &SharedString) -> bool {
    with(key, |s| {
        s.dragged
            || s.copies
                .values()
                .any(|c| c.drag.as_ref().is_some_and(|d| d.moved))
    })
    .unwrap_or(false)
}

/// A segment's probe: records where segment `i` of the copy being laid out was laid out. Draws nothing.
pub(super) fn probe(key: SharedString, i: usize) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            with(&key, |s| {
                let n = s.n;
                let copy = s.current.and_then(|id| s.copies.get_mut(&id));
                if let Some(c) = copy {
                    c.segments.resize(n, None);
                    if let Some(slot) = c.segments.get_mut(i) {
                        *slot = Some(bounds);
                    }
                }
            });
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn radius() -> f32 {
    theme::RADIUS - 4.0
}

/// `b` as a blob in the strip's box.
fn local(b: Bounds<Pixels>, strip: Bounds<Pixels>) -> Blob {
    Blob::rect(
        f32::from(b.origin.x - strip.origin.x),
        f32::from(b.origin.y - strip.origin.y),
        f32::from(b.size.width),
        f32::from(b.size.height),
        radius(),
    )
}

/// The segment nearest `x` on the line at `y` (a wrapped strip's segments on another line are not reached by a drag
/// along this one); every segment when none is on that line.
fn nearest(segments: &[Option<Bounds<Pixels>>], x: f32, y: f32) -> Option<usize> {
    let on_line = |b: &Bounds<Pixels>| f32::from(b.top()) <= y && y <= f32::from(b.bottom());
    let any_on_line = segments.iter().flatten().any(on_line);
    segments
        .iter()
        .enumerate()
        .filter_map(|(i, b)| b.filter(|b| !any_on_line || on_line(b)).map(|b| (i, b)))
        .map(|(i, b)| (i, (f32::from(b.center().x) - x).abs()))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Ends copy `id`'s drag without a pick (a lost release): its fill slides back to the choice.
fn cancel(key: &SharedString, id: EntityId, cx: &mut App) {
    let ended = with_copy(key, id, |c| {
        let drag = c.drag.take()?;
        if drag.moved {
            c.moving = true;
        }
        Some(())
    })
    .flatten()
    .is_some();
    if ended {
        cx.notify(id);
    }
}

/// The fill's view, one per drawn copy: one canvas over the strip's box, drawn by [`paint`].
pub(super) struct Layer {
    key: SharedString,
    id: EntityId,
    /// The fill's colour, read where the strip is rendered (a sheet may render under its own palette).
    fill: Rgba,
    /// The choice when this view last drew from the strip's layout.
    seen: Option<usize>,
    /// A drag ends when the window goes inactive or on Escape.
    _cancel: [Subscription; 2],
}

impl Layer {
    fn new(
        key: SharedString,
        fill: Rgba,
        seen: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let id = cx.entity_id();
        let inactive = cx.observe_window_activation(window, |layer, window, cx| {
            if !window.is_window_active() {
                cancel(&layer.key, layer.id, cx);
            }
        });
        let here = window.window_handle().window_id();
        let escape_key = key.clone();
        let escape = cx.intercept_keystrokes(move |e, window, cx| {
            if e.keystroke.key == "escape" && window.window_handle().window_id() == here {
                cancel(&escape_key, id, cx);
            }
        });
        Layer {
            key,
            id,
            fill,
            seen,
            _cancel: [inactive, escape],
        }
    }
}

impl Drop for Layer {
    /// The copy leaves the strip's entry, and the entry leaves the map with its last copy.
    fn drop(&mut self) {
        let _ = STRIPS.try_with(|strips| {
            if let Ok(mut strips) = strips.try_borrow_mut() {
                let empty = strips.get_mut(&self.key).is_some_and(|s| {
                    s.copies.remove(&self.id);
                    s.copies.is_empty()
                });
                if empty {
                    strips.remove(&self.key);
                }
            }
        });
    }
}

impl Render for Layer {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        fill_canvas(self.key.clone(), self.id, self.fill)
    }
}

fn fill_canvas(key: SharedString, id: EntityId, fill: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |strip, (), window, cx| paint(&key, id, fill, strip, window, cx),
    )
    .size_full()
}

/// The layer under the segments: this copy's [`Layer`] view (made here the first time, with the app at hand), laid
/// over the strip's whole box.
pub(super) fn layer(key: SharedString, fill: Rgba) -> impl IntoElement {
    Host { key, fill }
}

struct Host {
    key: SharedString,
    fill: Rgba,
}

impl Element for Host {
    type RequestLayoutState = (AnyElement, EntityId);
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
    ) -> (LayoutId, Self::RequestLayoutState) {
        // One view per place the strip is drawn (kept by the element's own id path), so two copies of a page in one
        // frame never share, and so never lease, one view.
        let (key, fill) = (self.key.clone(), self.fill);
        let chosen = with(&key, |s| s.chosen).flatten();
        let made = key.clone();
        let view = window.use_keyed_state(ElementId::Name(key.clone()), cx, move |window, cx| {
            Layer::new(made, fill, chosen, window, cx)
        });
        let id = view.entity_id();
        with(&key, |s| {
            s.copies.retain(|_, c| c.layer.upgrade().is_some());
            s.copies.entry(id).or_insert_with(|| Drawn {
                layer: view.downgrade(),
                window: None,
                strip: None,
                segments: Vec::new(),
                shown: chosen,
                from: None,
                moving: false,
                trail: None,
                last: None,
                fade_from: None,
                drag: None,
            });
        });
        // Its own view is kept from the last frame unless told to draw again; a new choice or palette, read here, is
        // drawn by the strip's own frame this once instead (no notification while the frame is drawn), and its view
        // draws the rest of the slide.
        let stale = view.update(cx, |layer, _| {
            let stale = layer.fill != fill || layer.seen != chosen;
            layer.fill = fill;
            layer.seen = chosen;
            stale
        });
        let inner = if stale {
            fill_canvas(key, id, fill).into_any_element()
        } else {
            view.into_any_element()
        };
        let mut element = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(inner)
            .into_any_element();
        (element.request_layout(window, cx), (element, id))
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (element, id): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        // The strip's segments are laid out after this layer: their probes write into this copy.
        let here = window.window_handle().window_id();
        with(&self.key, |s| {
            s.current = Some(*id);
            s.latest = Some(*id);
            if let Some(c) = s.copies.get_mut(id) {
                c.strip = Some(bounds);
                c.window = Some(here);
            }
        });
        element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (element, _): &mut Self::RequestLayoutState,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
    }
}

fn ask_frame(window: &mut Window) {
    FRAMES.fetch_add(1, Relaxed);
    window.request_animation_frame();
}

fn paint(
    key: &SharedString,
    id: EntityId,
    fill_color: Rgba,
    strip: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    // A native gate lands it at once, unless the gate drives the goo clock itself (a capture, a frame test).
    let at_once = crate::presence::gate_lands_at_once() && !goo::clock_held();
    let reduce = cx.reduce_motion();
    let now = goo::clock_secs();
    let drawn = with(key, |s| {
        let chosen_now = s.chosen;
        let c = s.copies.get_mut(&id)?;
        if c.shown != chosen_now {
            // A new choice: this copy's fill slides there from where it rested.
            c.from = c.shown;
            c.shown = chosen_now;
            c.moving = chosen_now.is_some() && (c.from.is_some() || c.trail.is_some());
            c.fade_from = None;
        }
        let dragging = c.drag.as_ref().filter(|d| d.moved).map(|d| (d.x, d.y));
        let chosen = c.shown?;
        if !c.moving && dragging.is_none() {
            c.trail = None;
            c.last = None;
            // At rest: the chosen segment's fill, the quad the segment drew itself before the feature.
            return c.segments.get(chosen).copied().flatten().map(Paint::Plain);
        }
        let target = match dragging {
            Some((x, y)) => {
                let at = nearest(&c.segments, x, y)?;
                let seg = c.segments[at]?;
                let mut blob = local(seg, strip);
                let half = blob.size[0] / 2.0;
                let left = f32::from(strip.origin.x);
                let lo = half + 2.0;
                let hi = (f32::from(strip.size.width) - half - 2.0).max(lo);
                blob.center[0] = (x - left).clamp(lo, hi);
                blob
            }
            None => local(c.segments.get(chosen).copied().flatten()?, strip),
        };
        if at_once {
            c.moving = false;
            c.trail = None;
            return c.segments.get(chosen).copied().flatten().map(Paint::Plain);
        }
        if reduce && dragging.is_none() {
            let start = *c.fade_from.get_or_insert(now);
            let p = ((now - start) / FADE).clamp(0.0, 1.0) as f32;
            let from = c.from.and_then(|f| c.segments.get(f).copied().flatten());
            if p >= 1.0 {
                c.moving = false;
                c.fade_from = None;
            }
            return Some(Paint::Fade {
                from,
                to: c.segments.get(chosen).copied().flatten(),
                p,
            });
        }
        let from = c
            .from
            .and_then(|f| c.segments.get(f).copied().flatten())
            .map(|b| local(b, strip))
            .unwrap_or(target);
        let trail = c.trail.get_or_insert_with(|| Trail::new(from));
        trail.set_target(target);
        let dt = c.last.map_or(0.0, |last| (now - last).max(0.0));
        c.last = Some(now);
        trail.step(dt);
        let mut items = vec![GooItem::from(trail.body())];
        items.extend(
            trail
                .drops()
                .into_iter()
                .filter(|d| d.radius > 0.0)
                .map(GooItem::from),
        );
        if trail.is_settled() && dragging.is_none() {
            c.moving = false;
            c.trail = None;
            c.last = None;
        }
        Some(Paint::Goo(items))
    })
    .flatten();
    match drawn {
        None => {}
        Some(Paint::Plain(bounds)) => {
            window.paint_quad(fill(bounds, fill_color).corner_radii(px(radius())))
        }
        Some(Paint::Fade { from, to, p }) => {
            let at = |b: Bounds<Pixels>, a: f32| {
                let mut c = fill_color;
                c.a *= a;
                fill(b, c).corner_radii(px(radius()))
            };
            if let Some(from) = from {
                window.paint_quad(at(from, 1.0 - p));
            }
            if let Some(to) = to {
                window.paint_quad(at(to, p));
            }
            ask_frame(window);
        }
        Some(Paint::Goo(items)) => {
            goo::paint(window, strip, &Goo::new(items, GooLook::new(fill_color, K)));
            ask_frame(window);
        }
    }
    // While this copy is pressed, a move anywhere in the window with no button held is a lost release.
    if with_copy(key, id, |c| c.drag.is_some()).unwrap_or(false) {
        let key = key.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture && e.pressed_button != Some(MouseButton::Left) {
                cancel(&key, id, cx);
            }
        });
    }
}

enum Paint {
    /// At rest: the chosen segment's plain fill.
    Plain(Bounds<Pixels>),
    Fade {
        from: Option<Bounds<Pixels>>,
        to: Option<Bounds<Pixels>>,
        p: f32,
    },
    Goo(Vec<GooItem>),
}

/// The copy of strip `key` in `window` that `pick` chooses (the one pressed, or the one under the pointer).
fn copy_in(key: &SharedString, window: &Window, pick: impl Fn(&Drawn) -> bool) -> Option<EntityId> {
    let here = window.window_handle().window_id();
    with(key, |s| {
        s.copies
            .iter()
            .find(|(_, c)| c.window == Some(here) && pick(c))
            .map(|(id, _)| *id)
    })
    .flatten()
}

/// The strip's drag: a press starts it on the copy under the pointer, a move past [`DRAG_SLOP`] makes it a drag (not
/// under Reduce Motion), the release picks the nearest segment; a lost release ends it without a pick.
pub(super) fn wire(
    strip: Node,
    key: SharedString,
    items: &[(SharedString, SharedString)],
    on_pick: OnPick,
) -> Node {
    let keys: Vec<SharedString> = items.iter().map(|(k, _)| k.clone()).collect();
    let (down, moved) = (key.clone(), key.clone());
    let end = move |window: &mut Window, cx: &mut App| {
        let Some(id) = copy_in(&key, window, |c| c.drag.is_some()) else {
            return;
        };
        let picked = with(&key, |s| {
            let chosen = s.chosen;
            let c = s.copies.get_mut(&id)?;
            let drag = c.drag.take()?;
            if !drag.moved {
                return None;
            }
            c.moving = true;
            let at = nearest(&c.segments, drag.x, drag.y);
            s.dragged = true;
            at.filter(|&at| Some(at) != chosen)
        })
        .flatten();
        if let Some(key) = picked.and_then(|i| keys.get(i)) {
            on_pick(key, window, cx);
        }
        cx.notify(id);
    };
    let end_out = end.clone();
    strip
        .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, window, cx| {
            let (x, y) = (f32::from(e.position.x), f32::from(e.position.y));
            let at = e.position;
            let Some(id) = copy_in(&down, window, |c| c.strip.is_some_and(|b| b.contains(&at)))
            else {
                return;
            };
            with(&down, |s| {
                s.dragged = false;
                if let Some(c) = s.copies.get_mut(&id) {
                    c.drag = Some(Drag {
                        start: x,
                        x,
                        y,
                        moved: false,
                    });
                }
            });
            // its view draws again, and while pressed listens for a lost release
            cx.notify(id);
        })
        .on_mouse_move(move |e: &MouseMoveEvent, window, cx| {
            let Some(id) = copy_in(&moved, window, |c| c.drag.is_some()) else {
                return;
            };
            if e.pressed_button != Some(MouseButton::Left) {
                cancel(&moved, id, cx);
                return;
            }
            if cx.reduce_motion() {
                return;
            }
            let x = f32::from(e.position.x);
            let dragging = with_copy(&moved, id, |c| match &mut c.drag {
                Some(d) => {
                    d.x = x;
                    if !d.moved && (d.x - d.start).abs() > DRAG_SLOP {
                        d.moved = true;
                    }
                    d.moved
                }
                None => false,
            })
            .unwrap_or(false);
            if dragging {
                cx.notify(id);
            }
        })
        .on_mouse_up(MouseButton::Left, move |_, window, cx| end(window, cx))
        .on_mouse_up_out(MouseButton::Left, move |_, window, cx| end_out(window, cx))
}

#[cfg(test)]
mod line_tests {
    use gpui::{point, size};

    use super::*;

    fn at(x: f32, y: f32) -> Option<Bounds<Pixels>> {
        Some(Bounds::new(point(px(x), px(y)), size(px(100.0), px(20.0))))
    }

    /// A strip wrapped onto two lines (three segments over one): a drag along the second line reaches its own segment
    /// however far it runs, and one along the first never reaches the second line.
    #[test]
    fn a_drag_keeps_to_the_line_it_was_pressed_on() {
        let segments = [at(0.0, 0.0), at(102.0, 0.0), at(204.0, 0.0), at(0.0, 22.0)];
        assert_eq!(nearest(&segments, 20.0, 30.0), Some(3));
        assert_eq!(nearest(&segments, 250.0, 30.0), Some(3));
        assert_eq!(nearest(&segments, 20.0, 10.0), Some(0));
        assert_eq!(nearest(&segments, 250.0, 10.0), Some(2));
        // Off every line (a drag that strays below the strip): the nearest of all, as an unwrapped strip.
        assert_eq!(nearest(&segments, 250.0, 60.0), Some(2));
    }
}

//! Touch and drag a 3D view without a GPUI redraw (after [gpui_interop](https://github.com/bite-gpui/gpui_interop)'s
//! `src/input.rs:85-365`, surface-local pixels, a GPUI drag and a wake, made the kit's).
//!
//! - **The route.** [`super::Surface3d::route_input`] registers the view's surface as a pointer consumer on gpui-fast
//!   0.1.9's window composition (`WindowComposition::on_input`): GPUI hit-tests the window, and a press, a drag, a
//!   release or a wheel over the 3D picture goes to the view instead of to the GPUI elements under it. A press
//!   captures the pointer until its release (gpui-fast's own capture), so a drag that leaves the picture still reaches
//!   it. A GPUI element drawn above the picture (a deferred button) keeps its clicks.
//! - **No GPUI redraw.** The handler turns the event into [`Pointer`] in the view's own pixels (0, 0 at the picture's
//!   top left, the drawable's scale), queues it on the view's [`Input`] and wakes the producer ([`FrameWaker`]'s
//!   path). It never notifies a GPUI view: the scene reads the queue at its next frame on the producer thread and
//!   draws the drag there, so GPUI draws 0 frames for it, and at rest the view presents 0 frames, as before.
//! - **Coalesced.** Moves queued between two frames keep only the latest (a 120 Hz trackpad over a 60 fps view
//!   queues one), presses and releases are never dropped, and the queue holds at most [`QUEUE_MAX`] events.
//! - **Hover is opt-in** ([`Routing::hover`]): a pointer passing over a view at rest wakes nothing unless the scene
//!   asks for hover moves.
//! - **Pinch**: a trackpad's two-finger pinch is [`Pointer::Pinch`], taken with the wheel ([`Routing::scroll`]);
//!   back-to-back pinches between two frames fold into one, their zooms multiplied. The pinned gpui-fast's window
//!   composition hands a native surface its presses, moves and wheel but not its pinches, so a window passes the pinch
//!   it hears on the view's element through [`translate`] and [`Input::push`] (and wakes the view when the push says
//!   so).
//! - [`Drag`] folds a frame's events into one step (began, moved, ended, where, the wheel, the pinch), a scene's usual
//!   reading.
//!
//! [`FrameWaker`]: super::FrameWaker

use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use gpui::{DispatchEventResult, MouseButton, PlatformInput, ScrollDelta, Window};

use super::{host::Host, producer::Shared, Surface3d, Surface3dError};

/// The most events a view queues between two frames; the oldest move goes first when it is full.
pub const QUEUE_MAX: usize = 256;

/// A wheel's line, in points, when the device reports lines rather than pixels.
pub const LINE_PT: f32 = 16.0;

/// A pointer's button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// The left button, or a one-finger press on a trackpad.
    Primary,
    Secondary,
    Middle,
    /// Back, forward and the rest.
    Other,
}

impl Button {
    fn of(button: MouseButton) -> Button {
        match button {
            MouseButton::Left => Button::Primary,
            MouseButton::Right => Button::Secondary,
            MouseButton::Middle => Button::Middle,
            _ => Button::Other,
        }
    }
}

/// One pointer event over a view, in its own pixels (0, 0 at the picture's top left; a captured drag may leave the
/// picture, so `at` can be negative or past its size).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    /// A press on the picture (it captures the pointer until the release).
    Down {
        at: [f32; 2],
        button: Button,
        clicks: u32,
    },
    /// A move with a button held: a drag.
    Drag { at: [f32; 2] },
    /// The release that ends a press.
    Up { at: [f32; 2], button: Button },
    /// A move with no button held ([`Routing::hover`] only).
    Hover { at: [f32; 2] },
    /// The pointer left the picture with no button held ([`Routing::hover`] only).
    Leave,
    /// A wheel or a two-finger scroll, pixels (right and down positive).
    Scroll { at: [f32; 2], delta: [f32; 2] },
    /// A two-finger pinch centred `at`: `delta` is the zoom it adds (0.1 is 10 % closer, negative zooms out).
    Pinch { at: [f32; 2], delta: f32 },
}

impl Pointer {
    /// Where it happened, when it says.
    pub fn at(&self) -> Option<[f32; 2]> {
        match *self {
            Pointer::Down { at, .. }
            | Pointer::Drag { at }
            | Pointer::Up { at, .. }
            | Pointer::Hover { at }
            | Pointer::Scroll { at, .. }
            | Pointer::Pinch { at, .. } => Some(at),
            Pointer::Leave => None,
        }
    }

    fn is_move(&self) -> bool {
        matches!(self, Pointer::Drag { .. } | Pointer::Hover { .. })
    }
}

/// What a view takes and wakes for. Presses, releases and drags always; the rest as asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Routing {
    /// Moves with no button held, and the pointer leaving: each wakes a frame (off by default, so a pointer passing
    /// over a view at rest draws nothing).
    pub hover: bool,
    /// The wheel and the pinch (on by default).
    pub scroll: bool,
}

impl Default for Routing {
    fn default() -> Self {
        Routing {
            hover: false,
            scroll: true,
        }
    }
}

impl Routing {
    fn takes(&self, p: &Pointer) -> bool {
        match p {
            Pointer::Down { .. } | Pointer::Drag { .. } | Pointer::Up { .. } => true,
            Pointer::Hover { .. } | Pointer::Leave => self.hover,
            Pointer::Scroll { .. } | Pointer::Pinch { .. } => self.scroll,
        }
    }
}

/// An [`Input`]'s counters, readable from any thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputCounts {
    /// Events GPUI handed the view (each one a pointer event over it, or captured by it).
    pub delivered: u64,
    /// Events queued for the scene (after [`Routing`]).
    pub queued: u64,
    /// Moves that replaced the move before them in the queue.
    pub coalesced: u64,
    /// Moves dropped from a full queue.
    pub dropped: u64,
    /// Frames asked of the producer (one per queue that went from empty to not).
    pub wakes: u64,
    /// Events the scene took.
    pub taken: u64,
}

#[derive(Debug, Default)]
struct Counters {
    delivered: AtomicU64,
    queued: AtomicU64,
    coalesced: AtomicU64,
    dropped: AtomicU64,
    wakes: AtomicU64,
    taken: AtomicU64,
}

#[derive(Debug, Default)]
struct Queue {
    routing: Routing,
    events: Mutex<VecDeque<Pointer>>,
    counters: Counters,
}

/// A view's pointer queue: the window's composition fills it ([`super::Surface3d::route_input`]), the scene empties
/// it ([`Input::take`]) on the producer thread. Cheap to clone; any thread.
#[derive(Clone, Debug, Default)]
pub struct Input(Arc<Queue>);

impl Input {
    /// A queue with the default [`Routing`] (presses, drags, releases and the wheel; no hover).
    pub fn new() -> Input {
        Input::default()
    }

    /// A queue with its own [`Routing`].
    pub fn with(routing: Routing) -> Input {
        Input(Arc::new(Queue {
            routing,
            ..Queue::default()
        }))
    }

    pub fn routing(&self) -> Routing {
        self.0.routing
    }

    /// Queues `p` (a window's route, a scripted gate or a test) and says whether the scene must be woken: the queue
    /// was empty (a fuller one has its wake asked already). A move right after a move replaces it; a full queue drops
    /// its oldest move (a press or a release is never dropped). An event the routing does not take is not queued.
    pub fn push(&self, p: Pointer) -> bool {
        let q = &self.0;
        q.counters.delivered.fetch_add(1, Relaxed);
        if !q.routing.takes(&p) {
            return false;
        }
        let Ok(mut events) = q.events.lock() else {
            return false;
        };
        let was_empty = events.is_empty();
        // back-to-back pinches fold into one: the zooms multiply, the latest centre stays
        if let (
            Some(Pointer::Pinch { at, delta }),
            Pointer::Pinch {
                at: next,
                delta: more,
            },
        ) = (events.back_mut(), p)
        {
            *delta = (1.0 + *delta) * (1.0 + more) - 1.0;
            *at = next;
            q.counters.coalesced.fetch_add(1, Relaxed);
            return false;
        }
        match events.back_mut() {
            Some(last)
                if last.is_move()
                    && p.is_move()
                    && std::mem::discriminant(last) == std::mem::discriminant(&p) =>
            {
                *last = p;
                q.counters.coalesced.fetch_add(1, Relaxed);
                return false;
            }
            _ => {}
        }
        if events.len() >= QUEUE_MAX {
            match events.iter().position(Pointer::is_move) {
                Some(at) => {
                    events.remove(at);
                    q.counters.dropped.fetch_add(1, Relaxed);
                }
                None if p.is_move() => {
                    q.counters.dropped.fetch_add(1, Relaxed);
                    return false;
                }
                None => {}
            }
        }
        events.push_back(p);
        q.counters.queued.fetch_add(1, Relaxed);
        if was_empty {
            q.counters.wakes.fetch_add(1, Relaxed);
        }
        was_empty
    }

    /// Every event queued since the last take, oldest first (the scene, at its frame's start).
    pub fn take(&self) -> Vec<Pointer> {
        let taken: Vec<Pointer> = self
            .0
            .events
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default();
        self.0.counters.taken.fetch_add(taken.len() as u64, Relaxed);
        taken
    }

    pub fn counts(&self) -> InputCounts {
        let c = &self.0.counters;
        InputCounts {
            delivered: c.delivered.load(Relaxed),
            queued: c.queued.load(Relaxed),
            coalesced: c.coalesced.load(Relaxed),
            dropped: c.dropped.load(Relaxed),
            wakes: c.wakes.load(Relaxed),
            taken: c.taken.load(Relaxed),
        }
    }
}

/// A window position (window-content points, as GPUI hands it) in a view's own pixels: `element` is the view's
/// element in window points (x, y from the content's top left, width, height) and `scale` the window's.
pub fn local(position: [f32; 2], element: [f32; 4], scale: f32) -> [f32; 2] {
    [
        (position[0] - element[0]) * scale,
        (position[1] - element[1]) * scale,
    ]
}

fn xy(p: gpui::Point<gpui::Pixels>) -> [f32; 2] {
    [f32::from(p.x), f32::from(p.y)]
}

/// GPUI's pointer event as the view's [`Pointer`] (`None` for an event a view never takes: keys, files, a pinch whose
/// zoom is not a number).
pub fn translate(event: &PlatformInput, element: [f32; 4], scale: f32) -> Option<Pointer> {
    let at = |p| local(xy(p), element, scale);
    Some(match event {
        PlatformInput::MouseDown(e) => Pointer::Down {
            at: at(e.position),
            button: Button::of(e.button),
            clicks: e.click_count.min(u32::MAX as usize) as u32,
        },
        PlatformInput::MouseUp(e) => Pointer::Up {
            at: at(e.position),
            button: Button::of(e.button),
        },
        PlatformInput::MouseMove(e) if e.pressed_button.is_some() => {
            Pointer::Drag { at: at(e.position) }
        }
        PlatformInput::MouseMove(e) => Pointer::Hover { at: at(e.position) },
        PlatformInput::MouseExited(e) if e.pressed_button.is_none() => Pointer::Leave,
        PlatformInput::Scroll(e) => {
            let d = match e.delta {
                ScrollDelta::Pixels(p) => xy(p),
                ScrollDelta::Lines(l) => [l.x * LINE_PT, l.y * LINE_PT],
            };
            Pointer::Scroll {
                at: at(e.position),
                delta: [-d[0] * scale, -d[1] * scale],
            }
        }
        PlatformInput::Pinch(e) if e.delta.is_finite() => Pointer::Pinch {
            at: at(e.position),
            delta: e.delta,
        },
        _ => return None,
    })
}

/// One frame's drag, folded from its events ([`Drag::fold`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DragStep {
    /// A press started this frame.
    pub began: bool,
    /// The press ended this frame.
    pub ended: bool,
    /// A press is held after this frame's events.
    pub held: bool,
    /// How far the held pointer moved this frame, pixels.
    pub moved: [f32; 2],
    /// Where the pointer was last seen this frame.
    pub at: Option<[f32; 2]>,
    /// The wheel's sum this frame, pixels.
    pub scroll: [f32; 2],
    /// The pinch's zoom this frame, as a fraction (0.1 is 10 % closer; 0 none): each pinch multiplied in.
    pub pinch: f32,
    /// A press and its release in the same place (within 4 pt at 2x): a tap.
    pub tapped: bool,
}

/// A primary-button drag across frames: where it started and where it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drag {
    pub held: bool,
    pub start: [f32; 2],
    pub at: [f32; 2],
}

/// How far a press may move and still be a tap, pixels.
pub const TAP_SLOP_PX: f32 = 8.0;

impl Drag {
    /// Folds `events` (one frame's [`Input::take`]) into this drag and says what the frame saw. Only the primary
    /// button drags; a release with no press seen ends nothing.
    pub fn fold(&mut self, events: &[Pointer]) -> DragStep {
        let mut step = DragStep::default();
        for e in events {
            match *e {
                Pointer::Down {
                    at,
                    button: Button::Primary,
                    ..
                } => {
                    self.held = true;
                    self.start = at;
                    self.at = at;
                    step.began = true;
                    step.at = Some(at);
                }
                Pointer::Drag { at } if self.held => {
                    step.moved[0] += at[0] - self.at[0];
                    step.moved[1] += at[1] - self.at[1];
                    self.at = at;
                    step.at = Some(at);
                }
                Pointer::Up {
                    at,
                    button: Button::Primary,
                } if self.held => {
                    step.moved[0] += at[0] - self.at[0];
                    step.moved[1] += at[1] - self.at[1];
                    self.at = at;
                    self.held = false;
                    step.ended = true;
                    step.at = Some(at);
                    step.tapped =
                        (at[0] - self.start[0]).hypot(at[1] - self.start[1]) <= TAP_SLOP_PX;
                }
                Pointer::Scroll { at, delta } => {
                    step.scroll[0] += delta[0];
                    step.scroll[1] += delta[1];
                    step.at = Some(at);
                }
                Pointer::Pinch { at, delta } => {
                    step.pinch = (1.0 + step.pinch) * (1.0 + delta) - 1.0;
                    step.at = Some(at);
                }
                Pointer::Hover { at } | Pointer::Drag { at } => step.at = Some(at),
                _ => {}
            }
        }
        step.held = self.held;
        step
    }
}

/// The composition's handler for one view: GPUI's event as the view's pointer, queued, the producer woken. Runs on
/// the main thread inside GPUI's dispatch; notifies no GPUI view.
fn handler(
    host: Rc<Host>,
    shared: Arc<Shared>,
    input: Input,
) -> impl FnMut(&PlatformInput) -> DispatchEventResult + 'static {
    move |event| {
        let (element, scale) = host.element_points();
        let pointer = (element[2] > 0.0 && element[3] > 0.0)
            .then(|| translate(event, element, scale))
            .flatten();
        let Some(pointer) = pointer else {
            return DispatchEventResult {
                propagate: true,
                default_prevented: false,
            };
        };
        if input.push(pointer) {
            shared.wake();
        }
        DispatchEventResult {
            propagate: false,
            default_prevented: false,
        }
    }
}

impl Surface3d {
    /// Routes the pointer over this view to `input` (main thread, after the view is open): a press, a drag (captured
    /// until its release, on the picture or off it), a release and the wheel reach the scene in the view's own pixels,
    /// each queue that fills wakes one frame, and no GPUI view is notified. Route again to replace the queue;
    /// [`Surface3d::remove`] drops the route with the surface.
    pub fn route_input(&self, window: &mut Window, input: &Input) -> Result<(), Surface3dError> {
        let composition = window
            .enable_window_composition()
            .map_err(|e| Surface3dError::Composition(format!("{e:#}")))?;
        composition
            .on_input(
                self.host.surface.id(),
                handler(
                    self.host.clone(),
                    self.producer.shared.clone(),
                    input.clone(),
                ),
            )
            .map_err(|e| Surface3dError::Composition(format!("input: {e:#}")))
    }

    /// The view's element in window points (x, y from the content's top left, width, height) as last placed, and the
    /// window's scale; `None` before its first placement. A scripted drag aims with it.
    pub fn element_bounds(&self) -> Option<([f32; 4], f32)> {
        let (element, scale) = self.host.element_points();
        (element[2] > 0.0 && element[3] > 0.0).then_some((element, scale))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{
        point, px, Modifiers, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent,
        PinchEvent, ScrollEvent, TouchPhase,
    };

    const ELEMENT: [f32; 4] = [100.0, 40.0, 400.0, 300.0];

    fn down(x: f32, y: f32) -> PlatformInput {
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: point(px(x), px(y)),
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        })
    }

    fn moved(x: f32, y: f32, held: bool) -> PlatformInput {
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(x), px(y)),
            pressed_button: held.then_some(MouseButton::Left),
            modifiers: Modifiers::default(),
        })
    }

    fn up(x: f32, y: f32) -> PlatformInput {
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: point(px(x), px(y)),
            modifiers: Modifiers::default(),
            click_count: 1,
        })
    }

    #[test]
    fn a_window_point_becomes_the_views_own_pixels() {
        assert_eq!(local([100.0, 40.0], ELEMENT, 2.0), [0.0, 0.0]);
        assert_eq!(local([300.0, 190.0], ELEMENT, 2.0), [400.0, 300.0]);
        // a captured drag past the picture's left edge stays a coordinate, not a clamp
        assert_eq!(local([90.0, 40.0], ELEMENT, 1.0), [-10.0, 0.0]);
        assert_eq!(
            translate(&down(150.0, 60.0), ELEMENT, 2.0),
            Some(Pointer::Down {
                at: [100.0, 40.0],
                button: Button::Primary,
                clicks: 1
            })
        );
        assert_eq!(
            translate(&moved(150.0, 60.0, true), ELEMENT, 2.0),
            Some(Pointer::Drag { at: [100.0, 40.0] })
        );
        assert_eq!(
            translate(&moved(150.0, 60.0, false), ELEMENT, 2.0),
            Some(Pointer::Hover { at: [100.0, 40.0] })
        );
        let exit = PlatformInput::MouseExited(MouseExitEvent {
            position: point(px(0.0), px(0.0)),
            pressed_button: None,
            modifiers: Modifiers::default(),
        });
        assert_eq!(translate(&exit, ELEMENT, 2.0), Some(Pointer::Leave));
        // the wheel in pixels, lines at 16 pt; content follows the fingers (a scroll down is a positive y)
        let wheel = PlatformInput::Scroll(ScrollEvent {
            position: point(px(100.0), px(40.0)),
            delta: ScrollDelta::Lines(point(0.0, -2.0)),
            ..ScrollEvent::default()
        });
        assert_eq!(
            translate(&wheel, ELEMENT, 2.0),
            Some(Pointer::Scroll {
                at: [0.0, 0.0],
                delta: [-0.0, 64.0]
            })
        );
    }

    fn pinch(x: f32, y: f32, delta: f32) -> PlatformInput {
        PlatformInput::Pinch(PinchEvent {
            position: point(px(x), px(y)),
            delta,
            modifiers: Modifiers::default(),
            phase: TouchPhase::Moved,
        })
    }

    #[test]
    fn a_synthetic_pinch_reaches_the_view_as_pointer_pinch() {
        // The fork's Pinch was dropped here; it is the view's own pixels and the zoom it adds
        assert_eq!(
            translate(&pinch(150.0, 60.0, 0.1), ELEMENT, 2.0),
            Some(Pointer::Pinch {
                at: [100.0, 40.0],
                delta: 0.1
            })
        );
        assert_eq!(translate(&pinch(150.0, 60.0, f32::NAN), ELEMENT, 2.0), None);
        let input = Input::new();
        let el = |e: &PlatformInput| translate(e, ELEMENT, 2.0).expect("a pinch");
        assert!(
            input.push(el(&pinch(150.0, 60.0, 0.1))),
            "the first pinch wakes"
        );
        // a burst between two frames is one pinch: the zooms multiply, the latest centre stays
        assert!(!input.push(el(&pinch(160.0, 60.0, 0.1))));
        let taken = input.take();
        assert_eq!(taken.len(), 1, "{taken:?}");
        let Pointer::Pinch { at, delta } = taken[0] else {
            panic!("a pinch: {taken:?}");
        };
        assert_eq!(at, [120.0, 40.0]);
        assert!((delta - 0.21).abs() < 1e-6, "delta {delta}");
        assert_eq!(input.counts().coalesced, 1);
        // a pinch rides with the wheel: a view that takes no wheel takes no pinch
        let still = Input::with(Routing {
            hover: false,
            scroll: false,
        });
        assert!(!still.push(el(&pinch(150.0, 60.0, 0.1))));
        assert_eq!(still.counts().queued, 0);
        // a frame folds its pinches into one zoom
        let step = Drag::default().fold(&[
            Pointer::Pinch {
                at: [1.0, 1.0],
                delta: 0.5,
            },
            Pointer::Pinch {
                at: [2.0, 2.0],
                delta: -0.5,
            },
        ]);
        assert!((step.pinch - -0.25).abs() < 1e-6, "pinch {}", step.pinch);
        assert_eq!(step.at, Some([2.0, 2.0]));
    }

    #[test]
    fn moves_coalesce_presses_never_drop_and_each_burst_wakes_once() {
        let input = Input::new();
        let el = |e: &PlatformInput| translate(e, ELEMENT, 2.0).expect("a pointer event");
        assert!(input.push(el(&down(150.0, 60.0))), "the first event wakes");
        for i in 0..50 {
            assert!(
                !input.push(el(&moved(150.0 + i as f32, 60.0, true))),
                "a burst wakes once"
            );
        }
        assert!(!input.push(el(&up(210.0, 60.0))));
        let c = input.counts();
        assert_eq!(
            (c.delivered, c.queued, c.coalesced, c.wakes),
            (52, 3, 49, 1)
        );
        let taken = input.take();
        assert_eq!(taken.len(), 3, "down, the latest drag, up: {taken:?}");
        // the 50th move, at x 199 pt: (199 - 100) * 2 px
        assert_eq!(taken[1], Pointer::Drag { at: [198.0, 40.0] });
        // drained: the next event wakes again
        assert!(input.push(el(&down(150.0, 60.0))));
        assert_eq!(input.counts().taken, 3);
        // hover is not taken by default: a pointer passing over a view at rest wakes nothing
        let quiet = Input::new();
        assert!(!quiet.push(el(&moved(150.0, 60.0, false))));
        assert_eq!(quiet.counts().queued, 0);
        let hovering = Input::with(Routing {
            hover: true,
            scroll: false,
        });
        assert!(hovering.push(el(&moved(150.0, 60.0, false))));
    }

    #[test]
    fn a_full_queue_drops_its_oldest_move_and_keeps_every_press() {
        let input = Input::new();
        for i in 0..QUEUE_MAX {
            // alternate so nothing coalesces
            if i % 2 == 0 {
                input.push(Pointer::Drag {
                    at: [i as f32, 0.0],
                });
            } else {
                input.push(Pointer::Down {
                    at: [0.0, 0.0],
                    button: Button::Secondary,
                    clicks: 1,
                });
            }
        }
        input.push(Pointer::Up {
            at: [1.0, 1.0],
            button: Button::Primary,
        });
        let c = input.counts();
        assert_eq!(c.dropped, 1);
        let taken = input.take();
        assert_eq!(taken.len(), QUEUE_MAX);
        assert_eq!(
            taken[0],
            Pointer::Down {
                at: [0.0, 0.0],
                button: Button::Secondary,
                clicks: 1
            }
        );
        assert!(matches!(taken.last(), Some(Pointer::Up { .. })));
    }

    #[test]
    fn a_drag_folds_into_steps_across_frames() {
        let mut drag = Drag::default();
        let first = drag.fold(&[
            Pointer::Down {
                at: [10.0, 10.0],
                button: Button::Primary,
                clicks: 1,
            },
            Pointer::Drag { at: [30.0, 15.0] },
        ]);
        assert!(first.began && first.held && !first.ended);
        assert_eq!(first.moved, [20.0, 5.0]);
        let second = drag.fold(&[Pointer::Drag { at: [50.0, 15.0] }]);
        assert_eq!(
            (second.moved, second.held, second.began),
            ([20.0, 0.0], true, false)
        );
        let last = drag.fold(&[Pointer::Up {
            at: [52.0, 16.0],
            button: Button::Primary,
        }]);
        assert!(last.ended && !last.held && !last.tapped);
        assert_eq!(last.moved, [2.0, 1.0]);
        // nothing queued: nothing moves
        assert_eq!(drag.fold(&[]), DragStep::default());
        // a press and a release in place is a tap; a secondary button drags nothing
        let tap = drag.fold(&[
            Pointer::Down {
                at: [5.0, 5.0],
                button: Button::Primary,
                clicks: 1,
            },
            Pointer::Up {
                at: [6.0, 5.0],
                button: Button::Primary,
            },
        ]);
        assert!(tap.began && tap.ended && tap.tapped);
        let right = drag.fold(&[
            Pointer::Down {
                at: [5.0, 5.0],
                button: Button::Secondary,
                clicks: 1,
            },
            Pointer::Drag { at: [40.0, 5.0] },
        ]);
        assert!(!right.held && right.moved == [0.0, 0.0]);
    }
}

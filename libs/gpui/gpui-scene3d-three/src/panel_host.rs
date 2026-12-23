//! The GPUI half of a live panel ([`PanelHost`]): its hidden window, the pump that dispatches the scene's routed
//! pointer and draws, and the frames' costs. Part of `panel` (`panel-live`).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::{AnyWindowHandle, App, Keystroke, Window};

use super::{dispatch, dispatch_key, PanelFrame, PanelLink, PanelPointer};

/// Draws the panel window's pending changes (layout and paint) and reads its frame back: device pixels, RGBA,
/// rows top first. The pixels are those the window would present, from the same Metal pipeline.
pub fn read(window: &mut Window, cx: &mut App) -> Result<PanelFrame, String> {
    window.draw(cx).clear(cx);
    let image = window
        .render_to_image()
        .map_err(|e| format!("panel read-back: {e}"))?;
    Ok(PanelFrame {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    })
}

/// What one pump did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pumped {
    /// Pointer events dispatched into the panel.
    pub events: usize,
    /// Whether a frame was drawn, read back and sent to the scene, or is due once the turn's effects have run
    /// ([`PanelHost::pump`] with a draw request).
    pub framed: bool,
}

/// One frame's cost on GPUI's side, ns: the events dispatched since the last frame (with their handlers), the
/// draw (layout and paint) and the read-back (the Metal draw and the copy to the CPU).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PanelCost {
    pub events: u64,
    pub draw: u64,
    pub read: u64,
}

/// The last changed frames' costs on GPUI's side ([`PanelCost`]).
#[derive(Default)]
pub struct PanelCosts {
    rows: Mutex<VecDeque<PanelCost>>,
    /// Every row ever pushed, the dropped ones too.
    pushed: std::sync::atomic::AtomicU64,
}

impl PanelCosts {
    /// How many frames are kept.
    pub const KEEP: usize = 512;

    fn push(&self, row: PanelCost) {
        self.pushed
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut rows) = self.rows.lock() {
            if rows.len() >= Self::KEEP {
                rows.pop_front();
            }
            rows.push_back(row);
        }
    }

    /// How many rows were ever pushed (the kept ones are the last [`PanelCosts::KEEP`]).
    pub fn pushed(&self) -> u64 {
        self.pushed.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The kept frames, oldest first: `[events, draw + read-back]`, ns.
    pub fn rows(&self) -> Vec<[u64; 2]> {
        self.split()
            .iter()
            .map(|c| [c.events, c.draw + c.read])
            .collect()
    }

    /// The kept frames, oldest first, the draw and the read-back apart.
    pub fn split(&self) -> Vec<PanelCost> {
        self.rows
            .lock()
            .map(|r| r.iter().copied().collect())
            .unwrap_or_default()
    }
}

/// Asks for a panel's one frame at the end of the turn's effects ([`PanelHost::set_draw_request`]).
pub type DrawRequest = Rc<dyn Fn(&mut App)>;

/// The GPUI half of a live panel: its window (one that never reaches the screen), the link to the scene, and
/// what its frames cost. Main thread only; the scene's wake ([`PanelLink::on_gpui_wake`]) should end in
/// [`PanelHost::pump`].
pub struct PanelHost {
    window: AnyWindowHandle,
    link: Arc<PanelLink>,
    costs: Arc<PanelCosts>,
    /// Each pump's `[events, draw + read-back]`, the second 0 when it drew nothing.
    pumps: Arc<PanelCosts>,
    frames: Cell<u64>,
    /// Events dispatched since the last frame, ns ([`PanelHost::dispatch`]); the next frame's row carries them.
    dispatched: Cell<u64>,
    /// Moves with no button held are drawn by the notifies they cause, not by the pump.
    moves_by_notify: Cell<bool>,
    /// Asks for a pump's frame at the end of the turn in place of drawing it at once.
    request: RefCell<Option<DrawRequest>>,
}

impl PanelHost {
    pub fn new(window: AnyWindowHandle, link: Arc<PanelLink>) -> PanelHost {
        PanelHost {
            window,
            link,
            costs: Arc::default(),
            pumps: Arc::default(),
            frames: Cell::new(0),
            dispatched: Cell::new(0),
            moves_by_notify: Cell::new(false),
            request: RefCell::new(None),
        }
    }

    /// With `Some`, a pump draws through `request` instead of at once: a [`super::PanelWindow`] (which sets it
    /// when it attaches) draws once at the end of the turn's effects, so a click and the notify its handler
    /// causes share one frame ([`PanelHost::pump`]). `None`: the pump draws at once, as a host that watches no
    /// view needs.
    pub fn set_draw_request(&self, request: Option<DrawRequest>) {
        *self.request.borrow_mut() = request;
    }

    /// With `on`, a pump whose events are all moves with no button held dispatches them and draws nothing: what
    /// they change shows through the notify it causes (GPUI's hover notifies the view it repaints), which a
    /// [`super::PanelWindow`] watching that view draws on the same turn. A pointer held on one row then reads
    /// nothing back. Only for a host whose views' notifies are drawn (a `PanelWindow` that watches every view a
    /// move can change); presses, releases, the wheel and leaves are always drawn by the pump.
    pub fn set_moves_draw_on_notify(&self, on: bool) {
        self.moves_by_notify.set(on);
    }

    /// The last pumps: `[events, draw + read-back]` ns each, the second 0 for a pump that drew nothing.
    pub fn pumps(&self) -> &Arc<PanelCosts> {
        &self.pumps
    }

    pub fn window(&self) -> AnyWindowHandle {
        self.window
    }

    pub fn link(&self) -> &Arc<PanelLink> {
        &self.link
    }

    pub fn costs(&self) -> &Arc<PanelCosts> {
        &self.costs
    }

    /// How many frames were drawn, read back and sent to the scene (a draw scheduled before the last one sent
    /// is covered by it).
    pub fn frames(&self) -> u64 {
        self.frames.get()
    }

    /// Draws the window and reads its frame for the scene (inside the window's update), `events_ns` added to the
    /// row's events. [`super::PanelIme`] calls it when the OS's text input changed the panel's text.
    pub(super) fn frame(
        &self,
        window: &mut Window,
        cx: &mut App,
        events_ns: u64,
    ) -> Result<PanelCost, String> {
        let start = Instant::now();
        window.draw(cx).clear(cx);
        let drawn = Instant::now();
        let image = window
            .render_to_image()
            .map_err(|e| format!("panel read-back: {e}"))?;
        let cost = PanelCost {
            events: self.dispatched.take() + events_ns,
            draw: drawn.duration_since(start).as_nanos() as u64,
            read: drawn.elapsed().as_nanos() as u64,
        };
        self.costs.push(cost);
        self.frames.set(self.frames.get() + 1);
        self.link.send_frame(PanelFrame {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
        });
        Ok(cost)
    }

    /// Dispatches every pointer event the scene routed into the panel window, and draws nothing: the caller draws
    /// the frame ([`PanelHost::refresh`], or the draw request once the turn's effects have run: [`PanelHost::pump`]).
    /// How many events it dispatched.
    pub fn dispatch(&self, cx: &mut App) -> Result<usize, String> {
        let events = self.link.take_pointers();
        self.dispatch_events(&events, cx)?;
        Ok(events.len())
    }

    /// Dispatches `events` into the panel window; how long that took, ns (also carried by the next frame's row).
    fn dispatch_events(&self, events: &[PanelPointer], cx: &mut App) -> Result<u64, String> {
        if events.is_empty() {
            return Ok(0);
        }
        self.window
            .update(cx, |_, window, cx| {
                let start = Instant::now();
                for event in events {
                    dispatch(window, cx, event);
                }
                let ns = start.elapsed().as_nanos() as u64;
                self.dispatched.set(self.dispatched.get() + ns);
                ns
            })
            .map_err(|e| format!("panel window: {e}"))
    }

    /// Dispatches every pointer event the scene routed into the panel window, then draws and reads its frame for
    /// the scene, once. Nothing waiting: nothing drawn. Moves alone, with [`PanelHost::set_moves_draw_on_notify`]
    /// on: dispatched, not drawn (the notify they cause draws). With a draw request ([`PanelHost::set_draw_request`],
    /// every [`super::PanelWindow`]'s host) the frame is drawn with the turn's effects: a click's handler that
    /// notifies the page is in the same one frame, not drawn at once and then again by the notify (two draws and
    /// read-backs a click). Called inside an update (the live pump task's), the draw waits for that update's
    /// effects; called outside one (a headless test's), the dispatch's own update ran them, and the pump draws
    /// only when no notify among them drew. Each pump leaves a row in [`PanelHost::pumps`].
    pub fn pump(&self, cx: &mut App) -> Result<Pumped, String> {
        let drawn = self.frames();
        let events = self.link.take_pointers();
        if events.is_empty() {
            return Ok(Pumped::default());
        }
        let quiet = self.moves_by_notify.get()
            && events
                .iter()
                .all(|e| matches!(e, PanelPointer::Move { pressed: None, .. }));
        let events_ns = self.dispatch_events(&events, cx)?;
        let pumped = |framed| Pumped {
            events: events.len(),
            framed,
        };
        if quiet {
            self.pumps.push(PanelCost {
                events: events_ns,
                ..PanelCost::default()
            });
            return Ok(pumped(false));
        }
        let request = self.request.borrow().clone();
        let cost = match request {
            None => self
                .window
                .update(cx, |_, window, cx| self.frame(window, cx, 0))
                .map_err(|e| format!("panel window: {e}"))??,
            Some(request) if self.frames() == drawn => {
                request(cx);
                // Inside an update this runs nothing (the enclosing update's effects draw the page, once);
                // outside one it runs the requested draw now.
                self.window
                    .update(cx, |_, _, _| ())
                    .map_err(|e| format!("panel window: {e}"))?;
                PanelCost::default()
            }
            Some(_) => PanelCost::default(),
        };
        self.pumps.push(PanelCost {
            events: events_ns,
            ..cost
        });
        Ok(pumped(true))
    }

    /// Draws and reads the panel's frame for the scene (its first frame, or a change of its own: a timer, a
    /// notify the host observed).
    pub fn refresh(&self, cx: &mut App) -> Result<(), String> {
        self.window
            .update(cx, |_, window, cx| self.frame(window, cx, 0).map(|_| ()))
            .map_err(|e| format!("panel window: {e}"))?
    }

    /// One key for the panel, when it holds the keyboard ([`PanelLink::keys`]): dispatched, then the frame read
    /// for the scene. Says whether the panel took the key (`false`: not the panel's, or nothing listened). Esc
    /// (no modifier) is not the panel's: it gives the keyboard back to the host ([`PanelLink::release_keys`])
    /// and blurs the panel, so its focus ring goes and the next press on it takes the keyboard again.
    pub fn key(&self, cx: &mut App, keystroke: &Keystroke) -> Result<bool, String> {
        if !self.link.keys() {
            return Ok(false);
        }
        let escape = keystroke.key == "escape" && !keystroke.modifiers.modified();
        self.window
            .update(cx, |_, window, cx| {
                let start = Instant::now();
                if escape {
                    self.link.release_keys();
                    window.blur(cx);
                    self.frame(window, cx, start.elapsed().as_nanos() as u64)?;
                    return Ok(true);
                }
                let took = dispatch_key(window, cx, keystroke);
                self.frame(window, cx, start.elapsed().as_nanos() as u64)?;
                Ok(took)
            })
            .map_err(|e| format!("panel window: {e}"))?
    }
}

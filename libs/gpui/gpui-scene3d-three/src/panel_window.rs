//! A live panel: a panel window whose own changes reach the scene by themselves. [`PanelHost`] draws the window when
//! the scene routes it a pointer or a key; a panel that changes on its own (a clock that ticks, a log a task fills, a
//! model another part of the app updates, a text field's caret) also needs drawing when it changes. [`PanelWindow`]
//! listens to the window itself (gpui-fast's `Window::on_invalidate`): any notify of a view the window drew, or of an
//! entity those views read, asks for one draw and read-back on GPUI's next turn, however many came in that turn, and
//! the frame goes to the scene through the link. Nothing changes: nothing is drawn, read back or uploaded. The asked
//! draw finds a frame sent since it was asked ([`PanelHost::frames`]: a pointer's, a key's) and skips, so a change is
//! drawn once. (Not `Window::is_dirty`: a test app draws every dirty window when its effects flush, without sending a
//! frame.)
//!
//! The root view is also watched ([`PanelWindow::watch`] names more): its notify draws with the turn's own effects,
//! not on the next turn, which a host's pump and [`PanelHost::set_moves_draw_on_notify`] count on. A key the scene
//! routes is drawn by [`PanelWindow::key`] at once. A pointer is dispatched at once and drawn
//! with the turn's notifies, once, whether the host pumps it through [`PanelWindow::pump`] or its host's
//! [`PanelHost::pump`] (the orb's Beside pane, the episode board): the window gives its host a draw request when it
//! attaches. The dispatch's own notify (a slider's handler changing the page, a click's) comes to the watcher after the
//! dispatch's update ends, so a pump that drew at once drew the page, then the notify drew the same page again (two
//! draws and read-backs for each click and each step of a slider drag). Called inside an update (a task's, a view's),
//! the pump's draw waits for that update's effects; called outside one, the dispatch's own update runs them, and the
//! pump draws only when no notify among them drew.
//! [`PanelWindow::resize`] changes the window's size in place: no frame is sent until the window has the new size,
//! then one is. A window that never takes the size asked (the platform held it to another) is drawn at the size it has
//! after half a second.

use std::cell::Cell;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    point, px, size, App, AsyncApp, Bounds, DisplayId, Entity, Keystroke, Pixels, Render, Size,
    Subscription, Window, WindowBounds, WindowHandle, WindowOptions,
};

use super::{DrawRequest, PanelHost, PanelIme, PanelLink, PanelSize, Pumped};

/// How long the frames wait for a window to take the size it was asked for.
const RESIZE_HOLD: Duration = Duration::from_millis(500);

/// Whether a window of `now` has the size it was asked for: to a point, since a platform may round it to its pixels.
fn took(now: Size<Pixels>, want: PanelSize) -> bool {
    let near = |a: Pixels, b: f32| (f32::from(a) - b).abs() < 1.0;
    near(now.width, want.width) && near(now.height, want.height)
}

/// A panel window that draws itself into the scene when it notifies (see the module doc). Main thread only.
pub struct PanelWindow {
    host: Rc<PanelHost>,
    draws: Rc<Draws>,
    watching: Vec<Subscription>,
}

/// The one draw a turn: who asked, and what came of it.
#[derive(Default)]
struct Draws {
    /// A draw is scheduled for the end of the turn's effects.
    due: Cell<bool>,
    /// A notify asked for the scheduled draw.
    notified: Cell<bool>,
    /// The size the window was asked to take, until it has it (no frame is sent meanwhile).
    resizing: Cell<Option<PanelSize>>,
    /// How many sizes were asked for: a hold's end is for the last one only.
    resizes: Cell<u64>,
    /// The window changed with this many frames sent; its draw is asked for on GPUI's next turn.
    invalidated: Cell<Option<u64>>,
    /// Draws a notify caused, and the ones that failed.
    redraws: Cell<u64>,
    failed: Cell<u64>,
}

impl PanelWindow {
    /// A panel window's options: `size` points, never shown, never focused, on the primary display.
    pub fn options(size_pt: PanelSize) -> WindowOptions {
        Self::options_on(size_pt, None)
    }

    /// The same on `display` (`None`: the primary display). The window draws at that display's scale, so its frames
    /// have the device pixels the scene shows them on: a host passes the display its own window is on.
    pub fn options_on(size_pt: PanelSize, display: Option<DisplayId>) -> WindowOptions {
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.0), px(0.0)),
                size: size(px(size_pt.width), px(size_pt.height)),
            })),
            focus: false,
            show: false,
            display_id: display,
            ..Default::default()
        }
    }

    /// Opens the panel's window ([`PanelWindow::options`]) with `build`'s root view, then [`PanelWindow::attach`].
    pub fn open<V: Render + 'static>(
        cx: &mut App,
        size_pt: PanelSize,
        link: Arc<PanelLink>,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    ) -> Result<PanelWindow, String> {
        Self::open_on(cx, size_pt, None, link, build)
    }

    /// [`PanelWindow::open`] on `display` ([`PanelWindow::options_on`]).
    pub fn open_on<V: Render + 'static>(
        cx: &mut App,
        size_pt: PanelSize,
        display: Option<DisplayId>,
        link: Arc<PanelLink>,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    ) -> Result<PanelWindow, String> {
        let window = cx
            .open_window(Self::options_on(size_pt, display), build)
            .map_err(|e| format!("the panel's window: {e}"))?;
        Self::attach(window, link, cx)
    }

    /// Takes a panel window already open (one that never reaches the screen): listens to the window and watches its
    /// root view, then draws and reads its first frame and sends it to the scene.
    pub fn attach<V: Render + 'static>(
        window: WindowHandle<V>,
        link: Arc<PanelLink>,
        cx: &mut App,
    ) -> Result<PanelWindow, String> {
        let root = window
            .entity(&*cx)
            .map_err(|e| format!("the panel's root view: {e}"))?;
        let mut panel = PanelWindow {
            host: Rc::new(PanelHost::new(window.into(), link)),
            draws: Rc::default(),
            watching: Vec::new(),
        };
        panel.watch(&root, cx);
        panel.set_pump_draws_deferred(true);
        // a size change (PanelWindow::resize) draws once the window has the new size
        let (host, draws) = (Rc::downgrade(&panel.host), panel.draws.clone());
        let bounds = window
            .update(cx, |_, window, cx| {
                cx.observe_window_bounds(window, move |_, _, cx| schedule(&host, &draws, false, cx))
            })
            .map_err(|e| format!("the panel's window: {e}"))?;
        panel.watching.push(bounds);
        // any notify in the window (a model only its views read, a caret's blink) asks for a draw on the next turn
        let (host, draws, app) = (
            Rc::downgrade(&panel.host),
            panel.draws.clone(),
            cx.to_async(),
        );
        let invalidate = window
            .update(cx, move |_, window, _| {
                // told inside the update that dirtied the window, with no `App` at hand: the draw is a task
                window.on_invalidate(move || invalidated(&host, &draws, &app))
            })
            .map_err(|e| format!("the panel's window: {e}"))?;
        panel.watching.push(invalidate);
        panel.host.refresh(cx)?;
        Ok(panel)
    }

    /// With `on` (as the window attaches), a pump of its host's ([`PanelHost::pump`]) draws with the turn's one draw:
    /// the notify a click's handlers cause shares that frame (a click reads the panel back once, not twice). Off: the
    /// host's pump draws at once, and a notify from the pump's handlers draws again.
    pub fn set_pump_draws_deferred(&self, on: bool) {
        let request = on.then(|| {
            let (host, draws) = (Rc::downgrade(&self.host), self.draws.clone());
            Rc::new(move |cx: &mut App| schedule(&host, &draws, false, cx)) as DrawRequest
        });
        self.host.set_draw_request(request);
    }

    /// Changes the window's size to `size_pt` in place (AppKit applies it on a later turn): no frame is sent until the
    /// window has that size, then one is, so the scene never gets a frame of the old size for the new one. A window that
    /// has not taken it after half a second is drawn at the size it has.
    pub fn resize(&self, size_pt: PanelSize, cx: &mut App) -> Result<(), String> {
        let want = size(px(size_pt.width), px(size_pt.height));
        let asked = self
            .host
            .window()
            .update(cx, |_, window, _| {
                // a size still on its way is asked back too
                let asks = window.viewport_size() != want || self.draws.resizing.get().is_some();
                if asks {
                    self.draws.resizing.set(Some(size_pt));
                    window.resize(want);
                }
                asks
            })
            .map_err(|e| format!("the panel's window: {e}"))?;
        if asked {
            let turn = self.draws.resizes.get() + 1;
            self.draws.resizes.set(turn);
            let (host, draws) = (Rc::downgrade(&self.host), self.draws.clone());
            cx.spawn(async move |cx| {
                cx.background_executor().timer(RESIZE_HOLD).await;
                cx.update(|cx| {
                    if draws.resizes.get() == turn && draws.resizing.take().is_some() {
                        schedule(&host, &draws, false, cx);
                    }
                });
            })
            .detach();
        }
        Ok(())
    }

    /// Draws the panel with the turn's own effects when `entity` notifies (a child view, a model its views read), not
    /// on the next turn as any other change in the window is. The root view is watched from the start.
    pub fn watch<T: 'static>(&mut self, entity: &Entity<T>, cx: &mut App) {
        let (host, draws) = (Rc::downgrade(&self.host), self.draws.clone());
        let watching = cx.observe(entity, move |_, cx| schedule(&host, &draws, true, cx));
        self.watching.push(watching);
    }

    /// The host: the window, the link, the frames' costs.
    pub fn host(&self) -> &Rc<PanelHost> {
        &self.host
    }

    /// The host window's input handler for this panel ([`PanelIme`]): register it while the panel holds the keyboard
    /// so the OS's IME composes inside the panel's focused text input.
    pub fn ime(&self) -> PanelIme {
        PanelIme::new(self.host.clone())
    }

    /// Whether a draw is asked for and not yet run (at the end of this turn's effects, or on the next turn).
    pub fn due(&self) -> bool {
        self.draws.due.get() || self.draws.invalidated.get().is_some()
    }

    /// How many frames a notify drew (the first frame and the pointer's and keys' frames not counted).
    pub fn redraws(&self) -> u64 {
        self.draws.redraws.get()
    }

    /// How many of those draws failed (the window closed, the read-back refused).
    pub fn failed(&self) -> u64 {
        self.draws.failed.get()
    }

    /// The pointer the scene routed, dispatched now and drawn once the turn's effects have run, with any notify they
    /// bring (one draw and read-back; [`PanelHost::pump`] with the window's draw request). A draw that fails counts in
    /// [`PanelWindow::failed`].
    pub fn pump(&self, cx: &mut App) -> Result<Pumped, String> {
        self.host.pump(cx)
    }

    /// One key for the panel while it holds the keyboard ([`PanelHost::key`]).
    pub fn key(&self, cx: &mut App, keystroke: &Keystroke) -> Result<bool, String> {
        self.host.key(cx, keystroke)
    }
}

/// The window changed (gpui-fast's `Window::on_invalidate`, inside the update that changed it): asks for its draw on
/// GPUI's next turn, once for each frame count. A frame sent before that turn (a pointer's, a key's, a watched view's
/// notify) already shows the change, so the draw is skipped; a change after a frame was sent asks again.
fn invalidated(host: &Weak<PanelHost>, draws: &Rc<Draws>, app: &AsyncApp) {
    let Some(sent) = host.upgrade().map(|host| host.frames()) else {
        return;
    };
    if draws.invalidated.replace(Some(sent)) == Some(sent) {
        return;
    }
    let (host, draws, cx) = (host.clone(), draws.clone(), app.clone());
    app.foreground_executor()
        .spawn(async move {
            cx.update(|cx| {
                if draws.invalidated.get() == Some(sent) {
                    draws.invalidated.set(None);
                }
                if host.upgrade().is_some_and(|host| host.frames() == sent) {
                    schedule(&host, &draws, true, cx);
                }
            })
        })
        .detach();
}

/// Draws and reads the panel once at the end of the turn's effects (after the effects already queued), however many
/// ask before it runs; [`PanelWindow::redraws`] counts it when a notify asked.
fn schedule(host: &Weak<PanelHost>, draws: &Rc<Draws>, notified: bool, cx: &mut App) {
    if notified {
        draws.notified.set(true);
    }
    if draws.due.replace(true) {
        return;
    }
    let (host, draws) = (host.clone(), draws.clone());
    cx.defer(move |cx| {
        draws.due.set(false);
        let notified = draws.notified.replace(false);
        let Some(host) = host.upgrade() else {
            return;
        };
        if let Some(want) = draws.resizing.get() {
            let now = host
                .window()
                .update(cx, |_, window, _| window.viewport_size())
                .ok();
            if !now.is_some_and(|now| took(now, want)) {
                return; // the resize's bounds change asks again, or the hold's end
            }
            draws.resizing.set(None);
        }
        match host.refresh(cx) {
            Ok(()) if notified => draws.redraws.set(draws.redraws.get() + 1),
            Ok(()) => {}
            Err(_) => draws.failed.set(draws.failed.get() + 1),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_rounded_to_the_pixels_is_the_size_asked() {
        let want = PanelSize::new(480.3, 320.0);
        assert!(took(size(px(480.5), px(320.0)), want));
        assert!(took(size(px(480.0), px(319.5)), want));
        assert!(!took(size(px(470.0), px(320.0)), want));
        assert!(!took(size(px(f32::NAN), px(320.0)), want));
    }
}

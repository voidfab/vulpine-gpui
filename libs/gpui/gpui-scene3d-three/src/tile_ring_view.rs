//! The GPUI half of a ring of live panels (feature `panel-live`): [`RingView`] opens one hidden panel window per
//! tile (`crate::panel::PanelWindow`, drawn and read back whenever its view notifies), a transparent `surface3d` view
//! on the host window's own Metal device whose scene is the [`TileRing`], and the round trip between them: each tile
//! window's frame wakes the scene, the scene's events ([`RingEvent`]) reach the host's callback on GPUI's thread, the
//! host's commands ([`RingCommand`]) wake the scene.
//!
//! The host draws [`RingView::element`] where the ring stands and its own flat card in [`RingSpec::card_rect`] of that
//! element once [`RingEvent::Opened`] comes (hiding the view while its card shows: the 3D view sits between GPUI's base
//! surface and its overlay surface, so a card drawn on the base would be under it). Everything that can refuse (no
//! Metal device under the window, a panel window refused, the 3D view refused) is an `Err` from [`RingView::open`],
//! so the host falls back to a flat page. No vulpine type.

use std::sync::Arc;

use gpui::{
    div, AnyWindowHandle, App, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    Role, SharedString, StatefulInteractiveElement, Styled, Task, Window,
};
use vulpine_gpui_surface::surface3d::input::{Input, Routing};
use vulpine_gpui_surface::{Gpu, Options, Surface3d};

use crate::panel::{PanelLink, PanelWindow};
use crate::tile_ring::{
    RingCommand, RingCounts, RingEvent, RingLight, RingLink, RingSpec, TileRing,
};

/// A ring of live panels in a host window (main thread).
pub struct RingView {
    surface: Option<Surface3d>,
    panels: Vec<PanelWindow>,
    link: Arc<RingLink>,
    counts: Arc<RingCounts>,
    _events: Task<()>,
}

impl RingView {
    /// Opens the ring in `window`: `count` tiles, tile `i`'s view built by `build(i, ..)` in its own panel window,
    /// each event the scene sends handed to `on_event` on GPUI's thread. Run it outside a draw (deferred): it opens
    /// windows.
    pub fn open<V: Render + 'static>(
        window: &mut Window,
        cx: &mut App,
        spec: RingSpec,
        look: RingLight,
        count: usize,
        mut build: impl FnMut(usize, &mut Window, &mut App) -> Entity<V>,
        on_event: impl Fn(RingEvent, &mut App) + 'static,
    ) -> Result<RingView, String> {
        if count == 0 {
            return Err("no tile to stand in the ring".into());
        }
        let gpu = Gpu::for_window(window)
            .map(Arc::new)
            .map_err(|e| format!("no Metal device: {e}"))?;
        let mut panels = Vec::with_capacity(count);
        let mut links = Vec::with_capacity(count);
        let mut texels = (0, 0);
        for i in 0..count {
            let link = PanelLink::new();
            let opened = PanelWindow::open(cx, spec.tile, link.clone(), |w, cx| build(i, w, cx));
            let panel = match opened {
                Ok(panel) => panel,
                Err(e) => {
                    close_panels(&panels, cx);
                    return Err(e);
                }
            };
            // the first frame tells the texture's size; it goes back in the link for the scene's first draw
            if let Some(frame) = link.take_frame() {
                texels = (frame.width, frame.height);
                link.send_frame(frame);
            }
            panels.push(panel);
            links.push(link);
        }
        if texels.0 == 0 {
            close_panels(&panels, cx);
            return Err("the tiles drew no first frame".into());
        }
        let input = Input::with(Routing {
            hover: true,
            scroll: false,
        });
        let link = RingLink::new();
        let counts = Arc::new(RingCounts::default());
        let (scene_links, scene_link, scene_input, scene_counts) =
            (links.clone(), link.clone(), input.clone(), counts.clone());
        let options = Options {
            name: "tile-ring".into(),
            transparent: true,
            ..Options::default()
        };
        let surface = Surface3d::open_on_producer_with(window, gpu, options, move |gpu, _| {
            let mut ring = TileRing::open(gpu, spec, look, texels, scene_links, scene_link)
                .with_input(scene_input);
            ring.counts = scene_counts;
            ring
        });
        let surface = match surface {
            Ok(surface) => surface,
            Err(e) => {
                close_panels(&panels, cx);
                return Err(format!("the 3D view: {e}"));
            }
        };
        if let Err(e) = surface.route_input(window, &input) {
            surface.remove(window);
            close_panels(&panels, cx);
            return Err(format!("the pointer is not routed: {e}"));
        }
        for panel_link in &links {
            let waker = surface.waker();
            panel_link.on_scene_wake(move || waker.wake());
        }
        let waker = surface.waker();
        link.on_scene_wake(move || waker.wake());
        let (tx, rx) = async_channel::bounded::<()>(1);
        link.on_gpui_wake(move || {
            let _ = tx.try_send(());
        });
        let events = link.clone();
        let task = cx.spawn(async move |cx| {
            while rx.recv().await.is_ok() {
                for event in events.take_events() {
                    cx.update(|cx| on_event(event, cx));
                }
            }
        });
        Ok(RingView {
            surface: Some(surface),
            panels,
            link,
            counts,
            _events: task,
        })
    }

    /// The ring where it stands: a box the 3D view fills, its pointer routed to the scene, named for a screen reader.
    pub fn element(
        &self,
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
    ) -> impl IntoElement {
        let id: SharedString = id.into();
        div()
            .id(id)
            .role(Role::Image)
            .aria_label(name.into())
            .size_full()
            .children(self.surface.as_ref().map(|s| s.layout_canvas(true)))
    }

    /// Hides the 3D view (while the host's card covers it); its element shows it again when it is next laid out.
    pub fn hide(&self) {
        if let Some(surface) = &self.surface {
            surface.hide();
        }
    }

    /// Asks the ring for one frame (after the host changed what it shows).
    pub fn wake(&self) {
        if let Some(surface) = &self.surface {
            surface.request_frame();
        }
    }

    /// One command for the scene.
    pub fn command(&self, command: RingCommand) {
        self.link.command(command);
    }

    /// What the scene counts.
    pub fn counts(&self) -> &Arc<RingCounts> {
        &self.counts
    }

    /// The tiles' panel windows (their redraws, their hosts).
    pub fn panels(&self) -> &[PanelWindow] {
        &self.panels
    }

    /// Takes the ring out of `window`: the 3D view removed, every tile's panel window closed.
    pub fn close(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(surface) = self.surface.take() {
            surface.remove(window);
        }
        close_panels(&self.panels, cx);
        self.panels.clear();
    }
}

fn close_panels(panels: &[PanelWindow], cx: &mut App) {
    for panel in panels {
        let handle: AnyWindowHandle = panel.host().window();
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

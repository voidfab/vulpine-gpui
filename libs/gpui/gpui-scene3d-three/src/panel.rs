//! GPUI in a three-rs scene: a live GPUI subtree drawn into a texture a three-rs material
//! samples on any mesh, and the pointer routed back through the scene into that subtree's hitboxes. The GPUI
//! equivalent of HTML on a canvas.
//!
//! The subtree lives in a GPUI window of its own that never reaches the screen (its own layout, hitboxes, focus and
//! accessibility tree), so the host's real mouse and the panel's routed one never fight over one window's state.
//!
//! - **Pixels, GPUI to the scene.** The host draws the panel's window when it changed and hands its frame (RGBA,
//!   rows top first, device pixels) to [`PanelTexture::upload`]: the rows go into a three-rs texture the scene's
//!   material samples, flipped so the window's top is the texture's `v = 1` (three's UV convention), sRGB-tagged so
//!   the scene draws the window's colors as they are. No upload while the panel rests.
//! - **The pointer, the scene to GPUI.** A pointer over the scene ([`ScenePointer`], in the canvas's own pixels) is
//!   raycast against the panel's mesh ([`pick`]); the hit's UV is a point in the panel's window ([`panel_point`]);
//!   [`PanelRoute`] turns the scene's pointer stream into the panel's ([`PanelPointer`]: enter and leave, a press
//!   captured until its release even when the ray leaves the mesh, the wheel) and [`platform_input`] /
//!   [`dispatch`] hand each to the window's own event dispatch, so GPUI's hover, active, click and scroll run as
//!   they do under a real mouse.
//! - **The keyboard.** A press on the panel's mesh gives the panel the keyboard and a press off it gives it back
//!   ([`PanelRoute::keys`], [`PanelLink::keys`]); while it holds it, the host hands each key to the panel's window
//!   ([`dispatch_key`]), so Tab walks the panel's own tab stops, Enter presses the focused control and a focused
//!   text input takes the key's character. Esc gives the keyboard back from GPUI's side ([`PanelHost::key`]). A host
//!   offers the keys from a keystroke interceptor (`App::intercept_keystrokes`), not an element's key listener:
//!   interceptors run before the window's key bindings, and a bound key (gpui-kit's `Root` binds Tab) never reaches
//!   a listener. While the panel holds the keyboard the scene draws a focus ring round it
//!   (`panel_stage::PanelStage`). IME composition is the OS's text input, not keys: while the panel holds the
//!   keyboard the host registers [`PanelIme`] as its own window's input handler, and it hands each call to the
//!   panel's focused text input, so Japanese input composes in place inside the panel.
//! - **Threads.** A three-rs scene is `Rc`-based and lives on its producer thread; GPUI lives on the main thread.
//!   [`PanelLink`] carries routed pointer events one way and the panel's latest frame the other.
//!
//! The window's frame comes from GPUI's own Metal renderer (`Window::render_to_image`). A shipped window reads it with
//! [`read`] and [`PanelHost`] (feature `panel-live`, which turns on gpui-fast's `offscreen-image`); a test reads the
//! same pixels through its gate's capture. A panel that changes on its own (a clock, a log a task fills, a text
//! field's caret) is a [`PanelWindow`]: any notify in its window (gpui-fast's `Window::on_invalidate`) draws it into
//! the scene by GPUI's next turn, and nothing is drawn while nothing notifies. No vulpine type; it depends on three-rs
//! and gpui-fast only.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// The panel window's size in logical points (GPUI's pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelSize {
    pub width: f32,
    pub height: f32,
}

impl PanelSize {
    pub const fn new(width: f32, height: f32) -> PanelSize {
        PanelSize { width, height }
    }
}

/// A point in the panel window for a UV on its mesh: `u` runs left to right, `v` bottom to top (three's
/// convention), the window's points top to bottom. UVs past 0..1 (a mesh that repeats) are clamped to the window.
pub fn panel_point(uv: [f64; 2], size: PanelSize) -> [f32; 2] {
    let u = uv[0].clamp(0.0, 1.0) as f32;
    let v = uv[1].clamp(0.0, 1.0) as f32;
    [u * size.width, (1.0 - v) * size.height]
}

/// A pointer's button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelButton {
    Primary,
    Secondary,
    Middle,
}

/// One pointer event over the scene, in the canvas's own pixels (0, 0 at its top left).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScenePointer {
    Move {
        at: [f64; 2],
    },
    Down {
        at: [f64; 2],
        button: PanelButton,
        clicks: u32,
    },
    Up {
        at: [f64; 2],
        button: PanelButton,
    },
    /// A wheel or trackpad scroll, in points (positive `y` scrolls the content down, as GPUI's pixel delta).
    Wheel {
        at: [f64; 2],
        delta: [f32; 2],
    },
    /// The pointer left the canvas.
    Leave,
}

/// One pointer event for the panel's window, in its logical points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelPointer {
    Move {
        at: [f32; 2],
        pressed: Option<PanelButton>,
    },
    Down {
        at: [f32; 2],
        button: PanelButton,
        clicks: u32,
    },
    Up {
        at: [f32; 2],
        button: PanelButton,
        clicks: u32,
    },
    Wheel {
        at: [f32; 2],
        delta: [f32; 2],
    },
    Leave {
        at: [f32; 2],
    },
}

/// Where a ray met the panel's mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelHit {
    /// The mesh's UV at the hit.
    pub uv: [f64; 2],
    /// The point in the panel's window ([`panel_point`]).
    pub at: [f32; 2],
    /// The hit in world space.
    pub world: [f64; 3],
    /// From the camera to the hit, world units.
    pub distance: f64,
}

/// What [`PanelRoute::route`] did with one scene event.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Routed {
    /// The events for the panel's window, in order.
    pub events: Vec<PanelPointer>,
    /// Whether the panel took the event (it was over the panel, or the panel holds a press), so the scene's own
    /// controls (an orbit) leave it alone.
    pub consumed: bool,
    /// The keyboard changed hands: `Some(true)` a press on the panel gave it the keyboard, `Some(false)` a press off
    /// it gave the keyboard back to the scene.
    pub keys: Option<bool>,
}

/// The scene's pointer stream turned into the panel's: a move over the mesh is a move in the window, leaving the mesh
/// is a leave, a press over the mesh is captured until its release (a drag that leaves the mesh still reaches the
/// window, at the last point it was over), and a wheel over the mesh scrolls under the pointer. A press over the mesh
/// gives the panel the keyboard; a press off it gives the keyboard back.
#[derive(Clone, Debug, Default)]
pub struct PanelRoute {
    over: bool,
    captured: Option<PanelButton>,
    clicks: u32,
    last: Option<[f32; 2]>,
    keys: bool,
}

impl PanelRoute {
    pub fn new() -> PanelRoute {
        PanelRoute::default()
    }

    /// Whether the pointer is over the panel.
    pub fn over(&self) -> bool {
        self.over
    }

    /// The button the panel holds a press of.
    pub fn captured(&self) -> Option<PanelButton> {
        self.captured
    }

    /// Whether the panel holds the keyboard (the last press landed on it).
    pub fn keys(&self) -> bool {
        self.keys
    }

    /// Says who holds the keyboard when the other side changed it (Esc in the panel gave it back): the next press
    /// on the panel takes it again.
    pub fn set_keys(&mut self, keys: bool) {
        self.keys = keys;
    }

    fn take_keys(&mut self, keys: bool, out: &mut Routed) {
        if self.keys != keys {
            self.keys = keys;
            out.keys = Some(keys);
        }
    }

    /// Routes one scene event. `hit` raycasts a canvas point against the panel's mesh ([`pick`] with the scene's
    /// camera).
    pub fn route(
        &mut self,
        event: ScenePointer,
        mut hit: impl FnMut([f64; 2]) -> Option<PanelHit>,
    ) -> Routed {
        let mut out = Routed::default();
        match event {
            ScenePointer::Move { at } => match hit(at) {
                Some(h) => {
                    self.over = true;
                    self.last = Some(h.at);
                    out.events.push(PanelPointer::Move {
                        at: h.at,
                        pressed: self.captured,
                    });
                    out.consumed = true;
                }
                None => {
                    if let (Some(button), Some(last)) = (self.captured, self.last) {
                        out.events.push(PanelPointer::Move {
                            at: last,
                            pressed: Some(button),
                        });
                        out.consumed = true;
                    } else {
                        self.leave(&mut out);
                    }
                }
            },
            ScenePointer::Down { at, button, clicks } => {
                if let Some(h) = hit(at) {
                    if self.last != Some(h.at) || !self.over {
                        out.events.push(PanelPointer::Move {
                            at: h.at,
                            pressed: self.captured,
                        });
                    }
                    self.over = true;
                    self.last = Some(h.at);
                    self.captured = Some(button);
                    self.clicks = clicks.max(1);
                    out.events.push(PanelPointer::Down {
                        at: h.at,
                        button,
                        clicks: self.clicks,
                    });
                    out.consumed = true;
                    self.take_keys(true, &mut out);
                } else {
                    self.leave(&mut out);
                    self.take_keys(false, &mut out);
                }
            }
            ScenePointer::Up { at, button } => {
                if self.captured == Some(button) {
                    let landed = hit(at);
                    let point = landed.map(|h| h.at).or(self.last).unwrap_or([0.0, 0.0]);
                    out.events.push(PanelPointer::Up {
                        at: point,
                        button,
                        clicks: self.clicks,
                    });
                    self.captured = None;
                    out.consumed = true;
                    match landed {
                        Some(h) => {
                            self.over = true;
                            self.last = Some(h.at);
                        }
                        None => self.leave(&mut out),
                    }
                }
            }
            ScenePointer::Wheel { at, delta } => {
                if let Some(h) = hit(at) {
                    if self.last != Some(h.at) || !self.over {
                        out.events.push(PanelPointer::Move {
                            at: h.at,
                            pressed: self.captured,
                        });
                    }
                    self.over = true;
                    self.last = Some(h.at);
                    out.events.push(PanelPointer::Wheel { at: h.at, delta });
                    out.consumed = true;
                } else if self.captured.is_none() {
                    self.leave(&mut out);
                }
            }
            ScenePointer::Leave => {
                if self.captured.is_none() {
                    self.leave(&mut out);
                }
            }
        }
        out
    }

    fn leave(&mut self, out: &mut Routed) {
        if self.over {
            out.events.push(PanelPointer::Leave {
                at: self.last.unwrap_or([-1.0, -1.0]),
            });
        }
        self.over = false;
    }
}

/// What changed between two frames: the rectangles a texture on the device writes alone.
#[path = "panel_damage.rs"]
mod damaged;
pub use damaged::{damage, PanelRect, BAND_GAP, DAMAGE_MAX};

/// A frame of the panel's window: RGBA bytes, rows top first, `width` x `height` device pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The two ways across the thread line between a scene's producer and GPUI's main thread: routed pointer events to
/// GPUI, the panel's latest frame to the scene (a newer frame replaces one the scene has not taken: only the latest
/// is ever uploaded). `wake_gpui` / `wake_scene` are the host's (a channel into GPUI's foreground, the view's
/// `FrameWaker`); each side calls the other's when it leaves work.
#[derive(Default)]
pub struct PanelLink {
    pointers: Mutex<VecDeque<PanelPointer>>,
    keys: AtomicBool,
    frame: Mutex<(u64, Option<PanelFrame>)>,
    wake_gpui: Mutex<Option<Waker>>,
    wake_scene: Mutex<Option<Waker>>,
}

/// A side's wake, called from the other side's thread.
type Waker = Box<dyn Fn() + Send>;

impl PanelLink {
    /// The most moves and wheels the link holds with the rest. When it is full the oldest move goes, then the oldest
    /// wheel; with neither to drop, a new move or wheel is dropped. A press, a release and a leave are never lost: they
    /// go in past the mark.
    pub const QUEUE_MAX: usize = 256;

    pub fn new() -> Arc<PanelLink> {
        Arc::new(PanelLink::default())
    }

    pub fn on_gpui_wake(&self, wake: impl Fn() + Send + 'static) {
        if let Ok(mut slot) = self.wake_gpui.lock() {
            *slot = Some(Box::new(wake));
        }
    }

    pub fn on_scene_wake(&self, wake: impl Fn() + Send + 'static) {
        if let Ok(mut slot) = self.wake_scene.lock() {
            *slot = Some(Box::new(wake));
        }
    }

    /// The scene's side: routed events for GPUI.
    pub fn send_pointers(&self, events: impl IntoIterator<Item = PanelPointer>) {
        let mut sent = false;
        if let Ok(mut queue) = self.pointers.lock() {
            for event in events {
                if queue.len() >= Self::QUEUE_MAX {
                    let minor = |e: &PanelPointer| {
                        matches!(e, PanelPointer::Move { .. } | PanelPointer::Wheel { .. })
                    };
                    let oldest = queue
                        .iter()
                        .position(|e| matches!(e, PanelPointer::Move { .. }))
                        .or_else(|| queue.iter().position(minor));
                    match oldest {
                        Some(i) => {
                            queue.remove(i);
                        }
                        None if minor(&event) => continue,
                        None => {}
                    }
                }
                queue.push_back(event);
                sent = true;
            }
        }
        if sent
            && let Ok(wake) = self.wake_gpui.lock()
            && let Some(wake) = wake.as_ref()
        {
            wake();
        }
    }

    /// The scene's side: whether the panel holds the keyboard ([`Routed::keys`]); GPUI is woken to take it.
    pub fn set_keys(&self, keys: bool) {
        if self.keys.swap(keys, Relaxed) != keys
            && let Ok(wake) = self.wake_gpui.lock()
            && let Some(wake) = wake.as_ref()
        {
            wake();
        }
    }

    /// GPUI's side: the panel gives the keyboard back (Esc); the scene is woken to drop its focus ring.
    pub fn release_keys(&self) {
        if self.keys.swap(false, Relaxed)
            && let Ok(wake) = self.wake_scene.lock()
            && let Some(wake) = wake.as_ref()
        {
            wake();
        }
    }

    /// GPUI's side: whether keys go to the panel.
    pub fn keys(&self) -> bool {
        self.keys.load(Relaxed)
    }

    /// GPUI's side: every event waiting, oldest first.
    pub fn take_pointers(&self) -> Vec<PanelPointer> {
        self.pointers
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }

    /// GPUI's side: the panel's newest frame.
    pub fn send_frame(&self, frame: PanelFrame) {
        if let Ok(mut slot) = self.frame.lock() {
            slot.0 = slot.0.saturating_add(1);
            slot.1 = Some(frame);
        }
        if let Ok(wake) = self.wake_scene.lock()
            && let Some(wake) = wake.as_ref()
        {
            wake();
        }
    }

    /// The scene's side: the frame to upload, if a new one came.
    pub fn take_frame(&self) -> Option<PanelFrame> {
        self.take_numbered_frame().map(|(_, frame)| frame)
    }

    /// Take the same single pending frame as [`Self::take_frame`], with its
    /// one-based publication number. Coalesced frames still count, so a
    /// consumer can tell whether a particular update reached its texture.
    pub fn take_numbered_frame(&self) -> Option<(u64, PanelFrame)> {
        let mut slot = self.frame.lock().ok()?;
        Some((slot.0, slot.1.take()?))
    }
}

#[cfg(feature = "panel")]
pub use three::{pick, PanelTexture};

/// The panel's texture on the scene's own device: a changed rectangle written alone.
#[cfg(feature = "panel")]
#[path = "panel_upload.rs"]
mod upload;

#[cfg(feature = "panel")]
mod three {
    use std::cell::{Cell, RefCell};

    use three_rs::{ColorSpace, MinFilter, ObjectRef, Raycaster, Texture, TextureFilter, Vector2};
    use vulpine_gpui_surface::surface3d::wgpu;

    use super::upload::DeviceSide;
    use super::{damage, panel_point, PanelFrame, PanelHit, PanelRect, PanelSize};

    /// The panel's texture: the window's frame as a three-rs texture any material's `map` can take, sRGB, linear
    /// filtered with a mip chain (a panel seen at a slant or far off stays legible), regenerated on each upload.
    ///
    /// Made with [`PanelTexture::on_device`] it lives on the scene's device and [`PanelTexture::update`] writes only
    /// what changed since the last frame (and the mips under it); made with [`PanelTexture::new`] three-rs uploads it,
    /// the whole image on every change.
    pub struct PanelTexture {
        texture: Texture,
        texels: (u32, u32),
        size: PanelSize,
        uploads: Cell<u64>,
        bytes: Cell<u64>,
        device: Option<DeviceSide>,
        /// The frame on the device now ([`PanelTexture::update`] compares the next one with it).
        shown: RefCell<Option<PanelFrame>>,
        damaged: RefCell<Vec<PanelRect>>,
    }

    /// A texture has a texel, even for a window with no area yet.
    fn at_least_one((w, h): (u32, u32)) -> (u32, u32) {
        (w.max(1), h.max(1))
    }

    impl PanelTexture {
        /// A texture of `texels` (the window's device pixels, 1 x 1 at least) for a window of `size` points, clear until
        /// the first upload.
        pub fn new(texels: (u32, u32), size: PanelSize) -> PanelTexture {
            let texels = at_least_one(texels);
            let (w, h) = texels;
            let texture = Texture::data_rgba8(w, h, vec![0; w as usize * h as usize * 4]);
            texture.set_color_space(ColorSpace::Srgb);
            texture.set_mag_filter(TextureFilter::Linear);
            texture.set_min_filter(MinFilter::LinearMipmapLinear);
            texture.set_generate_mipmaps(true);
            PanelTexture {
                texture,
                texels,
                size,
                uploads: Cell::new(0),
                bytes: Cell::new(0),
                device: None,
                shown: RefCell::new(None),
                damaged: RefCell::new(Vec::new()),
            }
        }

        /// A texture of `texels` for a window of `size` points on the scene's own `device` (the one its renderer was
        /// made with), clear until the first upload: the panel writes it itself, so [`PanelTexture::update`] writes
        /// only the rectangles that changed and rebuilds only the mips under them.
        pub fn on_device(
            device: &wgpu::Device,
            queue: &wgpu::Queue,
            texels: (u32, u32),
            size: PanelSize,
        ) -> PanelTexture {
            let texels = at_least_one(texels);
            let side = DeviceSide::new(device, queue, texels);
            let texture = Texture::external(side.texture().clone(), ColorSpace::Srgb);
            texture.set_mag_filter(TextureFilter::Linear);
            texture.set_min_filter(MinFilter::LinearMipmapLinear);
            PanelTexture {
                texture,
                texels,
                size,
                uploads: Cell::new(0),
                bytes: Cell::new(0),
                device: Some(side),
                shown: RefCell::new(None),
                damaged: RefCell::new(Vec::new()),
            }
        }

        /// The texture, for a material's `map` (a handle: every clone is this texture).
        pub fn texture(&self) -> Texture {
            self.texture.clone()
        }

        /// The window's size in points.
        pub fn size(&self) -> PanelSize {
            self.size
        }

        /// The texture's size in texels.
        pub fn texels(&self) -> (u32, u32) {
            self.texels
        }

        /// How many frames were uploaded.
        pub fn uploads(&self) -> u64 {
            self.uploads.get()
        }

        /// How many bytes of frames went to the texture's top level, all uploads together.
        pub fn uploaded_bytes(&self) -> u64 {
            self.bytes.get()
        }

        /// The rectangles the last upload wrote (the whole frame for a texture three-rs uploads).
        pub fn last_damage(&self) -> Vec<PanelRect> {
            self.damaged.borrow().clone()
        }

        fn check(&self, frame: &PanelFrame) -> Result<(), String> {
            if (frame.width, frame.height) != self.texels {
                return Err(format!(
                    "a {}x{} frame for a {}x{} panel texture",
                    frame.width, frame.height, self.texels.0, self.texels.1
                ));
            }
            let row = frame.width as usize * 4;
            if frame.rgba.len() != row * frame.height as usize {
                return Err(format!(
                    "{} bytes for a {}x{} frame",
                    frame.rgba.len(),
                    frame.width,
                    frame.height
                ));
            }
            Ok(())
        }

        fn wrote(&self, bytes: u64, rects: Vec<PanelRect>) {
            self.uploads.set(self.uploads.get() + 1);
            self.bytes.set(self.bytes.get() + bytes);
            *self.damaged.borrow_mut() = rects;
        }

        /// Puts the window's next frame into the texture, as [`PanelTexture::upload`] does, but on the device
        /// ([`PanelTexture::on_device`]) writes only the rectangles that differ from the frame shown now ([`damage`])
        /// and keeps this one to compare the next with. The same frame again writes nothing.
        pub fn update(&self, frame: PanelFrame) -> Result<(), String> {
            let Some(side) = &self.device else {
                return self.upload(&frame);
            };
            self.check(&frame)?;
            let rects = match self.shown.borrow().as_ref() {
                Some(shown) => damage(shown, &frame),
                None => vec![PanelRect::whole(frame.width, frame.height)],
            };
            if !rects.is_empty() {
                let bytes = side.write(&frame, &rects);
                self.wrote(bytes, rects);
            }
            *self.shown.borrow_mut() = Some(frame);
            Ok(())
        }

        /// Puts one frame of the window into the texture (written to the GPU at the scene's next render). The rows
        /// are flipped so the window's top is `v = 1`. A frame of another size is refused: the texture keeps its
        /// size for its life, so a panel that resizes makes a new one.
        pub fn upload(&self, frame: &PanelFrame) -> Result<(), String> {
            self.check(frame)?;
            let whole = vec![PanelRect::whole(frame.width, frame.height)];
            if let Some(side) = &self.device {
                let bytes = side.write(frame, &whole);
                self.wrote(bytes, whole);
                *self.shown.borrow_mut() = Some(frame.clone());
                return Ok(());
            }
            let row = frame.width as usize * 4;
            let mut rows = Vec::with_capacity(frame.rgba.len());
            for line in frame.rgba.chunks_exact(row).rev() {
                rows.extend_from_slice(line);
            }
            self.texture.set_data(rows);
            self.wrote(frame.rgba.len() as u64, whole);
            Ok(())
        }
    }

    /// Raycasts the canvas point `at` (pixels, 0, 0 at the top left of a `viewport`-sized canvas) from `camera`
    /// against `panel` (a mesh with a `uv` attribute, and its children), nearest hit first. The camera's and the
    /// mesh's world matrices are brought up to date first, so a pick before the first render agrees with it.
    pub fn pick(
        camera: &mut three_rs::PerspectiveCamera,
        viewport: [f64; 2],
        at: [f64; 2],
        panel: &ObjectRef,
        size: PanelSize,
    ) -> Option<PanelHit> {
        if viewport[0] <= 0.0 || viewport[1] <= 0.0 {
            return None;
        }
        camera.update_matrix_world();
        panel.update_world_matrix(true, true);
        let ndc = Vector2::new(
            at[0] / viewport[0] * 2.0 - 1.0,
            -(at[1] / viewport[1]) * 2.0 + 1.0,
        );
        let mut raycaster = Raycaster::default();
        raycaster.set_from_camera(&ndc, &*camera);
        raycaster
            .intersect_object(panel, true)
            .into_iter()
            .find_map(|hit| {
                let uv = hit.uv?;
                let uv = [uv.x, uv.y];
                Some(PanelHit {
                    uv,
                    at: panel_point(uv, size),
                    world: [hit.point.x, hit.point.y, hit.point.z],
                    distance: hit.distance,
                })
            })
    }
}

#[cfg(feature = "panel")]
pub use window::{dispatch, dispatch_key, platform_input};

#[cfg(feature = "panel")]
mod window {
    use gpui::{
        point, px, App, DispatchEventResult, KeyUpEvent, Keystroke, Modifiers, MouseButton,
        MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, ScrollDelta,
        ScrollEvent, ScrollSource, TouchPhase, Window,
    };

    use super::{PanelButton, PanelPointer};

    fn button(b: PanelButton) -> MouseButton {
        match b {
            PanelButton::Primary => MouseButton::Left,
            PanelButton::Secondary => MouseButton::Right,
            PanelButton::Middle => MouseButton::Middle,
        }
    }

    /// The platform's event for one panel event, at the panel window's points.
    pub fn platform_input(event: &PanelPointer) -> PlatformInput {
        let at = |p: [f32; 2]| point(px(p[0]), px(p[1]));
        let modifiers = Modifiers::default();
        match *event {
            PanelPointer::Move { at: p, pressed } => PlatformInput::MouseMove(MouseMoveEvent {
                position: at(p),
                pressed_button: pressed.map(button),
                modifiers,
            }),
            PanelPointer::Down {
                at: p,
                button: b,
                clicks,
            } => PlatformInput::MouseDown(MouseDownEvent {
                button: button(b),
                position: at(p),
                modifiers,
                click_count: clicks as usize,
                first_mouse: false,
            }),
            PanelPointer::Up {
                at: p,
                button: b,
                clicks,
            } => PlatformInput::MouseUp(MouseUpEvent {
                button: button(b),
                position: at(p),
                modifiers,
                click_count: clicks as usize,
            }),
            PanelPointer::Wheel { at: p, delta } => PlatformInput::Scroll(ScrollEvent {
                position: at(p),
                delta: ScrollDelta::Pixels(point(px(delta[0]), px(delta[1]))),
                modifiers,
                touch_phase: TouchPhase::Moved,
                source: ScrollSource::Pointer,
            }),
            PanelPointer::Leave { at: p } => PlatformInput::MouseExited(MouseExitEvent {
                position: at(p),
                pressed_button: None,
                modifiers,
            }),
        }
    }

    /// Hands one panel event to the panel window's own dispatch (its hitboxes, hover, active and click state, its
    /// scroll containers), as the platform hands a real one.
    pub fn dispatch(
        window: &mut Window,
        cx: &mut App,
        event: &PanelPointer,
    ) -> DispatchEventResult {
        window.dispatch_event(platform_input(event), cx)
    }

    /// Hands one key to the panel window as the platform hands a press (down, then up), so the panel's own bindings
    /// run (Tab through its tab stops, Enter or Space on its focused control, a text input's Backspace, arrows,
    /// selection, copy and paste) and a key no binding took types its character into the focused text input, as the
    /// platform's text input does. Says whether the panel took it (a binding or listener stopped it, or a text input
    /// took its character).
    pub fn dispatch_key(window: &mut Window, cx: &mut App, keystroke: &Keystroke) -> bool {
        let down = window.dispatch_keystroke(keystroke.clone(), cx);
        let up = window.dispatch_event(
            PlatformInput::KeyUp(KeyUpEvent {
                keystroke: keystroke.clone(),
            }),
            cx,
        );
        down || !up.propagate
    }
}

#[cfg(feature = "panel-live")]
pub use ime::PanelIme;
#[cfg(feature = "panel-live")]
pub use live::{read, DrawRequest, PanelCost, PanelCosts, PanelHost, Pumped};
#[cfg(feature = "panel-live")]
pub use window_live::PanelWindow;

/// A panel window that draws itself into the scene when it notifies.
#[cfg(feature = "panel-live")]
#[path = "panel_window.rs"]
mod window_live;

/// The OS's text input (IME composition, typed text) handed from the host's window to the panel's focused input.
#[cfg(feature = "panel-live")]
#[path = "panel_ime.rs"]
mod ime;

/// The shipped read-back: a panel window drawn and its frame read from GPUI's Metal renderer outside any test build
/// (gpui-fast's `offscreen-image`), and the host that runs the round trip on GPUI's thread.
#[cfg(feature = "panel-live")]
#[path = "panel_host.rs"]
mod live;

#[cfg(test)]
#[path = "panel_tests.rs"]
mod tests;

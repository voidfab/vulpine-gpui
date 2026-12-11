//! iOS (experimental): a wgpu Metal surface on a UIView-owned CAMetalLayer placed over gpui-fast-ios's own Metal view.
//! The macOS engine (`surface3d`) composes its layer between GPUI's base and overlay layers through the fork's window
//! composition; gpui-fast-ios has no such hook, so this host is a child UIView above GPUI's view: the surface draws
//! over whatever GPUI drew in that rectangle, takes no touches, and follows a `canvas` element's bounds (position,
//! size, scale, rotation: every GPUI relayout places it again).
//!
//! The producer is one thread: it opens the device, builds the scene, and draws while the surface is active, shown and
//! sized. It is paced either by the drawable (`Pace::Free`: `nextDrawable` blocks until the display frees one) or by a
//! CADisplayLink's ticks (`Pace::Link`, the only way an iPhone is asked for more than 60 Hz). The host must call
//! [`UiSurface::set_active`] `false` when the app leaves the foreground: iOS ends a process that submits GPU work in
//! the background. Nothing here names a scene, an asset or a product.
//!
//! A scene that stands still says so ([`DeviceFrame::rest`]): the producer then draws nothing more, and a display link
//! pauses itself at its next tick, until the host calls [`UiSurface::wake`] (its inputs changed) or the surface is
//! placed at a new size, paced again or made active again. A still scene costs no frame at all.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use gpui::{canvas, App, Bounds, Pixels, Styled, Window};
use objc2::encode::{Encode, Encoding};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub use wgpu;

/// What paces the producer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pace {
    /// The drawable alone: a frame as soon as the layer hands one out.
    Free,
    /// A CADisplayLink asked for `fps` (its preferred and maximum rate; the minimum is half of it).
    Link { fps: f32 },
}

#[derive(Clone, Debug)]
pub struct Options {
    pub name: String,
    /// Scene RGB is premultiplied by alpha on a transparent surface.
    pub transparent: bool,
    pub pace: Pace,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            name: "uisurface".into(),
            transparent: true,
            pace: Pace::Free,
        }
    }
}

/// One frame handed to the scene on the producer thread.
pub struct DeviceFrame<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub target: &'a wgpu::TextureView,
    pub format: wgpu::TextureFormat,
    pub size: (u32, u32),
    pub scale: f32,
    /// Seconds since the surface opened.
    pub now: f64,
    /// When `Some`, the scene may put these on its one render pass: the pass's GPU time lands in the journal.
    pub timestamps: Option<wgpu::RenderPassTimestampWrites<'a>>,
    /// The scene sets this when what it just drew will not change until its inputs do: the producer stops asking
    /// for frames until [`UiSurface::wake`] (or a new size, pace or activation). `false` when the frame is handed out.
    pub rest: bool,
}

pub type Scene = Box<dyn FnMut(&mut DeviceFrame<'_>)>;

/// What the producer found when it opened the device (`None` until then).
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    pub format: wgpu::TextureFormat,
    pub alpha: wgpu::CompositeAlphaMode,
    pub gpu_timing: bool,
    /// Instance, adapter and device, milliseconds.
    pub device_ms: f32,
    /// The scene's build (its pipelines), milliseconds.
    pub scene_ms: f32,
}

/// Per-frame samples since the last [`UiSurface::take_journal`], in milliseconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Journal {
    /// Present to present on the producer thread (the drawable's pacing, not the display's own timestamp).
    pub interval_ms: Vec<f32>,
    /// The wait for the drawable.
    pub acquire_ms: Vec<f32>,
    /// Scene encode, submit and present on the CPU.
    pub cpu_ms: Vec<f32>,
    /// The scene's render pass on the GPU (Metal's timestamp counters; empty where the adapter has none).
    pub gpu_ms: Vec<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub presents: u64,
    /// How many times the scene came to rest (each is followed by no frame until a wake).
    pub rests: u64,
    pub configures: u64,
    pub skipped: u64,
    pub placements: u64,
    pub drawable: (u32, u32),
    pub ticks: u64,
}

/// The host view as UIKit holds it, in the parent's points, with the layer's scale and drawable size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alignment {
    pub frame: [f32; 4],
    pub contents_scale: f32,
    pub drawable: (u32, u32),
}

struct State {
    size: (u32, u32),
    scale: f32,
    active: bool,
    shown: bool,
    stop: bool,
    pace: Pace,
    ticks: u64,
    /// The scene said it stands still: no frame, and the display link pauses, until a wake.
    resting: bool,
    /// Every wake counts here, so a wake during the frame that came to rest is not lost.
    wakes: u64,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    journal: Mutex<Journal>,
    opened: Mutex<Option<Result<Opened, String>>>,
    presents: AtomicU64,
    rests: AtomicU64,
    configures: AtomicU64,
    skipped: AtomicU64,
    drawable_w: AtomicU64,
    drawable_h: AtomicU64,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// A display link's tick; `false` when the scene rests (the link then pauses itself).
    fn tick(&self) -> bool {
        let mut state = self.state();
        if state.resting {
            return false;
        }
        state.ticks += 1;
        drop(state);
        self.wake.notify_all();
        true
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct FrameRateRange {
    minimum: f32,
    maximum: f32,
    preferred: f32,
}

// SAFETY: QuartzCore's `CAFrameRateRange` is three C floats in this order.
unsafe impl Encode for FrameRateRange {
    const ENCODING: Encoding = Encoding::Struct(
        "CAFrameRateRange",
        &[Encoding::Float, Encoding::Float, Encoding::Float],
    );
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the one method matches CADisplayLink's target selector.
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[name = "GPUISurfaceDisplayTick"]
    #[ivars = Arc<Shared>]
    struct Tick;

    impl Tick {
        #[unsafe(method(tick:))]
        fn tick(&self, link: &AnyObject) {
            if !self.ivars().tick() {
                // SAFETY: the main thread (the link's run loop); `link` is the CADisplayLink calling this target.
                unsafe {
                    let _: () = msg_send![link, setPaused: true];
                }
            }
        }
    }
);

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    static NSRunLoopCommonModes: &'static AnyObject;
}

struct Host {
    parent: Retained<AnyObject>,
    view: Retained<AnyObject>,
    layer: Retained<AnyObject>,
    last: Cell<Option<[f32; 5]>>,
    /// The clipped placement's view frame, layer origin, layer size and scale ([`Host::place_clipped`]).
    clip_last: Cell<Option<[f32; 9]>>,
    placements: Cell<u64>,
    link: RefCell<Option<(Retained<AnyObject>, Retained<Tick>)>>,
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> NSRect {
    NSRect::new(
        NSPoint::new(f64::from(x), f64::from(y)),
        NSSize::new(f64::from(w), f64::from(h)),
    )
}

impl Host {
    fn new(window: &Window, transparent: bool) -> Result<Host, String> {
        MainThreadMarker::new().ok_or("not the main thread")?;
        let handle = HasWindowHandle::window_handle(window).map_err(|e| e.to_string())?;
        let RawWindowHandle::UiKit(handle) = handle.as_raw() else {
            return Err("not a UIKit window".into());
        };
        // SAFETY: UIKit on the main thread. `ui_view` is the window's live Metal view (gpui-fast-ios hands it out for
        // the window's lifetime). The messages are documented UIView / CALayer / CAMetalLayer calls with the
        // argument types UIKit declares; the child view and its sublayer are retained here and by their parents.
        unsafe {
            let parent: Retained<AnyObject> =
                Retained::retain(handle.ui_view.as_ptr().cast::<AnyObject>()).ok_or("no view")?;
            let view: Retained<AnyObject> = msg_send![
                msg_send![objc2::class!(UIView), alloc],
                initWithFrame: rect(0.0, 0.0, 1.0, 1.0)
            ];
            let _: () = msg_send![&*view, setUserInteractionEnabled: false];
            let _: () = msg_send![&*view, setOpaque: !transparent];
            let _: () = msg_send![&*view, setHidden: true];
            let layer: Retained<AnyObject> = msg_send![objc2::class!(CAMetalLayer), new];
            let _: () = msg_send![&*layer, setOpaque: !transparent];
            let scale: f64 = f64::from(window.scale_factor());
            let _: () = msg_send![&*layer, setContentsScale: scale];
            let backing: *mut AnyObject = msg_send![&*view, layer];
            let _: () = msg_send![backing, addSublayer: &*layer];
            let _: () = msg_send![&*parent, addSubview: &*view];
            Ok(Host {
                parent,
                view,
                layer,
                last: Cell::new(None),
                clip_last: Cell::new(None),
                placements: Cell::new(0),
                link: RefCell::new(None),
            })
        }
    }

    /// Places the view at `bounds` (window points) and answers the drawable size in pixels when it changed.
    fn place(&self, bounds: Bounds<Pixels>, scale: f32) -> Option<(u32, u32, f32)> {
        let wanted = [
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.y),
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
            scale,
        ];
        if self.last.get() == Some(wanted) {
            return None;
        }
        self.last.set(Some(wanted));
        self.placements.set(self.placements.get() + 1);
        let [x, y, w, h, _] = wanted;
        // SAFETY: main thread (a GPUI prepaint); the view and the layer are alive (held by self).
        unsafe {
            let _: () = msg_send![objc2::class!(CATransaction), begin];
            let _: () = msg_send![objc2::class!(CATransaction), setDisableActions: true];
            let _: () = msg_send![&*self.view, setFrame: rect(x, y, w, h)];
            let _: () = msg_send![&*self.layer, setFrame: rect(0.0, 0.0, w, h)];
            let _: () = msg_send![&*self.layer, setContentsScale: f64::from(scale)];
            let _: () = msg_send![&*self.view, setHidden: w < 1.0 || h < 1.0];
            let _: () = msg_send![objc2::class!(CATransaction), commit];
        }
        Some((
            (w * scale).round().max(0.0) as u32,
            (h * scale).round().max(0.0) as u32,
            scale,
        ))
    }

    /// Places the view at the part of `bounds` inside `mask` (a scroll area's visible rectangle, window points),
    /// clipping the layer, which keeps the whole size and sits shifted inside the view. Answers `Some(None)` when it
    /// went out of the mask (hidden), `Some(Some(drawable))` when the drawable's size changed or it came back into
    /// view, and `None` when only its position moved or nothing changed (no new frame is needed: the layer keeps its
    /// picture as it moves).
    fn place_clipped(
        &self,
        bounds: Bounds<Pixels>,
        mask: Bounds<Pixels>,
        scale: f32,
    ) -> Option<Option<(u32, u32, f32)>> {
        let rect4 = |b: Bounds<Pixels>| {
            [
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            ]
        };
        let whole = rect4(bounds);
        let Some((view, at)) = crate::placement::clipped(whole, rect4(mask)) else {
            let was = self.clip_last.take();
            self.last.set(None);
            if was.is_some() {
                self.placements.set(self.placements.get() + 1);
                // SAFETY: main thread (a GPUI prepaint); the view is alive.
                unsafe {
                    let _: () = msg_send![&*self.view, setHidden: true];
                }
                return Some(None);
            }
            return None;
        };
        let wanted = [
            view[0], view[1], view[2], view[3], at[0], at[1], whole[2], whole[3], scale,
        ];
        let before = self.clip_last.get();
        if before == Some(wanted) {
            return None;
        }
        self.clip_last.set(Some(wanted));
        self.placements.set(self.placements.get() + 1);
        // SAFETY: main thread (a GPUI prepaint); the view and the layer are alive (held by self).
        unsafe {
            let _: () = msg_send![objc2::class!(CATransaction), begin];
            let _: () = msg_send![objc2::class!(CATransaction), setDisableActions: true];
            let _: () = msg_send![&*self.view, setClipsToBounds: true];
            let _: () = msg_send![&*self.view, setFrame: rect(view[0], view[1], view[2], view[3])];
            let _: () = msg_send![&*self.layer, setFrame: rect(at[0], at[1], whole[2], whole[3])];
            let _: () = msg_send![&*self.layer, setContentsScale: f64::from(scale)];
            let _: () = msg_send![&*self.view, setHidden: false];
            let _: () = msg_send![objc2::class!(CATransaction), commit];
        }
        let resized =
            before.is_none_or(|b| b[6] != wanted[6] || b[7] != wanted[7] || b[8] != scale);
        resized.then(|| {
            Some((
                (whole[2] * scale).round().max(0.0) as u32,
                (whole[3] * scale).round().max(0.0) as u32,
                scale,
            ))
        })
    }

    fn hide(&self) {
        self.last.set(None);
        self.clip_last.set(None);
        // SAFETY: main thread; the view is alive.
        unsafe {
            let _: () = msg_send![&*self.view, setHidden: true];
        }
    }

    fn alignment(&self) -> Alignment {
        // SAFETY: main thread; plain getters on live objects.
        unsafe {
            let frame: NSRect = msg_send![&*self.view, frame];
            let contents_scale: f64 = msg_send![&*self.layer, contentsScale];
            let drawable: NSSize = msg_send![&*self.layer, drawableSize];
            Alignment {
                frame: [
                    frame.origin.x as f32,
                    frame.origin.y as f32,
                    frame.size.width as f32,
                    frame.size.height as f32,
                ],
                contents_scale: contents_scale as f32,
                drawable: (drawable.width as u32, drawable.height as u32),
            }
        }
    }

    fn set_link(&self, shared: &Arc<Shared>, pace: Pace) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let mut link = self.link.borrow_mut();
        // SAFETY: main thread; CADisplayLink's documented calls. The link retains its target until invalidated
        // (`Drop`), and the target holds only the shared state.
        unsafe {
            match pace {
                Pace::Free => {
                    if let Some((link, _)) = link.as_ref() {
                        let _: () = msg_send![&**link, setPaused: true];
                    }
                }
                Pace::Link { fps } => {
                    if link.is_none() {
                        let target: Retained<Tick> = {
                            let this = Tick::alloc(mtm).set_ivars(shared.clone());
                            msg_send![super(this), init]
                        };
                        let made: Retained<AnyObject> = msg_send![
                            objc2::class!(CADisplayLink),
                            displayLinkWithTarget: &*target,
                            selector: sel!(tick:)
                        ];
                        let run_loop: Retained<AnyObject> =
                            msg_send![objc2::class!(NSRunLoop), mainRunLoop];
                        let _: () = msg_send![&*made, addToRunLoop: &*run_loop, forMode: NSRunLoopCommonModes];
                        *link = Some((made, target));
                    }
                    if let Some((link, _)) = link.as_ref() {
                        let range = FrameRateRange {
                            minimum: fps / 2.0,
                            maximum: fps,
                            preferred: fps,
                        };
                        let _: () = msg_send![&**link, setPreferredFrameRateRange: range];
                        let _: () = msg_send![&**link, setPaused: false];
                    }
                }
            }
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // SAFETY: the host is `!Send`, so this is the main thread; the producer was joined first (`UiSurface`'s
        // field order), so nothing draws into the layer any more.
        unsafe {
            if let Some((link, _)) = self.link.borrow_mut().take() {
                let _: () = msg_send![&*link, invalidate];
            }
            let _: () = msg_send![&*self.view, removeFromSuperview];
        }
        let _ = &self.parent;
    }
}

struct Producer {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Producer {
    fn drop(&mut self) {
        self.shared.state().stop = true;
        self.shared.wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Drop order is significant: join the producer before releasing its layer.
pub struct UiSurface {
    producer: Producer,
    host: Rc<Host>,
}

impl UiSurface {
    /// Opens the host view over `window`'s view (hidden until a canvas places it) and starts the producer, which
    /// opens the device and calls `build` on its own thread: nothing here waits on the GPU.
    pub fn open(
        window: &Window,
        options: Options,
        build: impl FnOnce(&wgpu::Device, &wgpu::Queue, wgpu::TextureFormat) -> Scene + Send + 'static,
    ) -> Result<UiSurface, String> {
        let host = Host::new(window, options.transparent)?;
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                size: (0, 0),
                scale: window.scale_factor(),
                active: true,
                shown: false,
                stop: false,
                pace: options.pace,
                ticks: 0,
                resting: false,
                wakes: 0,
            }),
            wake: Condvar::new(),
            journal: Mutex::new(Journal::default()),
            opened: Mutex::new(None),
            presents: AtomicU64::new(0),
            rests: AtomicU64::new(0),
            configures: AtomicU64::new(0),
            skipped: AtomicU64::new(0),
            drawable_w: AtomicU64::new(0),
            drawable_h: AtomicU64::new(0),
        });
        host.set_link(&shared, options.pace);
        let layer = Retained::as_ptr(&host.layer) as usize;
        let for_thread = shared.clone();
        let transparent = options.transparent;
        let thread = std::thread::Builder::new()
            .name(options.name)
            .spawn(move || {
                let shared = for_thread;
                let run =
                    std::panic::AssertUnwindSafe(|| produce(&shared, layer, transparent, build));
                let ended = match std::panic::catch_unwind(run) {
                    Ok(Ok(())) => return,
                    Ok(Err(why)) => why,
                    Err(_) => "the producer panicked".to_string(),
                };
                *shared.opened.lock().unwrap_or_else(|p| p.into_inner()) = Some(Err(ended));
            })
            .map_err(|e| e.to_string())?;
        Ok(UiSurface {
            producer: Producer {
                shared,
                thread: Some(thread),
            },
            host: Rc::new(host),
        })
    }

    /// The element whose bounds the surface follows.
    pub fn layout_canvas(&self) -> impl gpui::IntoElement + use<> {
        let host = self.host.clone();
        let shared = self.producer.shared.clone();
        canvas(
            move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
                if let Some((w, h, scale)) = host.place(bounds, window.scale_factor()) {
                    let mut state = shared.state();
                    state.size = (w, h);
                    state.scale = scale;
                    state.shown = w > 0 && h > 0;
                    // a new size is a new frame, even for a scene at rest
                    state.wakes += 1;
                    let woke = std::mem::take(&mut state.resting);
                    let pace = state.pace;
                    drop(state);
                    if woke {
                        host.set_link(&shared, pace);
                    }
                    shared.wake.notify_all();
                }
            },
            |_, _, _, _| {},
        )
        .size_full()
    }

    /// [`UiSurface::layout_canvas`] for a surface inside a scroll area: the layer is clipped to the content mask the
    /// canvas is laid out under (the area's visible rectangle), so it never draws over what GPUI draws round the area,
    /// and once none of it is inside the mask it is hidden and the producer parks (no frame) until it scrolls back.
    /// Moving inside the mask draws nothing new.
    pub fn layout_canvas_clipped(&self) -> impl gpui::IntoElement + use<> {
        let host = self.host.clone();
        let shared = self.producer.shared.clone();
        canvas(
            move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
                let mask = window.content_mask().bounds;
                match host.place_clipped(bounds, mask, window.scale_factor()) {
                    None => {}
                    Some(None) => shared.state().shown = false,
                    Some(Some((w, h, scale))) => {
                        let mut state = shared.state();
                        state.size = (w, h);
                        state.scale = scale;
                        state.shown = w > 0 && h > 0;
                        state.wakes += 1;
                        let woke = std::mem::take(&mut state.resting);
                        let pace = state.pace;
                        drop(state);
                        if woke {
                            host.set_link(&shared, pace);
                        }
                        shared.wake.notify_all();
                    }
                }
            },
            |_, _, _, _| {},
        )
        .size_full()
    }

    /// Hides the view and parks the producer until a canvas places it again.
    pub fn hide(&self) {
        self.host.hide();
        self.producer.shared.state().shown = false;
    }

    /// `false` parks the producer (the app left the foreground); `true` lets it draw again (a resting scene too).
    pub fn set_active(&self, active: bool) {
        if active {
            self.wake();
        }
        self.producer.shared.state().active = active;
        self.producer.shared.wake.notify_all();
    }

    pub fn set_pace(&self, pace: Pace) {
        let mut state = self.producer.shared.state();
        state.pace = pace;
        state.resting = false;
        state.wakes += 1;
        drop(state);
        self.host.set_link(&self.producer.shared, pace);
        self.producer.shared.wake.notify_all();
    }

    /// The scene's inputs changed: a scene at rest ([`DeviceFrame::rest`]) draws again, and its display link resumes.
    /// Nothing happens when it is not resting.
    pub fn wake(&self) {
        let mut state = self.producer.shared.state();
        state.wakes += 1;
        if !std::mem::take(&mut state.resting) {
            return;
        }
        let pace = state.pace;
        drop(state);
        self.host.set_link(&self.producer.shared, pace);
        self.producer.shared.wake.notify_all();
    }

    /// Whether the scene is at rest (it said so and nothing woke it since).
    pub fn resting(&self) -> bool {
        self.producer.shared.state().resting
    }

    /// What the producer opened, once it has; an `Err` is why it stopped.
    pub fn opened(&self) -> Option<Result<Opened, String>> {
        self.producer
            .shared
            .opened
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn take_journal(&self) -> Journal {
        std::mem::take(
            &mut *self
                .producer
                .shared
                .journal
                .lock()
                .unwrap_or_else(|p| p.into_inner()),
        )
    }

    pub fn stats(&self) -> Stats {
        let s = &self.producer.shared;
        Stats {
            presents: s.presents.load(Relaxed),
            rests: s.rests.load(Relaxed),
            configures: s.configures.load(Relaxed),
            skipped: s.skipped.load(Relaxed),
            placements: self.host.placements.get(),
            drawable: (
                s.drawable_w.load(Relaxed) as u32,
                s.drawable_h.load(Relaxed) as u32,
            ),
            ticks: s.state().ticks,
        }
    }

    pub fn alignment(&self) -> Alignment {
        self.host.alignment()
    }
}

/// Darwin's `QOS_CLASS_USER_INTERACTIVE`: frame work's class (a std thread starts at DEFAULT).
fn promote_frame_thread() {
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }
    // SAFETY: a documented Darwin call on the calling thread.
    let _ = unsafe { pthread_set_qos_class_self_np(0x21, 0) };
}

fn alpha_mode(
    transparent: bool,
    supported: &[wgpu::CompositeAlphaMode],
) -> Result<wgpu::CompositeAlphaMode, String> {
    if !transparent {
        return Ok(wgpu::CompositeAlphaMode::Opaque);
    }
    [
        wgpu::CompositeAlphaMode::PostMultiplied,
        wgpu::CompositeAlphaMode::PreMultiplied,
    ]
    .into_iter()
    .find(|mode| supported.contains(mode))
    .ok_or_else(|| format!("the layer cannot be transparent: {supported:?}"))
}

/// The pass timer: two timestamps resolved and read back, one frame in flight at a time.
struct GpuTimer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    period_ns: f32,
    in_flight: bool,
    mapped: Arc<AtomicBool>,
}

impl GpuTimer {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> GpuTimer {
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        GpuTimer {
            set: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("uisurface pass time"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolve: buffer(
                "uisurface pass time resolve",
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            ),
            read: buffer(
                "uisurface pass time read",
                wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            ),
            period_ns: queue.get_timestamp_period(),
            in_flight: false,
            mapped: Arc::new(AtomicBool::new(false)),
        }
    }

    /// A finished read's pass time in milliseconds, if one landed.
    fn collect(&mut self) -> Option<f32> {
        if !self.in_flight || !self.mapped.swap(false, Relaxed) {
            return None;
        }
        self.in_flight = false;
        let ms = {
            let view = self.read.slice(..).get_mapped_range().ok()?;
            let stamp =
                |at: usize| u64::from_le_bytes(view[at..at + 8].try_into().unwrap_or([0; 8]));
            let (begin, end) = (stamp(0), stamp(8));
            (end >= begin).then(|| (end - begin) as f32 * self.period_ns / 1.0e6)
        };
        self.read.unmap();
        ms
    }
}

fn produce(
    shared: &Arc<Shared>,
    layer: usize,
    transparent: bool,
    build: impl FnOnce(&wgpu::Device, &wgpu::Queue, wgpu::TextureFormat) -> Scene,
) -> Result<(), String> {
    promote_frame_thread();
    let began = Instant::now();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    // SAFETY: the layer outlives the surface: `UiSurface` joins this thread before its host (which holds the layer)
    // drops, and the surface is dropped when this function returns.
    let surface = unsafe {
        instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(
            layer as *mut c_void,
        ))
    }
    .map_err(|e| format!("surface: {e}"))?;
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: Some(&surface),
        ..Default::default()
    }))
    .map_err(|e| format!("adapter: {e}"))?;
    let gpu_timing = adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("uisurface"),
        required_features: if gpu_timing {
            wgpu::Features::TIMESTAMP_QUERY
        } else {
            wgpu::Features::empty()
        },
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .map_err(|e| format!("device: {e}"))?;
    let device_ms = began.elapsed().as_secs_f32() * 1000.0;
    let caps = surface.get_capabilities(&adapter);
    let format = if caps.formats.contains(&wgpu::TextureFormat::Bgra8Unorm) {
        wgpu::TextureFormat::Bgra8Unorm
    } else {
        *caps.formats.first().ok_or("the layer offers no format")?
    };
    let alpha = alpha_mode(transparent, &caps.alpha_modes)?;
    let built = Instant::now();
    let mut scene = build(&device, &queue, format);
    let scene_ms = built.elapsed().as_secs_f32() * 1000.0;
    let mut timer = gpu_timing.then(|| GpuTimer::new(&device, &queue));
    *shared.opened.lock().unwrap_or_else(|p| p.into_inner()) = Some(Ok(Opened {
        format,
        alpha,
        gpu_timing,
        device_ms,
        scene_ms,
    }));

    let mut configured = (0u32, 0u32);
    let mut seen_ticks = 0u64;
    let mut last_present: Option<Instant> = None;
    loop {
        let (size, scale, wakes) = {
            let mut state = shared.state();
            loop {
                if state.stop {
                    return Ok(());
                }
                let runnable = state.active
                    && state.shown
                    && !state.resting
                    && state.size.0 > 0
                    && state.size.1 > 0;
                let due = matches!(state.pace, Pace::Free) || state.ticks != seen_ticks;
                if runnable && due {
                    seen_ticks = state.ticks;
                    break (state.size, state.scale, state.wakes);
                }
                if !runnable {
                    // a pause is not a long frame
                    last_present = None;
                }
                state = shared
                    .wake
                    .wait_timeout(state, Duration::from_millis(250))
                    .unwrap_or_else(|p| p.into_inner())
                    .0;
            }
        };
        if size != configured {
            surface.configure(
                &device,
                &wgpu::SurfaceConfiguration {
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    format,
                    width: size.0,
                    height: size.1,
                    present_mode: wgpu::PresentMode::Fifo,
                    desired_maximum_frame_latency: 2,
                    alpha_mode: alpha,
                    view_formats: vec![],
                    color_space: wgpu::SurfaceColorSpace::Srgb,
                },
            );
            configured = size;
            last_present = None;
            shared.configures.fetch_add(1, Relaxed);
            shared.drawable_w.store(u64::from(size.0), Relaxed);
            shared.drawable_h.store(u64::from(size.1), Relaxed);
        }
        let waited = Instant::now();
        let texture = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) => texture,
            wgpu::CurrentSurfaceTexture::Suboptimal(_) | wgpu::CurrentSurfaceTexture::Outdated => {
                shared.skipped.fetch_add(1, Relaxed);
                configured = (0, 0);
                continue;
            }
            _ => {
                // lost, a timeout, an occluded layer: try again in 100 ms, never spin
                shared.skipped.fetch_add(1, Relaxed);
                configured = (0, 0);
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        let acquire_ms = waited.elapsed().as_secs_f32() * 1000.0;
        let drew = Instant::now();
        let gpu_ms = timer.as_mut().and_then(GpuTimer::collect);
        let view = texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("uisurface frame"),
        });
        let timing = timer.as_ref().filter(|timer| !timer.in_flight).is_some();
        let mut rest = false;
        {
            let mut frame = DeviceFrame {
                device: &device,
                queue: &queue,
                encoder: &mut encoder,
                target: &view,
                format,
                size,
                scale,
                now: began.elapsed().as_secs_f64(),
                timestamps: timer.as_ref().filter(|_| timing).map(|timer| {
                    wgpu::RenderPassTimestampWrites {
                        query_set: &timer.set,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }
                }),
                rest: false,
            };
            scene(&mut frame);
            if frame.rest {
                rest = true;
            }
        }
        if let Some(timer) = timer.as_ref().filter(|_| timing) {
            encoder.resolve_query_set(&timer.set, 0..2, &timer.resolve, 0);
            encoder.copy_buffer_to_buffer(&timer.resolve, 0, &timer.read, 0, 16);
        }
        queue.submit([encoder.finish()]);
        if let Some(timer) = timer.as_mut().filter(|_| timing) {
            let mapped = timer.mapped.clone();
            timer
                .read
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    if result.is_ok() {
                        mapped.store(true, Relaxed);
                    }
                });
            timer.in_flight = true;
        }
        queue.present(texture);
        let _ = device.poll(wgpu::PollType::Poll);
        let presented = Instant::now();
        shared.presents.fetch_add(1, Relaxed);
        let mut journal = shared.journal.lock().unwrap_or_else(|p| p.into_inner());
        // Bounded: an hour at 120 Hz nobody collected stops growing here.
        if journal.interval_ms.len() < 432_000 {
            if let Some(last) = last_present {
                journal
                    .interval_ms
                    .push((presented - last).as_secs_f32() * 1000.0);
            }
            journal.acquire_ms.push(acquire_ms);
            journal.cpu_ms.push(drew.elapsed().as_secs_f32() * 1000.0);
            if let Some(ms) = gpu_ms {
                journal.gpu_ms.push(ms);
            }
        }
        drop(journal);
        last_present = Some(presented);
        if rest {
            let mut state = shared.state();
            // a wake since this frame began means its inputs moved: draw on
            if state.wakes == wakes {
                state.resting = true;
                shared.rests.fetch_add(1, Relaxed);
                // the next frame after a rest is not a long one
                last_present = None;
            }
        }
    }
}

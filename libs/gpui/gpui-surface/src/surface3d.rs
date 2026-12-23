//! A macOS Metal surface on GPUI's composition, driven by an explicit producer.
//! The scene returns Wake::Idle to park until input, resize or an explicit wake.
//! Scene construction, color resolution, recovery and teardown retain the
//! behavior the kit's engine had. Accessibility labeling is caller-owned.

mod color_output;
mod deadline;
mod device;
// A presented frame's stamp (resize generation, sequence, transport) and the stale-frame rule.
pub mod frame;
// A frame's GPU time from timestamp queries, the kit's `surface3d::quality::GpuTimer`.
pub mod gpu_timer;
mod host;
pub mod input;
#[cfg(test)]
mod one_device_tests;
// A scene drawn once off screen into a readable picture (the tests, the gates, the receipts), the looks'
// `passes::offscreen`, so a renderer tests its scenes on the engine alone.
pub mod offscreen;
mod producer;
pub mod profile;
// The frame a scene rests on, read back for glass drawn in GPUI's frame.
pub mod snapshot;
// A scene drawn inside GPUI's frame through IOSurface-backed buffers (route 1).
#[cfg(feature = "inframe")]
pub mod inframe;
#[cfg(feature = "inframe")]
mod inframe_pace;

use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;

use gpui::{canvas, App, Bounds, Pixels, Styled, Window};

pub use color_output::OutputColor;
pub use device::{
    adapter_device, covers, gpui_devices, grant, Caps, DeviceId, DeviceSlot, DeviceWish,
    EpochBound, Gpu,
};
pub use host::{device_bounds, Alignment, Anchor, TOLERANCE_PT};
// The opaque type preserves identical native FFI declarations in old callers,
// without exposing the private host or importing image-loading code.
#[doc(hidden)]
pub use host::CGColorSpace;
pub use producer::FrameWaker;
pub use snapshot::{RestFrame, RestSnapshot};
pub use vulpine_gpui_motion::Wake;
pub use wgpu;

/// Compatibility default: byte values, with no attachment sRGB encoding.
pub const FORMAT: wgpu::TextureFormat = OutputColor::Srgb.format();

pub struct Frame<'a> {
    pub gpu: &'a Gpu,
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub target: &'a wgpu::TextureView,
    pub format: wgpu::TextureFormat,
    pub size: (u32, u32),
    pub scale: f32,
    pub now: f64,
}

/// A frame a scene draws into a colour target of its own ([`Scene3d::draw_own`]): a [`Frame`] with no drawable.
pub struct OwnFrame<'a> {
    pub gpu: &'a Gpu,
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub size: (u32, u32),
    pub scale: f32,
    pub now: f64,
}

/// What [`Scene3d::draw_own`] drew: a view of the scene's own colour target, and the scene's wake.
pub struct OwnTarget {
    /// Single-sampled, bindable as a filterable float texture, `size` pixels, holding the values [`Scene3d::draw`]
    /// would write to a drawable (never an `-srgb` view that encodes them again).
    pub view: wgpu::TextureView,
    pub wake: Wake,
}

/// A scene is owned by its producer. Producer-local scenes need not be Send.
pub trait Scene3d: 'static {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake;

    /// For a pass that samples the scene (a look over it): a scene that renders into a colour target of its own first
    /// and then copies it into the drawable (three-rs's canvas) renders the frame there and hands out that target, so
    /// the pass samples it in place instead of drawing the scene into a texture of the pass's own. `None` (every other
    /// scene) without drawing anything; the pass then draws the scene through [`Scene3d::draw`] into a texture of its own.
    fn draw_own(&mut self, frame: &mut OwnFrame<'_>) -> Option<OwnTarget> {
        let _ = frame;
        None
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        let _ = (gpu, format);
        false
    }

    fn deadline(&self) -> Option<std::time::Duration> {
        None
    }

    fn missed_deadline(&mut self, frame: u64, waited: std::time::Duration) {
        let _ = (frame, waited);
    }
}

impl<F> Scene3d for F
where
    F: FnMut(&mut Frame<'_>) -> Wake + 'static,
{
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        self(frame)
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    pub anchor: Anchor,
    pub max_fps: Option<f64>,
    pub name: String,
    /// Scene RGB is premultiplied by alpha on transparent surfaces.
    pub transparent: bool,
    pub device: DeviceWish,
    /// Fixed for this surface's lifetime, including recovery.
    pub color: OutputColor,
    /// Read back each frame the scene rests on into this snapshot (none: no readback, the drawable stays a render
    /// target only).
    pub rest_snapshot: Option<Arc<RestSnapshot>>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            anchor: Anchor::Top,
            max_fps: None,
            name: "surface3d".into(),
            transparent: false,
            device: DeviceWish::default(),
            color: OutputColor::default(),
            rest_snapshot: None,
        }
    }
}

#[derive(Debug)]
pub enum Surface3dError {
    Composition(String),
    NotGpuiDevice(String),
    Device(String),
    Surface(String),
    Thread(String),
}

impl std::fmt::Display for Surface3dError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Surface3dError::Composition(e) => write!(f, "window composition: {e}"),
            Surface3dError::NotGpuiDevice(e) => write!(f, "not GPUI's device: {e}"),
            Surface3dError::Device(e) => write!(f, "wgpu device: {e}"),
            Surface3dError::Surface(e) => write!(f, "wgpu surface: {e}"),
            Surface3dError::Thread(e) => write!(f, "producer thread: {e}"),
        }
    }
}

impl std::error::Error for Surface3dError {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub presents: u64,
    pub configures: u64,
    pub wakes: u64,
    pub skipped: u64,
    pub placements: u64,
    pub drifted: u64,
    pub drawable: (u32, u32),
    pub recreated: u64,
    pub dropped: u64,
    pub device_lost: u64,
    pub stopped: bool,
    pub features: wgpu::Features,
    pub missed_deadline: bool,
    pub thread_qos: u32,
    /// Times the producer parked a frame it owed while the window was not seen.
    pub parked: u64,
    /// Whether the producer takes the window to be seen.
    pub seen: bool,
}

#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    SurfaceLost,
    Suboptimal,
    DeviceLost,
}

/// Drop order is significant: join the producer before releasing its layer.
pub struct Surface3d {
    producer: producer::Producer,
    host: Rc<host::Host>,
    gpu: Arc<Gpu>,
    color: OutputColor,
    /// The window's visibility reaches the producer, which draws nothing and keeps no timer while nobody sees the
    /// window (dropped with the view).
    _visibility: gpui::Subscription,
}

fn display_fps(window: &Window) -> Option<f64> {
    let ns = crate::appkit::ns_window(window)?;
    // SAFETY: AppKit getters on the main thread.
    unsafe {
        let screen: *mut objc2::runtime::AnyObject = objc2::msg_send![&*ns, screen];
        if screen.is_null() {
            return None;
        }
        let fps: isize = objc2::msg_send![screen, maximumFramesPerSecond];
        (fps > 0).then_some(fps as f64)
    }
}

fn alpha_mode(
    transparent: bool,
    supported: &[wgpu::CompositeAlphaMode],
) -> Result<wgpu::CompositeAlphaMode, Surface3dError> {
    if !transparent {
        return Ok(wgpu::CompositeAlphaMode::Opaque);
    }
    [
        wgpu::CompositeAlphaMode::PostMultiplied,
        wgpu::CompositeAlphaMode::PreMultiplied,
    ]
    .into_iter()
    .find(|mode| supported.contains(mode))
    .ok_or_else(|| {
        Surface3dError::Surface(format!("the layer cannot be transparent: {supported:?}"))
    })
}

impl Surface3d {
    pub fn open<S: Scene3d + Send>(
        window: &mut Window,
        build: impl FnOnce(&Gpu, wgpu::TextureFormat) -> S,
    ) -> Result<Surface3d, Surface3dError> {
        let gpu = Arc::new(Gpu::for_window(window)?);
        Surface3d::open_with(window, gpu, Options::default(), build)
    }

    pub fn open_with_options<S: Scene3d + Send>(
        window: &mut Window,
        options: Options,
        build: impl FnOnce(&Gpu, wgpu::TextureFormat) -> S,
    ) -> Result<Surface3d, Surface3dError> {
        let gpu = Arc::new(Gpu::for_window_with(window, &options.device)?);
        Surface3d::open_with(window, gpu, options, build)
    }

    pub fn open_with<S: Scene3d + Send>(
        window: &mut Window,
        gpu: Arc<Gpu>,
        options: Options,
        build: impl FnOnce(&Gpu, wgpu::TextureFormat) -> S,
    ) -> Result<Surface3d, Surface3dError> {
        Surface3d::compose(window, gpu, options, |gpu, color| {
            let scene = build(gpu, color.format());
            Box::new(move |_: &Gpu, _: wgpu::TextureFormat| Box::new(scene) as Box<dyn Scene3d>)
        })
    }

    pub fn open_on_producer<S: Scene3d>(
        window: &mut Window,
        build: impl FnOnce(&Gpu, wgpu::TextureFormat) -> S + Send + 'static,
    ) -> Result<Surface3d, Surface3dError> {
        let gpu = Arc::new(Gpu::for_window(window)?);
        Surface3d::open_on_producer_with(window, gpu, Options::default(), build)
    }

    pub fn open_on_producer_with<S: Scene3d>(
        window: &mut Window,
        gpu: Arc<Gpu>,
        options: Options,
        build: impl FnOnce(&Gpu, wgpu::TextureFormat) -> S + Send + 'static,
    ) -> Result<Surface3d, Surface3dError> {
        Surface3d::compose(window, gpu, options, |_, _| {
            Box::new(move |gpu: &Gpu, format: wgpu::TextureFormat| {
                Box::new(build(gpu, format)) as Box<dyn Scene3d>
            })
        })
    }

    fn compose(
        window: &mut Window,
        gpu: Arc<Gpu>,
        options: Options,
        seed: impl FnOnce(&Gpu, OutputColor) -> producer::Build,
    ) -> Result<Surface3d, Surface3dError> {
        let unasked = options.device.features - gpu.caps.asked;
        if !unasked.is_empty() {
            eprintln!(
                "surface3d: {}: the shared Gpu was opened without asking for {unasked:?}; open it with the union of \
                 its views' wishes (DeviceWish::union)",
                options.name
            );
        }
        let host = host::compose(window, options.anchor, !options.transparent)?;
        // SAFETY: the layer outlives the surface: the producer is joined
        // before host drops, and host holds the layer.
        let surface = unsafe {
            gpu.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(
                    objc2::rc::Retained::as_ptr(&host.layer) as *mut std::ffi::c_void,
                ))
        }
        .map_err(|e| Surface3dError::Surface(e.to_string()))?;
        let caps = surface.get_capabilities(&gpu.adapter);
        let color = options.color.resolve(&caps).ok_or_else(|| {
            Surface3dError::Surface(format!(
                "the layer cannot take {:?} or sRGB fallback: {:?}",
                options.color, caps.format_capabilities
            ))
        })?;
        let alpha = alpha_mode(options.transparent, &caps.alpha_modes)?;
        let build = seed(&gpu, color);
        let max_fps = options
            .max_fps
            .or_else(|| display_fps(window))
            .unwrap_or(60.0);
        let target = producer::Target {
            surface,
            layer: objc2::rc::Retained::as_ptr(&host.layer) as usize,
            color,
            alpha,
            snapshot: options.rest_snapshot.clone(),
        };
        let producer = producer::Producer::start(gpu.clone(), target, build, max_fps, options.name)
            .map_err(Surface3dError::Thread)?;
        // GPUI's own visibility (AppKit's occlusion notification) parks the producer while the window is hidden,
        // minimized or off every screen, and lets it draw what it owed when the window is seen.
        producer.shared.set_seen(window.is_visible());
        let seen = producer.shared.clone();
        let visibility = window.observe_window_visibility(move |visibility, _, _| {
            seen.set_seen(visibility.is_visible());
        });
        Ok(Surface3d {
            producer,
            host: Rc::new(host),
            gpu,
            color,
            _visibility: visibility,
        })
    }

    pub fn output_color(&self) -> OutputColor {
        self.color
    }

    pub fn layout_canvas(&self, clipped: bool) -> impl gpui::IntoElement {
        let host = self.host.clone();
        let shared = self.producer.shared.clone();
        canvas(
            move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
                let placed = if clipped {
                    host.place_clipped(bounds, window)
                } else {
                    host.place(bounds, window)
                };
                if let Some((w, h, scale)) = placed {
                    shared.resize(w, h, scale);
                }
            },
            |_, _, _, _| {},
        )
        .size_full()
    }

    pub fn laid_out(&self) -> u64 {
        self.host.laid_out.get()
    }

    pub fn hide(&self) {
        self.host.hide_clipped();
    }

    pub fn shown(&self) -> bool {
        self.host.shown()
    }

    pub fn request_frame(&self) {
        self.producer.shared.wake();
    }

    pub fn waker(&self) -> FrameWaker {
        FrameWaker(self.producer.shared.clone())
    }

    pub fn gpu(&self) -> &Arc<Gpu> {
        &self.gpu
    }

    pub fn current_gpu(&self) -> Arc<Gpu> {
        self.producer
            .shared
            .current
            .get()
            .unwrap_or_else(|| self.gpu.clone())
    }

    pub fn stats(&self) -> Stats {
        let s = &self.producer.shared;
        Stats {
            presents: s.presents.load(Relaxed),
            configures: s.configures.load(Relaxed),
            wakes: s.wakes.load(Relaxed),
            skipped: s.skipped.load(Relaxed),
            placements: self.host.placements.get(),
            drifted: self.host.drifted.get(),
            drawable: (
                s.drawable_w.load(Relaxed) as u32,
                s.drawable_h.load(Relaxed) as u32,
            ),
            recreated: s.recreated.load(Relaxed),
            dropped: s.dropped.load(Relaxed),
            device_lost: s.device_lost.load(Relaxed),
            stopped: s.stopped.load(Relaxed),
            features: s.features.lock().map(|f| *f).unwrap_or_default(),
            missed_deadline: s.missed_deadline.load(Relaxed),
            thread_qos: s.thread_qos.load(Relaxed),
            parked: s.parked.load(Relaxed),
            seen: s.seen(),
        }
    }

    pub fn pass_profile(&self) -> Option<profile::FrameProfile> {
        self.producer.shared.pass_profile()
    }

    #[doc(hidden)]
    pub fn inject(&self, fault: Fault) {
        let s = &self.producer.shared;
        match fault {
            Fault::SurfaceLost => s.inject_lost.store(true, Relaxed),
            Fault::Suboptimal => s.inject_suboptimal.store(true, Relaxed),
            Fault::DeviceLost => self.current_gpu().device.destroy(),
        }
        s.wake();
    }

    pub fn alignment(&self) -> Option<Alignment> {
        self.host.alignment()
    }

    pub fn remove(self, window: &mut Window) {
        let id = self.host.surface.id();
        self.host.hide();
        drop(self.producer);
        if let Ok(c) = window.enable_window_composition() {
            let _ = c.remove_surface(id);
        }
    }
}

impl Gpu {
    /// Hold around external submissions, sharing the producer/configure lock.
    pub fn submitting(&self) -> std::sync::MutexGuard<'_, ()> {
        self.submit
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Drop for host::Host {
    fn drop(&mut self) {
        self.hide();
    }
}

#[cfg(test)]
mod alpha_tests {
    use super::*;
    use wgpu::CompositeAlphaMode::{Opaque, PostMultiplied, PreMultiplied};

    #[test]
    fn transparent_prefers_post_then_pre_and_never_falls_back_to_opaque() {
        assert_eq!(
            alpha_mode(true, &[PreMultiplied, PostMultiplied]).unwrap(),
            PostMultiplied
        );
        assert_eq!(alpha_mode(true, &[PreMultiplied]).unwrap(), PreMultiplied);
        assert!(alpha_mode(true, &[Opaque]).is_err());
        assert!(alpha_mode(true, &[]).is_err());
        assert_eq!(alpha_mode(false, &[]).unwrap(), Opaque);
    }
}

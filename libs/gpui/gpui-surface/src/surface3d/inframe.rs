//! Route 1: a surface3d scene drawn inside GPUI's frame instead of on a layer of its own.
//!
//! [`super::Surface3d`] presents into a CAMetalLayer that Core Animation composes between GPUI's surfaces, so nothing
//! GPUI draws can read it (its backdrop blur reads only GPUI's own frame). [`InFrame`] runs the same kind of scene on a
//! producer thread of its own, into a small ring of IOSurface-backed BGRA textures (a `CVPixelBuffer` each, shared
//! with wgpu through `newTextureWithDescriptor:iosurface:plane:`), and its element paints the newest one with
//! `Window::paint_surface` inside GPUI's frame: a frosted card drawn after it blurs the picture.
//!
//! **Pacing** (`super::inframe_pace`). After each frame the producer calls the caller's `notify`, and the window asks
//! GPUI for one frame to show it; GPUI's paint records when the picture was shown. While the scene moves (it answers
//! [`super::Wake::Frame`]) its next frame is drawn one period after that show, less the time a frame takes, so it is
//! ready for the display frame it is due on. GPUI draws only the frames that show a new picture, and the scene stays
//! at or under `max_fps` on any display. A wake, a [`super::Wake::At`] time and a new size are never dropped, and are
//! capped at `max_fps` too. At rest (the scene answers [`super::Wake::Idle`]) neither draws. A producer that stops
//! (a scene panic, a ring it cannot make) clears its motion and says so ([`InFrame::stopped`]): nothing asks GPUI for
//! frames after it. The picture is BGRA8,
//! so the wide-gamut output of a layer ([`super::OutputColor::ExtendedSrgb`]) is not available here.
//!
//! **Wide gamut**: `wide` draws into half-float buffers (`64RGBAHalf`, [`IN_FRAME_WIDE_FORMAT`]) holding extended-sRGB
//! values, so a P3 colour survives into a wide-gamut window; it needs gpui-fast-apple's `vulpine-surface-half` (a local
//! fork branch until it is pushed).
//!
//! **What it needs.** gpui-fast's BGRA surface path (the `upstream-surface-bgra` feature of `gpui-fast-apple`): the
//! default build paints only bi-planar 4:2:0 surfaces and refuses a BGRA one. The app turns that feature on.
//!
//! **Stale frames** ([`super::frame`]): the element bumps the view's resize generation when it is laid out at a new
//! size and each frame is stamped with the generation it was begun at. A frame the view was resized under is counted
//! ([`InFrame::stale_frames`]) and still published, being newer than the one held (dropping it left an
//! older picture up and starved the view during a live drag); a frame never replaces a newer one
//! ([`super::frame::Latest`]). The new size is drawn at the next loop. [`InFrame::frame_info`] reads the newest frame's
//! stamp, its transport [`super::frame::Backend::IoSurface`].
//!
//! The ring holds [`RING`] buffers. A frame is drawn into one that is not the newest published, not the one before it,
//! and not the one GPUI painted last (its frame may still be reading it on GPUI's own queue). It is published only
//! after the GPU has finished it.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use gpui::{canvas, App, Bounds, IntoElement, Pixels, Styled, Window};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType};
use objc2_core_video::{
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey,
    kCVPixelFormatType_32BGRA, kCVReturnSuccess, CVPixelBuffer, CVPixelBufferCreate,
    CVPixelBufferGetIOSurface,
};
use objc2_metal::{
    MTLDevice, MTLPixelFormat, MTLStorageMode, MTLTextureDescriptor, MTLTextureType,
    MTLTextureUsage,
};

use super::frame::{Alpha, Backend, ColorSpace, FrameInfo, Generation, Latest, Offer};
use super::{Frame, Gpu, Scene3d, Wake};

/// The ring's buffers: the one being drawn, the newest published, the one before it, and the one GPUI painted.
pub const RING: usize = 4;

/// The texture format the scene draws in.
pub const IN_FRAME_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
/// The format of a wide ring: half floats holding extended-sRGB values, so a colour past sRGB (a P3 one) reaches a
/// wide-gamut window. GPUI paints it only with gpui-fast-apple's `vulpine-surface-half`.
pub const IN_FRAME_WIDE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// A pixel buffer that crosses threads: CoreVideo's buffers are reference counted thread-safely, and the ring hands
/// one to GPUI only after the GPU finished writing it.
#[derive(Clone)]
struct Buffer(CFRetained<CVPixelBuffer>);

// SAFETY: CVPixelBuffer is a CF object whose retain and release are thread-safe; the producer writes its pixels through
// the GPU only while the buffer is not the published one or the one before it, so no thread reads it mid-write.
unsafe impl Send for Buffer {}
// SAFETY: as above; a shared reference only clones the retained handle.
unsafe impl Sync for Buffer {}

struct Slot {
    buffer: Buffer,
    texture: wgpu::Texture,
}

#[derive(Default)]
struct State {
    want: bool,
    size: (u32, u32),
    scale: f32,
    stop: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    cv: Condvar,
    /// The newest finished picture, its ring slot and its stamp.
    latest: Mutex<Latest<(usize, Buffer)>>,
    /// The view's resize generation (the element bumps it, under the state lock, with the new size).
    generation: Generation,
    /// The ring slot GPUI painted last (`usize::MAX`: none).
    painted: std::sync::atomic::AtomicUsize,
    /// When to draw.
    pace: Mutex<Option<super::inframe_pace::Pace>>,
    frames: AtomicU64,
    /// The newest published frame's number (frames drawn so far when it was published).
    published: AtomicU64,
    /// Frames the view was resized under (published while newer than the one held).
    stale: AtomicU64,
    /// The scene's last answer was `Wake::Frame`: GPUI paces it.
    moving: AtomicBool,
    at_rest: AtomicBool,
    stopped: AtomicBool,
}

impl Shared {
    fn with(&self, f: impl FnOnce(&mut State)) {
        if let Ok(mut s) = self.state.lock() {
            f(&mut s);
        }
        self.cv.notify_one();
    }

    /// The producer stops (a scene panic, a ring it cannot make, a lock it cannot take): no motion is left behind.
    fn stop_view(&self, why: &str) {
        eprintln!("surface3d in-frame: the view stops: {why}");
        self.moving.store(false, Relaxed);
        self.at_rest.store(true, Relaxed);
        self.stopped.store(true, Relaxed);
    }
}

/// An [`InFrame`] scene's counters, readable from any thread: frames drawn and distinct pictures GPUI painted.
#[derive(Clone)]
pub struct InFrameCounts(Arc<Shared>);

impl InFrameCounts {
    pub fn frames(&self) -> u64 {
        self.0.frames.load(Relaxed)
    }

    pub fn shown(&self) -> u64 {
        self.0
            .pace
            .lock()
            .ok()
            .and_then(|p| p.as_ref().map(super::inframe_pace::Pace::shown))
            .unwrap_or(0)
    }

    /// Shows while moving by their interval: on time, up to twice the target, later.
    pub fn intervals(&self) -> [u64; 3] {
        self.0
            .pace
            .lock()
            .ok()
            .and_then(|p| p.as_ref().map(super::inframe_pace::Pace::intervals))
            .unwrap_or_default()
    }
}

/// Wakes an [`InFrame`] scene from any thread (new data for it). Cheap to clone.
#[derive(Clone)]
pub struct InFrameWaker(Arc<Shared>);

impl InFrameWaker {
    pub fn wake(&self) {
        self.0.with(|s| s.want = true);
    }
}

/// A scene drawn into GPUI's frame. Drop it (or [`InFrame::stop`]) to join its producer.
pub struct InFrame {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

type Notify = Arc<dyn Fn() + Send + Sync>;

impl InFrame {
    /// Starts the scene's producer on `gpu`, at most `max_fps` on a display refreshing at `display_hz` ([`display_hz`]).
    /// The scene is built there by `build`, which gets [`IN_FRAME_FORMAT`] (or [`IN_FRAME_WIDE_FORMAT`] when `wide`). `notify` is called
    /// from the producer after each finished frame: the window asks GPUI for a frame there.
    pub fn open<S: Scene3d>(
        gpu: Arc<Gpu>,
        max_fps: f64,
        display_hz: f64,
        wide: bool,
        name: &str,
        build: impl FnOnce(&Gpu, wgpu::TextureFormat) -> S + Send + 'static,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Result<InFrame, String> {
        let shared = Arc::new(Shared::default());
        shared.painted.store(usize::MAX, Relaxed);
        if let Ok(mut pace) = shared.pace.lock() {
            *pace = Some(super::inframe_pace::Pace::new(max_fps, display_hz));
        }
        let s = shared.clone();
        let notify: Notify = Arc::new(notify);
        let thread = std::thread::Builder::new()
            .name(name.to_string())
            .spawn(move || {
                let format = if wide {
                    IN_FRAME_WIDE_FORMAT
                } else {
                    IN_FRAME_FORMAT
                };
                let built = catch_unwind(AssertUnwindSafe(|| {
                    Box::new(build(&gpu, format)) as Box<dyn Scene3d>
                }));
                match built {
                    Ok(scene) => run(gpu, scene, s, format, notify),
                    Err(_) => {
                        s.stop_view("the scene panicked while it was built");
                        notify();
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(InFrame {
            shared,
            thread: Some(thread),
        })
    }

    /// The element that draws the newest picture on its bounds (and tells the producer the size it is laid out at).
    pub fn element(&self) -> impl IntoElement {
        let sized = self.shared.clone();
        let painted = self.shared.clone();
        canvas(
            move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
                let scale = window.scale_factor();
                let w = (f32::from(bounds.size.width) * scale).round().max(0.0) as u32;
                let h = (f32::from(bounds.size.height) * scale).round().max(0.0) as u32;
                sized.with(|s| {
                    if s.size != (w, h) || s.scale != scale {
                        s.size = (w, h);
                        s.scale = scale;
                        s.want = true;
                        sized.generation.bump();
                    }
                });
            },
            move |bounds: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
                let latest = painted
                    .latest
                    .lock()
                    .ok()
                    .and_then(|l| l.get().map(|(_, frame)| frame.clone()));
                let Some((index, buffer)) = latest else {
                    return;
                };
                painted.painted.store(index, Relaxed);
                window.paint_surface(bounds, buffer.0);
                // the show is recorded and the producer re-reads its schedule; GPUI asks the display for nothing here
                let shown = painted
                    .pace
                    .lock()
                    .ok()
                    .and_then(|mut p| p.as_mut().map(|p| p.on_paint(Instant::now())));
                if shown.is_some() && !painted.stopped.load(Relaxed) {
                    painted.with(|_| {});
                }
            },
        )
        .size_full()
    }

    pub fn waker(&self) -> InFrameWaker {
        InFrameWaker(self.shared.clone())
    }

    /// Frames drawn so far.
    pub fn frames(&self) -> u64 {
        self.shared.frames.load(Relaxed)
    }

    /// The counters, for a reader on another thread.
    pub fn counts(&self) -> InFrameCounts {
        InFrameCounts(self.shared.clone())
    }

    /// The newest published frame's stamp (its generation, number, size and transport); none before the first.
    pub fn frame_info(&self) -> Option<FrameInfo> {
        self.shared.latest.lock().ok().and_then(|l| l.info())
    }

    /// The transport this view's frames travel by.
    pub fn backend(&self) -> Backend {
        Backend::IoSurface
    }

    /// Frames the view was resized under while they were drawn (shown until the new size's first frame lands).
    pub fn stale_frames(&self) -> u64 {
        self.shared.stale.load(Relaxed)
    }

    /// Whether the scene's last answer was `Wake::Frame`.
    pub fn moving(&self) -> bool {
        self.shared.moving.load(Relaxed)
    }

    /// Whether the scene's last answer was rest.
    pub fn at_rest(&self) -> bool {
        self.shared.at_rest.load(Relaxed)
    }

    /// Whether the producer stopped itself (a scene panic, a ring it could not make).
    pub fn stopped(&self) -> bool {
        self.shared.stopped.load(Relaxed)
    }
}

impl Drop for InFrame {
    fn drop(&mut self) {
        self.shared.with(|s| s.stop = true);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The refresh rate of the screen `window` is on (AppKit's `maximumFramesPerSecond`), 60 when it cannot be read: what
/// [`InFrame::open`] paces a moving scene against.
pub fn display_hz(window: &Window) -> f64 {
    super::display_fps(window).unwrap_or(60.0)
}

/// One IOSurface-backed buffer (BGRA8, or half-float RGBA for a wide ring) and the wgpu texture over the same memory.
fn slot(gpu: &Gpu, width: u32, height: u32, format: wgpu::TextureFormat) -> Result<Slot, String> {
    let wide = format == IN_FRAME_WIDE_FORMAT;
    let (pixel_format, metal_format) = if wide {
        (
            objc2_core_video::kCVPixelFormatType_64RGBAHalf,
            MTLPixelFormat::RGBA16Float,
        )
    } else {
        (kCVPixelFormatType_32BGRA, MTLPixelFormat::BGRA8Unorm)
    };
    // SAFETY: CoreVideo's constant keys; an empty dictionary asks for an IOSurface with default properties.
    let attributes = unsafe {
        let surface_properties = CFDictionary::<CFType, CFType>::empty();
        let keys: [&CFString; 2] = [
            kCVPixelBufferIOSurfacePropertiesKey,
            kCVPixelBufferMetalCompatibilityKey,
        ];
        let values: [&CFType; 2] = [&surface_properties, CFBoolean::new(true)];
        CFDictionary::from_slices(&keys, &values)
    };
    let mut out = ptr::null_mut();
    // SAFETY: a writable out pointer; the attributes dictionary outlives the call.
    let status = unsafe {
        CVPixelBufferCreate(
            None,
            width as usize,
            height as usize,
            pixel_format,
            Some(attributes.as_opaque()),
            NonNull::from(&mut out),
        )
    };
    if status != kCVReturnSuccess {
        return Err(format!("CVPixelBufferCreate {width}x{height}: {status}"));
    }
    let out = NonNull::new(out).ok_or("CVPixelBufferCreate gave no buffer")?;
    // SAFETY: a successful create hands over its +1 reference.
    let buffer = unsafe { CFRetained::from_raw(out) };
    let surface = CVPixelBufferGetIOSurface(Some(&buffer)).ok_or("the buffer has no IOSurface")?;
    // SAFETY: a plain 2D descriptor; the IOSurface is BGRA8 at the texture's size, plane 0.
    let raw = unsafe {
        let desc = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
            metal_format,
            width as usize,
            height as usize,
            false,
        );
        desc.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
        desc.setStorageMode(MTLStorageMode::Shared);
        let hal = gpu
            .device
            .as_hal::<wgpu::hal::api::Metal>()
            .ok_or("the device is not a Metal device")?;
        hal.raw_device()
            .newTextureWithDescriptor_iosurface_plane(&desc, &surface, 0)
            .ok_or("newTextureWithDescriptor:iosurface:plane: refused")?
    };
    let extent = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    // SAFETY: the raw texture is a live 2D BGRA8 render target of this size on this device; wgpu takes its reference.
    let texture = unsafe {
        let hal_texture = wgpu::hal::metal::Device::texture_from_raw(
            raw,
            format,
            MTLTextureType::Type2D,
            1,
            1,
            wgpu::hal::CopyExtent {
                width,
                height,
                depth: 1,
            },
            None,
        );
        gpu.device.create_texture_from_hal::<wgpu::hal::api::Metal>(
            hal_texture,
            &wgpu::TextureDescriptor {
                label: Some("surface3d in-frame"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::TextureUses::UNINITIALIZED,
        )
    };
    Ok(Slot {
        buffer: Buffer(buffer),
        texture,
    })
}

/// The ring slot to draw next: not the newest published (`last`), not the one before it (`before`), and not the one
/// GPUI painted last (`painted`).
pub(crate) fn next_slot(
    last: Option<usize>,
    before: Option<usize>,
    painted: Option<usize>,
    ring: usize,
) -> usize {
    (0..ring)
        .find(|i| Some(*i) != last && Some(*i) != before && Some(*i) != painted)
        .unwrap_or(0)
}

fn run(
    gpu: Arc<Gpu>,
    mut scene: Box<dyn Scene3d>,
    shared: Arc<Shared>,
    format: wgpu::TextureFormat,
    notify: Notify,
) {
    let start = Instant::now();
    let mut ring: Vec<Slot> = Vec::new();
    let mut configured = (0u32, 0u32);
    let (mut last, mut before) = (None::<usize>, None::<usize>);
    let mut deadline: Option<Instant> = None;
    loop {
        // wait until the schedule says draw: a want, the scene's time, a show while it moves, a new size
        let (size, scale, resized, generation) = {
            let Ok(mut st) = shared.state.lock() else {
                shared.stop_view("the producer's state lock is poisoned");
                notify();
                return;
            };
            loop {
                if st.stop {
                    shared.moving.store(false, Relaxed);
                    return;
                }
                let sized = st.size.0 > 0 && st.size.1 > 0;
                let resized = sized && st.size != configured;
                let now = Instant::now();
                let due = if sized {
                    shared
                        .pace
                        .lock()
                        .ok()
                        .and_then(|p| p.as_ref()?.due(now, st.want, resized, deadline))
                } else {
                    None
                };
                let wait = match due {
                    Some(at) if at <= now => break,
                    Some(at) => Some(at - now),
                    None => None,
                };
                st = match wait {
                    Some(wait) => match shared.cv.wait_timeout(st, wait) {
                        Ok((next, _)) => next,
                        Err(_) => {
                            shared.stop_view("the producer's state lock is poisoned");
                            notify();
                            return;
                        }
                    },
                    None => match shared.cv.wait(st) {
                        Ok(next) => next,
                        Err(_) => {
                            shared.stop_view("the producer's state lock is poisoned");
                            notify();
                            return;
                        }
                    },
                };
            }
            st.want = false;
            (
                st.size,
                st.scale,
                st.size != configured,
                shared.generation.current(),
            )
        };
        deadline = None;
        // The new size is known before the ring is rebuilt for it
        if resized {
            match (0..RING)
                .map(|_| slot(&gpu, size.0, size.1, format))
                .collect()
            {
                Ok(slots) => ring = slots,
                Err(why) => {
                    shared.stop_view(&why);
                    notify();
                    return;
                }
            }
            configured = size;
            (last, before) = (None, None);
            shared.painted.store(usize::MAX, Relaxed);
        }
        let painted = Some(shared.painted.load(Relaxed)).filter(|p| *p < ring.len());
        let index = next_slot(last, before, painted, ring.len());
        let view = ring[index]
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("surface3d in-frame"),
            });
        let started = Instant::now();
        let drawn = catch_unwind(AssertUnwindSafe(|| {
            let mut frame = Frame {
                gpu: &gpu,
                encoder: &mut encoder,
                target: &view,
                format,
                size,
                scale,
                now: start.elapsed().as_secs_f64(),
            };
            scene.draw(&mut frame)
        }));
        let Ok(wake) = drawn else {
            shared.stop_view("the scene panicked");
            notify();
            return;
        };
        let submitted = {
            let _submitting = gpu.submitting();
            gpu.queue.submit([encoder.finish()])
        };
        // GPUI reads the buffer on its own queue: publish only what the GPU finished
        let _ = gpu.device.poll(wgpu::PollType::Wait {
            submission_index: Some(submitted),
            timeout: Some(Duration::from_secs(2)),
        });
        let finished = Instant::now();
        let drawn = shared.frames.fetch_add(1, Relaxed) + 1;
        let info = FrameInfo {
            generation,
            sequence: drawn,
            size,
            alpha: Alpha::Opaque,
            color_space: if format == IN_FRAME_WIDE_FORMAT {
                ColorSpace::ExtendedSrgb
            } else {
                ColorSpace::Srgb
            },
            backend: Backend::IoSurface,
        };
        // A frame the view was resized under is counted and still shown (newer than the one held); one older than the
        // held frame is dropped. The next loop draws at the new size
        let offered = shared
            .latest
            .lock()
            .map(|mut latest| {
                latest.offer(
                    info,
                    (index, ring[index].buffer.clone()),
                    shared.generation.current(),
                )
            })
            .unwrap_or(Offer::Published);
        if offered != Offer::Published {
            shared.stale.fetch_add(1, Relaxed);
        }
        if offered == Offer::Dropped {
            continue;
        }
        (last, before) = (Some(index), last);
        shared.published.store(drawn, Relaxed);
        let moving = matches!(wake, Wake::Frame);
        shared.moving.store(moving, Relaxed);
        shared.at_rest.store(!moving, Relaxed);
        let show = shared
            .pace
            .lock()
            .ok()
            .and_then(|mut p| p.as_mut().map(|p| p.drew(started, finished, moving)))
            .unwrap_or(true);
        if show {
            notify();
        }
        if let Wake::At(t) = wake
            && t.is_finite()
            && t >= 0.0
        {
            deadline = Some(start + Duration::from_secs_f64(t));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_producer_leaves_no_motion_behind() {
        // A producer that stops mid-motion must not leave the window asking for frames
        let shared = Shared::default();
        shared.moving.store(true, Relaxed);
        shared.stop_view("a test");
        assert!(shared.stopped.load(Relaxed));
        assert!(!shared.moving.load(Relaxed));
        assert!(shared.at_rest.load(Relaxed));
    }

    #[test]
    fn the_next_slot_is_never_the_newest_the_one_before_it_or_the_one_gpui_painted() {
        // GPUI's frame may still be reading the buffer it painted (its own queue, no sync with wgpu's)
        for painted in 0..RING {
            for last in 0..RING {
                for before in 0..RING {
                    let i = next_slot(Some(last), Some(before), Some(painted), RING);
                    assert!(
                        i != last && i != before && i != painted,
                        "slot {i} with last {last}, before {before}, painted {painted}"
                    );
                }
            }
        }
        // a steady stream (GPUI painting each picture as it is published) visits the slots in turn
        let (mut last, mut before) = (None, None);
        let mut seen = Vec::new();
        for _ in 0..8 {
            let i = next_slot(last, before, last, RING);
            seen.push(i);
            (last, before) = (Some(i), last);
        }
        assert!(seen.windows(2).all(|w| w[0] != w[1]), "{seen:?}");
    }
}

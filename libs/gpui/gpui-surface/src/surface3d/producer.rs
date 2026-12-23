//! The producer: one thread per surface3d view that owns the wgpu surface over the CAMetalLayer and draws only when
//! something asked for a frame (vulpine-gpui-motion's rule: nothing at rest).
//!
//! What wakes it:
//!
//! - the scene's own answer after each frame: [`Wake::Frame`] draws again (paced to the display's rate),
//!   [`Wake::At`] sleeps until that time on the surface's clock, [`Wake::Idle`] waits for the next request;
//! - [`FrameWaker::wake`], from any thread (new data for the scene, a button in the GPUI view);
//! - a new size or scale from the element's placement (the surface is reconfigured and drawn once).
//!
//! A window nobody sees asks for nothing. While the view's window reads hidden (GPUI's own visibility, from AppKit's
//! occlusion notification: ordered out, minimized, off every screen, covered where macOS says so), the producer neither
//! draws nor keeps a timer: a frame owed (a request, the scene's `Wake::Frame` or `Wake::At`, a new size) waits, whole,
//! for the window to be seen again and is drawn then. Before, a frame owed to a hidden window found no drawable and was
//! retried every 100 ms (about 12 wakeups a second for as long as it hid).
//!
//! It never waits on GPUI: the frame goes from wgpu to the layer and Core Animation composites it, so GPUI's display
//! link (parked at rest since the patch) gates no 3D frame, and GPUI draws nothing for one. At rest the thread blocks
//! on a condition variable: no timer, no wakeup.
//!
//! What it survives ([quickgui](https://github.com/egoist/quickgui)'s `gpu.rs:707-729` is the reference):
//!
//! - a `Lost` surface is made again from the layer and configured; an `Outdated` one is configured again;
//! - a `Suboptimal` drawable is dropped, not presented, and the surface configured before the next frame;
//! - a lost device (wgpu's device-lost callback, or a `destroy`) is opened again on the same adapter, the surface made
//!   again on it, and the scene asked to rebuild ([`super::Scene3d::rebuild`]); a scene that cannot stops the view.
//!   Views that shared the lost `Gpu` all move to one replacement ([`Gpu::replacement`]), and
//!   [`super::Surface3d::current_gpu`] reads it;
//! - a scene that panics stops its own view (the panic is caught, logged and counted in `Stats::stopped`); the
//!   window and every other view go on.
//!
//! - a frame the GPU does not finish: a scene that names a [`super::Scene3d::deadline`] is watched. Each frame's
//!   `on_submitted_work_done` marks it finished; while a frame is out the producer polls the device on a timer as well
//!   as each turn, and a frame still out after the bound stops the view on its last picture, named in the log, in
//!   [`super::Stats::missed_deadline`] and in the scene's own words ([`super::Scene3d::missed_deadline`]).
//!
//! Where the scene is made: the producer gets a [`Build`] and runs it first, on its own thread. `Surface3d::open` hands
//! it a scene already built on the main thread (a `Send` one); `open_on_producer` hands it the caller's builder, so the
//! scene is made here and never crosses a thread (it need not be `Send`). A builder that panics stops the view as a
//! panicking scene does. The scene is dropped on this thread too.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use vulpine_gpui_motion::Wake;

use super::deadline::{Deadline, Verdict};
use super::{Frame, Gpu, Scene3d};

#[derive(Debug, Default)]
struct State {
    /// A frame was asked for (a waker, the scene's `Wake::Frame`).
    want: bool,
    /// The picture's size in pixels and the window's scale, from the latest placement.
    size: (u32, u32),
    scale: f32,
    stop: bool,
    /// The view's window is not seen (hidden, minimized, off screen): nothing is drawn and no timer runs.
    hidden: bool,
}

/// What the producer and the view share.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    state: Mutex<State>,
    cv: Condvar,
    pub presents: AtomicU64,
    pub configures: AtomicU64,
    pub wakes: AtomicU64,
    pub skipped: AtomicU64,
    /// Times the producer parked a frame it owed because the window was not seen.
    pub parked: AtomicU64,
    /// Passes of the producer's wait (each wakeup of the waiting thread, and each frame's first look).
    pub turns: AtomicU64,
    pub drawable_w: AtomicU64,
    pub drawable_h: AtomicU64,
    /// Surfaces made again after `Lost`, `Suboptimal` drawables dropped, devices opened again after a loss.
    pub recreated: AtomicU64,
    pub dropped: AtomicU64,
    pub device_lost: AtomicU64,
    /// The producer stopped itself (a scene panic, a device it could not reopen, a scene that cannot rebuild).
    pub stopped: AtomicBool,
    /// It stopped because a frame missed the scene's deadline.
    pub missed_deadline: AtomicBool,
    /// The features of the device the producer draws with now (it changes after a device loss).
    pub features: Mutex<wgpu::Features>,
    /// The gate's injected faults ([`super::Fault`]): each holds until what clears it in wgpu's contract runs, a
    /// `Lost` surface until it is made again, a `Suboptimal` one until it is configured.
    pub inject_lost: AtomicBool,
    pub inject_suboptimal: AtomicBool,
    /// The device the producer draws with after a loss (none: the one the view opened with).
    pub current: Current,
    /// The producer thread's QoS class as read back after it raised it (Darwin's `qos_class_t`; 0 unread).
    pub thread_qos: AtomicU32,
    /// The latest profiled frame read back (feature `profile`).
    #[cfg(feature = "profile")]
    pub profile: Mutex<Option<super::profile::FrameProfile>>,
}

/// The producer's device after a device loss, for [`super::Surface3d::current_gpu`].
#[derive(Default)]
pub(crate) struct Current(Mutex<Option<Arc<Gpu>>>);

impl Current {
    pub fn get(&self) -> Option<Arc<Gpu>> {
        self.0.lock().ok().and_then(|g| g.clone())
    }

    fn set(&self, gpu: Arc<Gpu>) {
        if let Ok(mut g) = self.0.lock() {
            *g = Some(gpu);
        }
    }
}

impl std::fmt::Debug for Current {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.get().is_some() {
            "Current(replaced)"
        } else {
            "Current(opened)"
        })
    }
}

impl Shared {
    /// The latest profiled frame (always `None` without the `profile` feature).
    pub fn pass_profile(&self) -> Option<super::profile::FrameProfile> {
        #[cfg(feature = "profile")]
        {
            self.profile.lock().ok().and_then(|p| p.clone())
        }
        #[cfg(not(feature = "profile"))]
        {
            None
        }
    }

    fn with(&self, f: impl FnOnce(&mut State)) {
        if let Ok(mut s) = self.state.lock() {
            f(&mut s);
        }
        self.cv.notify_one();
    }

    pub fn wake(&self) {
        self.wakes.fetch_add(1, Relaxed);
        self.with(|s| s.want = true);
    }

    /// A placement's new size: the producer reconfigures and draws once.
    pub fn resize(&self, width: u32, height: u32, scale: f32) {
        self.with(|s| {
            if s.size != (width, height) || s.scale != scale {
                s.size = (width, height);
                s.scale = scale;
                s.want = true;
            }
        });
    }

    pub fn stop(&self) {
        self.with(|s| s.stop = true);
    }

    /// Whether the view's window is seen. Hidden, the producer parks with no timer; seen again, it draws at once (a
    /// frame it owed, or one frame if it owed none: the layer may hold what the system kept). A report that changes
    /// nothing wakes nobody.
    pub fn set_seen(&self, seen: bool) {
        let Ok(mut s) = self.state.lock() else {
            return;
        };
        if s.hidden == seen {
            s.hidden = !seen;
            // 2: a show always draws (one frame; a scene at rest answers Idle to it), whatever was owed
            s.want |= seen;
            drop(s);
            self.cv.notify_one();
        }
    }

    /// Whether the producer takes its window to be seen.
    pub fn seen(&self) -> bool {
        self.state.lock().map(|s| !s.hidden).unwrap_or(true)
    }

    fn set_features(&self, features: wgpu::Features) {
        if let Ok(mut f) = self.features.lock() {
            *f = features;
        }
    }
}

/// Asks a surface3d view for a frame, from any thread. Cheap to clone.
#[derive(Clone, Debug)]
pub struct FrameWaker(pub(crate) Arc<Shared>);

impl FrameWaker {
    /// The scene has something new to show: draw one frame (and more if the scene answers [`Wake::Frame`]).
    pub fn wake(&self) {
        self.0.wake();
    }
}

/// The pacer: frames on a fixed schedule of one display period (the original's: sleep to the next tick, never more than
/// one period behind), so a frame that waited for a drawable does not push every later one back (a pause measured from
/// the last present held the orb at 52 fps). wgpu's FIFO presents are also held to the vsync. A burst after rest starts
/// a new schedule.
struct Pacer {
    period: Duration,
    next: Option<Instant>,
}

/// The tick a frame waits for: the scheduled one unless the schedule is more than a period behind.
fn tick(next: Option<Instant>, now: Instant, period: Duration) -> Instant {
    match next {
        Some(next) if next + period > now => next,
        _ => now,
    }
}

impl Pacer {
    fn wait(&mut self) {
        let now = Instant::now();
        let at = tick(self.next, now, self.period);
        if at > now {
            std::thread::sleep(at - now);
        }
        self.next = Some(at + self.period);
    }
}

/// What the loop does after one frame, from the scene's answer, on the surface's clock (seconds since `start`).
pub(crate) fn after(wake: Wake, start: Instant) -> (bool, Option<Instant>) {
    match wake {
        Wake::Frame => (true, None),
        Wake::At(at) if at.is_finite() && at >= 0.0 => {
            (false, Some(start + Duration::from_secs_f64(at)))
        }
        Wake::At(_) | Wake::Idle => (false, None),
    }
}

/// How the producer gets its scene: run once on the producer thread before the first frame. Only the builder crosses
/// threads; the scene it returns stays on the producer.
pub(crate) type Build = Box<dyn FnOnce(&Gpu, wgpu::TextureFormat) -> Box<dyn Scene3d> + Send>;

/// Surface faults in a row after which the producer waits `FAULT_PAUSE` before it tries again (a surface that stays
/// lost, a drawable refused every frame): never a spin.
const FAULTS_BEFORE_PAUSE: u32 = 3;
const FAULT_PAUSE: Duration = Duration::from_millis(100);

/// What one acquire asks the loop to do.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Fix {
    /// Configure the surface again, then draw.
    Configure,
    /// Make the surface again from the layer, configure it, then draw.
    Recreate,
    /// Skip this frame and try again in 100 ms (a timeout, a hidden window, a validation error).
    Later,
}

/// What a drawable that is not `Success` asks for (wgpu 30's `CurrentSurfaceTexture`). `Suboptimal`'s drawable is
/// dropped by the caller before reconfiguring: it no longer matches the layer.
pub(crate) fn fix_for(acquired: &wgpu::CurrentSurfaceTexture) -> Option<Fix> {
    use wgpu::CurrentSurfaceTexture as C;
    match acquired {
        C::Success(_) => None,
        C::Suboptimal(_) | C::Outdated => Some(Fix::Configure),
        C::Lost => Some(Fix::Recreate),
        _ => Some(Fix::Later),
    }
}

/// A panic's message, for the log line.
pub(crate) fn panic_text(panic: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = panic.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = panic.downcast_ref::<String>() {
        s.clone()
    } else {
        "a panic without a message".into()
    }
}

/// What the producer draws into: the wgpu surface over the view's CAMetalLayer, the layer itself (alive while the
/// producer runs: the view joins it before the layer goes) and the drawable's format.
pub(crate) struct Target {
    pub surface: wgpu::Surface<'static>,
    pub layer: usize,
    pub color: super::OutputColor,
    /// `Opaque`, or a mode that keeps the scene's alpha ([`super::Options::transparent`]).
    pub alpha: wgpu::CompositeAlphaMode,
    /// Where the frame a scene rests on is read back to ([`super::Options::rest_snapshot`]).
    pub snapshot: Option<Arc<super::snapshot::RestSnapshot>>,
}

impl Target {
    /// The surface made again over the same layer (after `Lost`, or on a new device).
    fn recreate(&mut self, gpu: &Gpu) -> Result<(), String> {
        // SAFETY: the layer outlives the surface (Target's contract: the producer is joined before the layer goes).
        let surface = unsafe {
            gpu.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(
                    self.layer as *mut std::ffi::c_void,
                ))
        }
        .map_err(|e| e.to_string())?;
        // Keep the output immutable: rebuilding with a different format would invalidate the scene's pipelines.
        // A replacement that cannot honor it stops this view rather than presenting with a false color tag.
        if !self
            .color
            .supported(&surface.get_capabilities(&gpu.adapter))
        {
            return Err(format!("replacement surface cannot take {:?}", self.color));
        }
        self.surface = surface;
        Ok(())
    }
}

pub(crate) struct Producer {
    pub shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Producer {
    pub fn start(
        gpu: Arc<Gpu>,
        target: Target,
        build: Build,
        max_fps: f64,
        name: String,
    ) -> Result<Producer, String> {
        let shared = Arc::new(Shared::default());
        shared.set_features(gpu.caps.features);
        let s = shared.clone();
        let period = Duration::from_secs_f64(1.0 / max_fps.clamp(1.0, 240.0));
        let thread = std::thread::Builder::new()
            .name(name)
            .spawn(move || run(gpu, target, build, s, period))
            .map_err(|e| e.to_string())?;
        Ok(Producer {
            shared,
            thread: Some(thread),
        })
    }
}

impl Drop for Producer {
    fn drop(&mut self) {
        self.shared.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Configures the surface for `size` with no other view submitting (the device's submit lock), and says whether
/// wgpu took it (an error scope around the call: a refused configure leaves the old drawable).
fn configure(gpu: &Gpu, target: &Target, size: (u32, u32)) -> bool {
    let _quiet = gpu.submit.lock();
    let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    target.surface.configure(
        &gpu.device,
        &wgpu::SurfaceConfiguration {
            usage: usage(target, gpu),
            format: target.color.format(),
            width: size.0,
            height: size.1,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: target.alpha,
            view_formats: vec![],
            color_space: target.color.surface_space(),
        },
    );
    match pollster::block_on(scope.pop()) {
        None => {
            // SAFETY: the target's layer is alive while the producer runs (Target's contract).
            let tagged = unsafe {
                super::host::tag_color(target.layer as *mut objc2::runtime::AnyObject, target.color)
            };
            if !tagged {
                eprintln!(
                    "surface3d: cannot create {:?} color space; frame not presented",
                    target.color
                );
            }
            tagged
        }
        Some(e) => {
            eprintln!("surface3d: configure {}x{}: {e}", size.0, size.1);
            false
        }
    }
}

/// The drawable's usage: a render target, and a copy source when its window reads the rested frame back and the surface
/// allows it.
fn usage(target: &Target, gpu: &Gpu) -> wgpu::TextureUsages {
    let copyable = target.snapshot.is_some()
        && target
            .surface
            .get_capabilities(&gpu.adapter)
            .usages
            .contains(wgpu::TextureUsages::COPY_SRC);
    if copyable {
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC
    } else {
        wgpu::TextureUsages::RENDER_ATTACHMENT
    }
}

/// Whether a frame the scene answered `wake` for is read back for its window's glass (a rest), or withdraws the
/// snapshot (the scene moves, or draws again at a time of its own).
pub(crate) fn rest_readback(wake: Wake) -> bool {
    matches!(wake, Wake::Idle)
}

/// A rested frame's copy on its way to the CPU.
struct Readback {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    padded: u32,
}

/// Copies the drawable into a mappable buffer in the frame's own encoder (`None`: the drawable is not a copy source).
fn copy_rest(
    gpu: &Gpu,
    encoder: &mut wgpu::CommandEncoder,
    texture: &wgpu::Texture,
    color: super::OutputColor,
) -> Option<Readback> {
    if !texture.usage().contains(wgpu::TextureUsages::COPY_SRC) {
        return None;
    }
    let (width, height) = (texture.width(), texture.height());
    let row = width * super::snapshot::texel_bytes(color);
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("surface3d rest snapshot"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    Some(Readback {
        buffer,
        width,
        height,
        padded,
    })
}

/// Waits for the copy (the scene is at rest: nothing else is drawing on this thread), converts it to BGRA8 and hands it
/// to the window.
fn finish_rest(
    gpu: &Gpu,
    readback: Readback,
    color: super::OutputColor,
    snapshot: &super::snapshot::RestSnapshot,
) {
    let slice = readback.buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r.is_ok());
    });
    let _ = gpu.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_secs(2)),
    });
    if rx.recv_timeout(Duration::from_secs(2)) != Ok(true) {
        snapshot.refuse();
        return;
    }
    let mut bgra = Vec::with_capacity((readback.width * readback.height * 4) as usize);
    {
        let Ok(bytes) = slice.get_mapped_range() else {
            readback.buffer.unmap();
            snapshot.refuse();
            return;
        };
        for row in bytes.chunks_exact(readback.padded as usize) {
            super::snapshot::row_to_bgra(color, row, readback.width as usize, &mut bgra);
        }
    }
    readback.buffer.unmap();
    snapshot.rested(readback.width, readback.height, bgra);
}

/// The surface's next drawable, with the gate's injected faults in front of wgpu's answer.
fn acquire(target: &Target, shared: &Shared) -> wgpu::CurrentSurfaceTexture {
    if shared.inject_lost.load(Relaxed) {
        return wgpu::CurrentSurfaceTexture::Lost;
    }
    match target.surface.get_current_texture() {
        wgpu::CurrentSurfaceTexture::Success(t) if shared.inject_suboptimal.load(Relaxed) => {
            wgpu::CurrentSurfaceTexture::Suboptimal(t)
        }
        other => other,
    }
}

/// Darwin's `QOS_CLASS_USER_INTERACTIVE` (`qos_class_t`): the class of the main thread and of frame work.
pub(crate) const QOS_USER_INTERACTIVE: u32 = 0x21;

/// The calling thread to USER_INTERACTIVE. A std thread starts at DEFAULT, the class `rustc` runs at, so a background
/// build could starve the producer's frames on Apple silicon (the scheduler places threads by class). The class read
/// back afterwards (`None` off macOS or when it cannot be read).
pub(crate) fn promote_frame_thread() -> Option<u32> {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
        }
        // SAFETY: sets the calling thread's own class; no pointer crosses.
        let rc = unsafe { pthread_set_qos_class_self_np(QOS_USER_INTERACTIVE, 0) };
        if rc != 0 {
            eprintln!(
                "surface3d: the producer thread's QoS stays as it was (pthread_set_qos_class_self_np: {rc})"
            );
        }
    }
    thread_qos()
}

/// The calling thread's QoS class (`pthread_get_qos_class_np`).
#[cfg(target_os = "macos")]
pub(crate) fn thread_qos() -> Option<u32> {
    unsafe extern "C" {
        fn pthread_self() -> *mut std::ffi::c_void;
        fn pthread_get_qos_class_np(
            thread: *mut std::ffi::c_void,
            qos_class: *mut u32,
            relative_priority: *mut i32,
        ) -> i32;
    }
    let (mut class, mut relative) = (0u32, 0i32);
    // SAFETY: reads the calling thread's own class into two locals.
    let rc = unsafe { pthread_get_qos_class_np(pthread_self(), &mut class, &mut relative) };
    (rc == 0).then_some(class)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn thread_qos() -> Option<u32> {
    None
}

/// The view stops itself: logged, counted, the thread ends (the window and the other views go on).
fn stop_view(shared: &Shared, why: &str) {
    eprintln!("surface3d: the view stops: {why}");
    shared.stopped.store(true, Relaxed);
}

/// A failed replacement cannot safely present with this scene's immutable output contract. End the producer,
/// just as device recovery does, instead of retrying the old lost surface forever (even for an idle scene).
fn record_recreation(shared: &Shared, result: Result<(), String>) -> bool {
    match result {
        Ok(()) => {
            shared.recreated.fetch_add(1, Relaxed);
            shared.inject_lost.store(false, Relaxed);
            true
        }
        Err(why) => {
            stop_view(
                shared,
                &format!("the lost surface was not made again: {why}"),
            );
            false
        }
    }
}

/// The watchdog's answer after one non-blocking poll (which runs wgpu's completion callbacks): `Err` when the oldest
/// frame out missed the bound, else when to look again (none: no frame out).
fn watch(gpu: &Gpu, deadline: &mut Deadline) -> Result<Option<Instant>, (u64, Duration)> {
    let _ = gpu.device.poll(wgpu::PollType::Poll);
    match deadline.check(Instant::now()) {
        Verdict::Clear => Ok(None),
        Verdict::Waiting(at) => Ok(Some(at)),
        Verdict::Missed { frame, waited } => Err((frame, waited)),
    }
}

/// The watchdog stops the view: the scene says so in its words, the stop is logged with the view's name and counted.
fn missed(shared: &Shared, scene: &mut dyn Scene3d, frame: u64, waited: Duration, bound: Duration) {
    let _ = catch_unwind(AssertUnwindSafe(|| scene.missed_deadline(frame, waited)));
    shared.missed_deadline.store(true, Relaxed);
    let name = std::thread::current()
        .name()
        .unwrap_or("surface3d")
        .to_string();
    stop_view(
        shared,
        &format!(
            "{name}: the GPU had not finished frame {frame} after {:.1} s (its deadline is {:.1} s); stopped on its \
             last picture",
            waited.as_secs_f32(),
            bound.as_secs_f32()
        ),
    );
}

/// After a device loss: a new device on the same adapter (the one every view of the lost `Gpu` moves to,
/// [`Gpu::replacement`]), the surface made again on it, the scene rebuilt there.
fn reopen(gpu: &Gpu, target: &mut Target, scene: &mut dyn Scene3d) -> Result<Arc<Gpu>, String> {
    let fresh = gpu.replacement().map_err(|e| e.to_string())?;
    target.recreate(&fresh)?;
    let format = target.color.format();
    match catch_unwind(AssertUnwindSafe(|| scene.rebuild(&fresh, format))) {
        Ok(true) => Ok(fresh),
        Ok(false) => Err("the device was lost and the scene cannot rebuild on a new one".into()),
        Err(panic) => Err(format!(
            "the scene panicked rebuilding on a new device: {}",
            panic_text(panic.as_ref())
        )),
    }
}

/// What the waiting producer does next.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Next {
    /// Draw a frame now.
    Draw,
    /// Sleep until then (the scene's own time, or a drawable's retry), or until a request.
    Until(Instant),
    /// Sleep until a request: no timer.
    Wait,
}

/// The producer's next step from its state, the scene's "again" (`Wake::Frame`), its own time (`deadline`: the scene's
/// `Wake::At`, or the retry of a drawable it got none for) and the size it last configured. A window nobody sees gets
/// neither a frame nor a timer; what it was owed stays owed. Private like `State`, which it reads
/// (`private_interfaces`: a crate-visible fn taking a module-private type).
fn next(
    st: &State,
    again: bool,
    deadline: Option<Instant>,
    configured: (u32, u32),
    now: Instant,
) -> Next {
    let sized = st.size.0 > 0 && st.size.1 > 0;
    if !sized || st.hidden {
        return Next::Wait;
    }
    if again || st.want || st.size != configured {
        return Next::Draw;
    }
    match deadline {
        Some(at) if now >= at => Next::Draw,
        Some(at) => Next::Until(at),
        None => Next::Wait,
    }
}

/// Whether the producer owes a frame (a request, the scene's "again" or its own time, a new size).
fn owes(st: &State, again: bool, deadline: Option<Instant>, configured: (u32, u32)) -> bool {
    again
        || st.want
        || deadline.is_some()
        || (st.size != configured && st.size.0 > 0 && st.size.1 > 0)
}

/// How the producer's wait ends.
#[derive(Debug, PartialEq)]
pub(crate) enum Waited<E> {
    /// Draw a frame at this size and scale.
    Draw((u32, u32), f32),
    /// The view is stopping (or its state's lock was poisoned).
    Stop,
    /// The look the wait was given refused (the watchdog's missed deadline).
    Look(E),
}

/// The producer's wait, apart from the GPU: blocks until the state says to draw (a request, a new size, the scene's
/// "again" or its own time), the view stops, or `look` (run every time the wait looks; `Ok(Some(at))`: look again
/// then) refuses. A window nobody sees waits on the condition variable alone, with no timer but `look`'s; the first
/// wait of a park is counted in `Shared::parked`. Each pass is counted in `Shared::turns`.
pub(crate) fn wait_turn<E>(
    shared: &Shared,
    again: bool,
    deadline: Option<Instant>,
    configured: (u32, u32),
    parked: &mut bool,
    mut look: impl FnMut() -> Result<Option<Instant>, E>,
) -> Waited<E> {
    let Ok(mut st) = shared.state.lock() else {
        return Waited::Stop;
    };
    loop {
        shared.turns.fetch_add(1, Relaxed);
        if st.stop {
            return Waited::Stop;
        }
        let look_again = match look() {
            Ok(at) => at,
            Err(e) => return Waited::Look(e),
        };
        let scene_at = match next(&st, again, deadline, configured, Instant::now()) {
            Next::Draw => break,
            Next::Until(at) => Some(at),
            Next::Wait => None,
        };
        // A frame owed to a window nobody sees waits for the show, with no timer (counted once a wait)
        if st.hidden && !*parked && owes(&st, again, deadline, configured) {
            shared.parked.fetch_add(1, Relaxed);
            *parked = true;
        }
        match [scene_at, look_again].into_iter().flatten().min() {
            Some(at) => {
                let wait = at.saturating_duration_since(Instant::now());
                let Ok((next, _)) = shared.cv.wait_timeout(st, wait) else {
                    return Waited::Stop;
                };
                st = next;
            }
            None => {
                let Ok(next) = shared.cv.wait(st) else {
                    return Waited::Stop;
                };
                st = next;
            }
        }
    }
    st.want = false;
    *parked = false;
    Waited::Draw(st.size, st.scale)
}

fn run(gpu: Arc<Gpu>, target: Target, build: Build, shared: Arc<Shared>, period: Duration) {
    let (mut gpu, mut target) = (gpu, target);
    // The scene is made here (a builder from `open_on_producer`) or unwrapped (a scene built on the main thread).
    let format = target.color.format();
    let mut scene = match catch_unwind(AssertUnwindSafe(|| build(&gpu, format))) {
        Ok(scene) => scene,
        Err(panic) => {
            stop_view(
                &shared,
                &format!(
                    "the scene panicked while it was built: {}",
                    panic_text(panic.as_ref())
                ),
            );
            return;
        }
    };
    // Frames at USER_INTERACTIVE, after the build (a pipeline compiles at its caller's class, and Apple asks for
    // DEFAULT there)
    shared
        .thread_qos
        .store(promote_frame_thread().unwrap_or(0), Relaxed);
    let start = Instant::now();
    // The view's pass profiler (feature `profile`; none on a device without timestamps)
    #[cfg(feature = "profile")]
    let mut profiler = super::profile::Profiler::new(&gpu);
    // A scene that names a deadline is watched
    let mut watched = scene.deadline().map(Deadline::new);
    let mut pacer = Pacer { period, next: None };
    let mut configured = (0u32, 0u32);
    let mut again = false;
    let mut deadline: Option<Instant> = None;
    // Surface faults in a row.
    let mut faults = 0u32;
    // This wait has already counted its park.
    let mut parked = false;
    loop {
        // Wait for a reason to draw: a request, a new size, the scene's own time, or the scene's "again". The frames
        // out are looked at against the scene's deadline every time the wait looks.
        let look = || match watched.as_mut().map(|w| (watch(&gpu, w), w.bound())) {
            Some((Err((frame, waited)), bound)) => Err((frame, waited, bound)),
            Some((Ok(at), _)) => Ok(at),
            None => Ok(None),
        };
        let (size, scale) = match wait_turn(&shared, again, deadline, configured, &mut parked, look)
        {
            Waited::Draw(size, scale) => (size, scale),
            Waited::Stop => return,
            Waited::Look((frame, waited, bound)) => {
                missed(&shared, scene.as_mut(), frame, waited, bound);
                return;
            }
        };
        again = false;
        deadline = None;
        // One poll a drawing turn (none at rest): wgpu reports a lost or destroyed device from its maintenance.
        if gpu.poll_lost() {
            shared.device_lost.fetch_add(1, Relaxed);
            match reopen(&gpu, &mut target, scene.as_mut()) {
                Ok(fresh) => {
                    gpu = fresh;
                    shared.current.set(gpu.clone());
                    shared.set_features(gpu.caps.features);
                    shared.inject_lost.store(false, Relaxed);
                    configured = (0, 0);
                    #[cfg(feature = "profile")]
                    {
                        profiler = super::profile::Profiler::new(&gpu);
                    }
                }
                Err(why) => {
                    stop_view(&shared, &why);
                    return;
                }
            }
        }
        if faults >= FAULTS_BEFORE_PAUSE {
            std::thread::sleep(FAULT_PAUSE);
        }
        if size != configured {
            if !configure(&gpu, &target, size) {
                // refused: keep the old size on record and try again in 50 ms
                shared.skipped.fetch_add(1, Relaxed);
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            configured = size;
            shared.inject_suboptimal.store(false, Relaxed);
            shared.configures.fetch_add(1, Relaxed);
            shared.drawable_w.store(u64::from(size.0), Relaxed);
            shared.drawable_h.store(u64::from(size.1), Relaxed);
        }
        pacer.wait();
        let acquired = acquire(&target, &shared);
        let texture = match fix_for(&acquired) {
            None => {
                let wgpu::CurrentSurfaceTexture::Success(t) = acquired else {
                    unreachable!("fix_for answers None only for Success");
                };
                faults = 0;
                t
            }
            Some(fix) => {
                // A Suboptimal drawable is dropped here, never presented.
                if matches!(acquired, wgpu::CurrentSurfaceTexture::Suboptimal(_)) {
                    shared.dropped.fetch_add(1, Relaxed);
                }
                drop(acquired);
                shared.skipped.fetch_add(1, Relaxed);
                faults = faults.saturating_add(1);
                match fix {
                    Fix::Configure => configured = (0, 0),
                    Fix::Recreate => {
                        if !record_recreation(&shared, target.recreate(&gpu)) {
                            return;
                        }
                        configured = (0, 0);
                    }
                    // a timeout or an occluded window: try again in 100 ms, never spin
                    Fix::Later => deadline = Some(Instant::now() + Duration::from_millis(100)),
                }
                continue;
            }
        };
        let view = texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("surface3d"),
            });
        let drawn = catch_unwind(AssertUnwindSafe(|| {
            let now = start.elapsed().as_secs_f64();
            let mut draw = |encoder: &mut wgpu::CommandEncoder| {
                let mut frame = Frame {
                    gpu: &gpu,
                    encoder,
                    target: &view,
                    format: target.color.format(),
                    size,
                    scale,
                    now,
                };
                scene.draw(&mut frame)
            };
            // A profiled frame's passes nest under the view's name
            #[cfg(feature = "profile")]
            if let Some(p) = profiler.as_ref() {
                let name = std::thread::current()
                    .name()
                    .unwrap_or("surface3d")
                    .to_owned();
                return p.scoped(|| super::profile::group(&mut encoder, &name, &mut draw));
            }
            draw(&mut encoder)
        }));
        let wake = match drawn {
            Ok(wake) => wake,
            Err(panic) => {
                // the frame is not presented; the scene's state is not trusted again
                drop(texture);
                stop_view(
                    &shared,
                    &format!("the scene panicked: {}", panic_text(panic.as_ref())),
                );
                return;
            }
        };
        // A frame the scene rests on is copied for its window's glass; a moving one withdraws it
        let readback = match &target.snapshot {
            Some(snapshot) if rest_readback(wake) => {
                let copy = copy_rest(&gpu, &mut encoder, &texture.texture, target.color);
                if copy.is_none() {
                    snapshot.refuse();
                }
                copy
            }
            Some(snapshot) => {
                snapshot.moved();
                None
            }
            None => None,
        };
        #[cfg(not(feature = "profile"))]
        {
            let _submitting = gpu.submit.lock();
            gpu.queue.submit([encoder.finish()]);
            gpu.queue.present(texture);
        }
        // Once the GPU has finished the frame its stamps resolve in a submission of their own, and a frame or two later
        // they are read
        #[cfg(feature = "profile")]
        {
            let submitted = {
                let _submitting = gpu.submit.lock();
                let index = gpu.queue.submit([encoder.finish()]);
                gpu.queue.present(texture);
                index
            };
            if let Some(p) = profiler.as_ref() {
                p.resolve_after(&gpu, submitted);
                let _ = gpu.device.poll(wgpu::PollType::Poll);
                let frame = p.finished(&gpu.queue).filter(|f| !f.passes.is_empty());
                if let (Some(frame), Ok(mut last)) = (frame, shared.profile.lock()) {
                    *last = Some(frame);
                }
            }
        }
        if let Some(watched) = watched.as_mut() {
            // the callback covers every submission before it, this frame's included
            let (frame, done) = watched.submitted(Instant::now());
            gpu.queue
                .on_submitted_work_done(move || Deadline::finish(&done, frame));
        }
        if let (Some(readback), Some(snapshot)) = (readback, target.snapshot.as_deref()) {
            finish_rest(&gpu, readback, target.color, snapshot);
        }
        shared.presents.fetch_add(1, Relaxed);
        (again, deadline) = after(wake, start);
    }
}

// The two-view configure race gate; a child module, so it drives `configure` and `acquire` as the producer does.
#[cfg(test)]
#[path = "configure_race_tests.rs"]
mod configure_race_tests;

// What the present path keeps of a value past white, per output mode; a child module for `configure`.
#[cfg(test)]
#[path = "color_present_tests.rs"]
mod color_present_tests;

#[cfg(test)]
#[path = "producer_tests.rs"]
mod tests;

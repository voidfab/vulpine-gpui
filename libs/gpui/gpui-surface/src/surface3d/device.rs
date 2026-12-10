//! wgpu on GPUI's own MTLDevice. On an M3 wgpu's adapter and the CAMetalLayers GPUI's
//! renderer draws into share one MTLDevice (`same_device`); here that is not assumed but chosen: [`Gpu::for_window`]
//! reads the device of every CAMetalLayer in the window's layer tree and opens wgpu on the Metal adapter with the same
//! `registryID`. On a two-GPU Mac whose GPUI window draws on the other GPU it refuses
//! ([`super::Surface3dError::NotGpuiDevice`]) rather than hand frames across devices.

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::NSString;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::Surface3dError;

/// An MTLDevice's identity: its pointer, its `registryID` (global to the machine) and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceId {
    pub ptr: usize,
    pub registry_id: u64,
    pub name: String,
}

/// The identity of a live `id<MTLDevice>`.
///
/// # Safety
/// `device` must be a live MTLDevice object.
unsafe fn identify(device: *mut AnyObject) -> DeviceId {
    // SAFETY: the caller's contract; registryID and name are plain getters.
    unsafe {
        let registry_id: u64 = msg_send![device, registryID];
        let name: Option<Retained<NSString>> = msg_send![device, name];
        DeviceId {
            ptr: device as usize,
            registry_id,
            name: name.map(|n| n.to_string()).unwrap_or_default(),
        }
    }
}

/// The devices of every CAMetalLayer under `layer`, depth first.
///
/// # Safety
/// `layer` must be a live CALayer, read on the main thread.
unsafe fn metal_layers(layer: *mut AnyObject, out: &mut Vec<DeviceId>) {
    if layer.is_null() {
        return;
    }
    let Some(metal) = AnyClass::get(c"CAMetalLayer") else {
        return;
    };
    // SAFETY: CALayer getters on the main thread; sublayers is an NSArray of CALayers.
    unsafe {
        let is_metal: bool = msg_send![layer, isKindOfClass: metal];
        if is_metal {
            let device: *mut AnyObject = msg_send![layer, device];
            if !device.is_null() {
                out.push(identify(device));
            }
        }
        let sublayers: *mut AnyObject = msg_send![layer, sublayers];
        if !sublayers.is_null() {
            let n: usize = msg_send![sublayers, count];
            for i in 0..n {
                let child: *mut AnyObject = msg_send![sublayers, objectAtIndex: i];
                metal_layers(child, out);
            }
        }
    }
}

/// The devices of the layers of `view` and of every view under it.
///
/// # Safety
/// `view` must be a live NSView, read on the main thread.
unsafe fn view_layers(view: *mut AnyObject, out: &mut Vec<DeviceId>) {
    if view.is_null() {
        return;
    }
    // SAFETY: NSView getters on the main thread; subviews is an NSArray of NSViews.
    unsafe {
        let layer: *mut AnyObject = msg_send![view, layer];
        metal_layers(layer, out);
        let subviews: *mut AnyObject = msg_send![view, subviews];
        if !subviews.is_null() {
            let n: usize = msg_send![subviews, count];
            for i in 0..n {
                let child: *mut AnyObject = msg_send![subviews, objectAtIndex: i];
                view_layers(child, out);
            }
        }
    }
}

/// The MTLDevices GPUI's renderer layers hold in this window (main thread). The walk starts at GPUI's own view (the
/// window handle's): its CAMetalLayer exists, with its device, from the moment the window is built, while the
/// window's content view may not be layer-backed until it is first shown.
pub fn gpui_devices(window: &gpui::Window) -> Vec<DeviceId> {
    let mut out = Vec::new();
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return out;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return out;
    };
    // SAFETY: GPUI's live view, read on the main thread (GPUI's update runs there).
    unsafe { view_layers(appkit.ns_view.as_ptr().cast(), &mut out) };
    out
}

/// The MTLDevice under a wgpu adapter.
pub fn adapter_device(adapter: &wgpu::Adapter) -> Option<DeviceId> {
    // SAFETY: reading the hal adapter's device handle; nothing is mutated.
    unsafe {
        let hal = adapter.as_hal::<wgpu::hal::api::Metal>()?;
        let raw = hal.raw_device();
        Some(identify(raw as *const _ as *mut AnyObject))
    }
}

/// The adapter whose device is GPUI's: every GPUI layer must agree on one `registryID`, and an adapter must carry it.
pub(crate) fn pick(gpui: &[DeviceId], adapters: &[Option<DeviceId>]) -> Option<usize> {
    let first = gpui.first()?;
    if gpui.iter().any(|d| d.registry_id != first.registry_id) {
        return None;
    }
    adapters.iter().position(|a| {
        a.as_ref()
            .is_some_and(|a| a.registry_id == first.registry_id)
    })
}

/// What a window's 3D views would use from the device beyond WebGPU's baseline: optional features and the adapter's own
/// limits. The device gets what the adapter offers of it ([`grant`]); what it got is [`Gpu::caps`], which a scene reads
/// before it builds a pipeline that needs a feature. A wish the adapter cannot meet is a cap of false, never a refused
/// device.
///
/// One wgpu device serves every view opened on one [`Gpu`] (every view in a window, on GPUI's own MTLDevice), and
/// wgpu validates each pipeline against its device's features: a `Gpu` shared by several views is opened with the
/// [`DeviceWish::union`] of what they need. A view opened with [`super::Surface3d::open_with_options`] gets its own
/// `Gpu` and its own wish.
#[derive(Clone, Copy, Debug, Default)]
pub struct DeviceWish {
    /// Optional features to ask for (empty: none, the old behavior).
    pub features: wgpu::Features,
    /// Ask for the adapter's own limits instead of WebGPU's defaults (larger buffers, bindings and workgroups).
    pub adapter_limits: bool,
    /// wgpu's opt-in for its `EXPERIMENTAL_*` features (unsafe to enable, see `wgpu::ExperimentalFeatures`):
    /// without it they are dropped from the wish and their caps are false.
    pub experimental: wgpu::ExperimentalFeatures,
}

impl DeviceWish {
    /// The list three GPU projects share (ml-drift, wgpu-trunk, manimgx): f16 in shaders, subgroups, GPU timestamps, a
    /// depth32-stencil8 target, and the adapter's limits. Metal offers all of them on wgpu 30.0.1. The cooperative
    /// matrix (`EXPERIMENTAL_COOPERATIVE_MATRIX`, Apple's simdgroup matrix) is added by a caller that also sets
    /// `experimental`.
    pub fn renderer() -> DeviceWish {
        DeviceWish {
            features: wgpu::Features::SHADER_F16
                | wgpu::Features::SUBGROUP
                | wgpu::Features::TIMESTAMP_QUERY
                | wgpu::Features::DEPTH32FLOAT_STENCIL8,
            adapter_limits: true,
            experimental: wgpu::ExperimentalFeatures::disabled(),
        }
    }

    /// Both wishes: for a [`Gpu`] that several views share.
    pub fn union(self, other: DeviceWish) -> DeviceWish {
        DeviceWish {
            features: self.features | other.features,
            adapter_limits: self.adapter_limits || other.adapter_limits,
            experimental: if self.experimental.is_enabled() {
                self.experimental
            } else {
                other.experimental
            },
        }
    }
}

/// What a [`Gpu`]'s device has: the features asked for, those it got, and its limits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Caps {
    /// The wish's features as asked.
    pub asked: wgpu::Features,
    /// The features the device was opened with: the asked ones the adapter offers.
    pub features: wgpu::Features,
    /// The device's limits: WebGPU's defaults, or the adapter's own when the wish asked for them.
    pub limits: wgpu::Limits,
}

impl Caps {
    /// Whether the device has every feature in `features` (a scene's check before a pipeline that needs them).
    pub fn has(&self, features: wgpu::Features) -> bool {
        self.features.contains(features)
    }
}

/// The features and limits to open a device with: the wish's features the adapter offers (its experimental ones only
/// with the opt-in), and its limits or WebGPU's defaults.
pub fn grant(
    wish: &DeviceWish,
    offered: wgpu::Features,
    adapter_limits: &wgpu::Limits,
) -> (wgpu::Features, wgpu::Limits) {
    let mut features = wish.features & offered;
    if !wish.experimental.is_enabled() {
        features &= !wgpu::Features::all_experimental_mask();
    }
    let limits = if wish.adapter_limits {
        adapter_limits.clone()
    } else {
        wgpu::Limits::default()
    };
    (features, limits)
}

/// On an integrated GPU (Apple silicon's unified memory) a device also asks for `MAPPABLE_PRIMARY_BUFFERS`, so a buffer
/// the GPU writes is the one the CPU maps (the frame timer resolves its stamps into the buffer it reads). Never on a
/// discrete GPU, where wgpu warns that such a buffer is slow for the GPU.
pub fn unified(kind: wgpu::DeviceType) -> wgpu::Features {
    if kind == wgpu::DeviceType::IntegratedGpu {
        wgpu::Features::MAPPABLE_PRIMARY_BUFFERS
    } else {
        wgpu::Features::empty()
    }
}

/// A device's health, shared with its callbacks: lost (wgpu's device-lost callback ran) and the errors no error scope
/// caught.
#[derive(Debug, Default)]
pub(crate) struct Health {
    lost: std::sync::atomic::AtomicBool,
    errors: std::sync::atomic::AtomicU64,
}

/// A device opened on `adapter` with `wish`, its callbacks installed: the device-lost callback marks it lost, and an
/// error no scope catches is counted and logged instead of wgpu's default, which panics on whatever thread made the
/// call (GPUI's main thread included).
fn open_device(
    adapter: &wgpu::Adapter,
    wish: &DeviceWish,
) -> Result<(wgpu::Device, wgpu::Queue, Caps, std::sync::Arc<Health>), Surface3dError> {
    use std::sync::atomic::Ordering::Relaxed;
    let unified = unified(adapter.get_info().device_type);
    let wish = &DeviceWish {
        // A profiled build asks every device for timestamps (empty otherwise)
        features: wish.features | unified | super::profile::FEATURES,
        ..*wish
    };
    let (features, limits) = grant(wish, adapter.features(), &adapter.limits());
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("surface3d"),
        required_features: features,
        required_limits: limits.clone(),
        experimental_features: wish.experimental,
        ..Default::default()
    }))
    .map_err(|e| Surface3dError::Device(e.to_string()))?;
    let health = std::sync::Arc::new(Health::default());
    let lost = health.clone();
    device.set_device_lost_callback(move |reason, message| {
        lost.lost.store(true, Relaxed);
        eprintln!("surface3d: the device was lost ({reason:?}): {message}");
    });
    let errors = health.clone();
    device.on_uncaptured_error(std::sync::Arc::new(move |error: wgpu::Error| {
        // The first few in full; a lost device can raise one per call.
        if errors.errors.fetch_add(1, Relaxed) < 4 {
            eprintln!("surface3d: wgpu error: {error}");
        }
    }));
    let caps = Caps {
        asked: wish.features,
        features: device.features() & wish.features,
        limits,
    };
    Ok((device, queue, caps, health))
}

/// A device's render pipelines, compiled once per name and format and shared by every view that draws with that program
/// (each chart compiled its own WGSL before: +158 ms CPU for two). A lost device's replacement ([`Gpu::reopen`]) starts
/// with none, so a rebuilt scene compiles on the new device. Not in [`Health`]: the device's callbacks hold that, and a
/// pipeline holds the device.
#[derive(Debug, Default)]
struct Pipelines {
    cached: std::sync::Mutex<Vec<(&'static str, wgpu::TextureFormat, wgpu::RenderPipeline)>>,
    compiled: std::sync::atomic::AtomicU64,
}

/// wgpu, opened on the MTLDevice GPUI draws with. One per window is enough: every surface3d view in it shares it.
pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// The render pipelines compiled on this device ([`Gpu::pipeline`]).
    pipelines: Pipelines,
    /// The device GPUI's layers and this adapter share.
    pub device_id: DeviceId,
    /// Held around every view's submit and around a surface's configure. wgpu waits for the device to come idle
    /// before it reconfigures a surface, and refuses ("Failed to wait for GPU to come idle") when another view's
    /// producer submits during that wait: the first gate run left a resized view on its old drawable that way.
    ///
    /// Acquire (`get_current_texture`) and the scenes' `queue.write_buffer` / `write_texture` stay outside it, unlike
    /// Graphite's wgpu-sync (configure WRITE; acquire, writes, submit, present READ). They are
    /// harmless: wgpu-core 30's configure refuses only when the queue is not empty after its wait (a submit, which this
    /// lock keeps out) or when the SAME surface still holds a drawable (each view configures and acquires on its own
    /// thread, in turn); another surface's acquire submits nothing and a staged write is not a submission until the
    /// next submit. The two-view gate (producer's `configure_race_tests`) resized one view 20,000 times while another
    /// acquired, wrote and drew inside 9,212 of those configures: 0 refused. Its canary, a submit outside this lock, is
    /// refused 399-400 times in 400.
    pub(crate) submit: std::sync::Mutex<()>,
    /// What the device has ([`DeviceWish`]).
    pub caps: Caps,
    pub(crate) wish: DeviceWish,
    pub(crate) health: std::sync::Arc<Health>,
    /// The device opened in this one's place after it was lost ([`Gpu::replacement`]), so every view that shared this
    /// `Gpu` moves to one new device, not one each.
    successor: std::sync::Mutex<Option<std::sync::Arc<Gpu>>>,
    /// The device's generation. A device opened on a window or headless is epoch 0; its replacement after a loss is one
    /// more ([`Gpu::reopen`]). Anything made on a device and kept outside a view's scene (an imported texture, a
    /// model's buffers) records the epoch it was made on and is made again when the slot's epoch moves
    /// ([`EpochBound`]).
    epoch: u64,
    /// Unique to this device in the process (two lines of devices can both be at epoch 0).
    serial: u64,
}

/// The next device serial (process-wide, never reused).
fn next_serial() -> u64 {
    static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Gpu {
    /// wgpu on this window's GPUI device (main thread, after the window has opened: GPUI's renderer has set its
    /// layer's device by then), with no optional feature and WebGPU's default limits.
    pub fn for_window(window: &gpui::Window) -> Result<Gpu, Surface3dError> {
        Gpu::for_window_with(window, &DeviceWish::default())
    }

    /// [`Gpu::for_window`] with a wish list: the device gets the wished features the adapter offers.
    pub fn for_window_with(
        window: &gpui::Window,
        wish: &DeviceWish,
    ) -> Result<Gpu, Surface3dError> {
        let gpui = gpui_devices(window);
        if gpui.is_empty() {
            return Err(Surface3dError::NotGpuiDevice(
                "GPUI's window has no CAMetalLayer with a device yet".into(),
            ));
        }
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::METAL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::METAL));
        let ids: Vec<Option<DeviceId>> = adapters.iter().map(adapter_device).collect();
        let Some(at) = pick(&gpui, &ids) else {
            return Err(Surface3dError::NotGpuiDevice(format!(
                "GPUI draws on {:?}; wgpu's Metal adapters are {:?}",
                gpui.iter()
                    .map(|d| (&d.name, d.registry_id))
                    .collect::<Vec<_>>(),
                ids.iter()
                    .map(|d| d.as_ref().map(|d| (&d.name, d.registry_id)))
                    .collect::<Vec<_>>()
            )));
        };
        let Some(device_id) = ids[at].clone() else {
            return Err(Surface3dError::NotGpuiDevice(
                "the chosen adapter has no device".into(),
            ));
        };
        let adapter = adapters.into_iter().nth(at).ok_or_else(|| {
            Surface3dError::NotGpuiDevice("the chosen adapter went missing".into())
        })?;
        let (device, queue, caps, health) = open_device(&adapter, wish)?;
        Ok(Gpu {
            instance,
            adapter,
            device,
            queue,
            pipelines: Pipelines::default(),
            device_id,
            submit: std::sync::Mutex::new(()),
            caps,
            wish: *wish,
            health,
            successor: std::sync::Mutex::new(None),
            epoch: 0,
            serial: next_serial(),
        })
    }

    /// Wgpu on the machine's default Metal adapter, with no window: a device for an offscreen render in a gate or a
    /// receipt. A window's views use [`Gpu::for_window`], which picks GPUI's own device.
    pub fn headless() -> Result<Gpu, Surface3dError> {
        Gpu::headless_with(&DeviceWish::default())
    }

    /// [`Gpu::headless`] with a wish list: the signal filaments' gate asks for GPU timestamps.
    pub fn headless_with(wish: &DeviceWish) -> Result<Gpu, Surface3dError> {
        Gpu::headless_on(wish, wgpu::PowerPreference::HighPerformance)
    }

    /// [`Gpu::headless`] on the low-power adapter: work that needs no speed (pictures drawn once, off the main thread)
    /// never powers a dual-GPU Mac's discrete GPU up. One adapter: the same device as `headless`.
    pub fn headless_low_power() -> Result<Gpu, Surface3dError> {
        Gpu::headless_on(&DeviceWish::default(), wgpu::PowerPreference::LowPower)
    }

    fn headless_on(wish: &DeviceWish, power: wgpu::PowerPreference) -> Result<Gpu, Surface3dError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::METAL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: power,
            ..Default::default()
        }))
        .map_err(|e| Surface3dError::NotGpuiDevice(format!("no Metal adapter: {e}")))?;
        let device_id = adapter_device(&adapter).ok_or_else(|| {
            Surface3dError::NotGpuiDevice("the Metal adapter has no device".into())
        })?;
        let (device, queue, caps, health) = open_device(&adapter, wish)?;
        Ok(Gpu {
            instance,
            adapter,
            device,
            queue,
            pipelines: Pipelines::default(),
            device_id,
            submit: std::sync::Mutex::new(()),
            caps,
            wish: *wish,
            health,
            successor: std::sync::Mutex::new(None),
            epoch: 0,
            serial: next_serial(),
        })
    }

    /// A new device on the same adapter and wish, after this one was lost (any thread). The views' producers do this
    /// themselves: each rebuilds its scene on the new device.
    pub fn reopen(&self) -> Result<Gpu, Surface3dError> {
        let (device, queue, caps, health) = open_device(&self.adapter, &self.wish)?;
        Ok(Gpu {
            instance: self.instance.clone(),
            adapter: self.adapter.clone(),
            device,
            queue,
            pipelines: Pipelines::default(),
            device_id: self.device_id.clone(),
            submit: std::sync::Mutex::new(()),
            caps,
            wish: self.wish,
            health,
            successor: std::sync::Mutex::new(None),
            epoch: self.epoch + 1,
            serial: next_serial(),
        })
    }

    /// The device that takes this lost one's place, shared by every view that drew on this `Gpu`: the first producer to
    /// find the loss opens it ([`Gpu::reopen`]), the others get the same one (and its [`Gpu::pipeline`] cache). A
    /// replacement that is itself lost by then is replaced in turn by whoever asks.
    pub fn replacement(&self) -> Result<std::sync::Arc<Gpu>, Surface3dError> {
        let mut successor = self
            .successor
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(next) = successor.as_ref() {
            return Ok(next.clone());
        }
        let next = std::sync::Arc::new(self.reopen()?);
        *successor = Some(next.clone());
        Ok(next)
    }

    /// The render pipeline `name` for `format` on this device: compiled by `make` the first time it is asked for, then
    /// the same pipeline for every view (any thread; a second caller waits for the first compile rather than compiling
    /// again). `name` names one program and its layout: two programs never share a name.
    pub fn pipeline(
        &self,
        name: &'static str,
        format: wgpu::TextureFormat,
        make: impl FnOnce(&wgpu::Device, wgpu::TextureFormat) -> wgpu::RenderPipeline,
    ) -> wgpu::RenderPipeline {
        let mut cached = self
            .pipelines
            .cached
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((_, _, pipeline)) = cached.iter().find(|(n, f, _)| *n == name && *f == format) {
            return pipeline.clone();
        }
        let pipeline = make(&self.device, format);
        self.pipelines
            .compiled
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        cached.push((name, format, pipeline.clone()));
        pipeline
    }

    /// How many pipelines [`Gpu::pipeline`] has compiled on this device (one per program and format, however many views
    /// draw it).
    pub fn pipelines_compiled(&self) -> u64 {
        self.pipelines
            .compiled
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// This device's generation: 0 when first opened, one more for each replacement after a loss.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The process's one device on this window's GPUI MTLDevice ([`DeviceSlot::process`]): opened by the first caller
    /// with the process wish ([`DeviceSlot::process_wish`]), the same `Arc` for every later caller whose wish it
    /// covers, and after a loss the newest replacement. A wish it does not cover gets a private device (the old
    /// behavior, counted in [`DeviceSlot::private_opens`] and logged).
    pub fn shared_for_window(
        window: &gpui::Window,
        wish: &DeviceWish,
    ) -> Result<std::sync::Arc<Gpu>, Surface3dError> {
        let Some(first) = gpui_devices(window).first().cloned() else {
            return Err(Surface3dError::NotGpuiDevice(
                "GPUI's window has no CAMetalLayer with a device yet".into(),
            ));
        };
        DeviceSlot::process().share(first.registry_id, wish, |w| Gpu::for_window_with(window, w))
    }

    /// The newest device in this one's line: itself while it is not lost; after a loss its replacement (opened by
    /// whoever asks first, [`Gpu::replacement`]), followed until a device that is not lost. A consumer that is not a
    /// view (no producer polls for it) reads its device here each time it draws or submits.
    pub fn newest(self: &std::sync::Arc<Gpu>) -> Result<std::sync::Arc<Gpu>, Surface3dError> {
        let mut at = self.clone();
        while at.poll_lost() {
            at = at.replacement()?;
        }
        Ok(at)
    }

    /// Whether wgpu has reported this device lost.
    pub fn is_lost(&self) -> bool {
        self.health.lost.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// [`Gpu::is_lost`] after one poll of the device. wgpu reports a loss (and a `destroy`) only from its device
    /// maintenance, and sends a lost device's errors to no handler (a destroyed device can still hand out
    /// drawables), so a producer polls once each turn it draws.
    pub(crate) fn poll_lost(&self) -> bool {
        let _ = self.device.poll(wgpu::PollType::Poll);
        self.is_lost()
    }

    /// The usage of an attachment discarded at its pass's end (a depth buffer, a multisampled color resolved away):
    /// memoryless (`TRANSIENT_ATTACHMENT`, Apple's tile memory) where the adapter says that saves memory, a plain
    /// attachment elsewhere. Its pass must clear it on load and discard it on store.
    pub fn discarded_attachment(&self) -> wgpu::TextureUsages {
        if self.adapter.get_info().transient_saves_memory == Some(true) {
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TRANSIENT_ATTACHMENT
        } else {
            wgpu::TextureUsages::RENDER_ATTACHMENT
        }
    }

    /// Errors no error scope caught on this device (logged, not panicked on).
    pub fn errors(&self) -> u64 {
        self.health
            .errors
            .load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// The one wgpu device a process keeps per MTLDevice, shared by every surface3d view and every other consumer (the
/// WGPUI `ContextSlot` shape). Keyed by the MTLDevice's `registryID`; the entry follows device losses to the newest
/// replacement, so a caller after a loss gets the device every producer moved to. [`DeviceSlot::process`] is the
/// process's; a test makes its own.
#[derive(Default)]
pub struct DeviceSlot {
    devices: std::sync::Mutex<Vec<(u64, std::sync::Arc<Gpu>)>>,
    private: std::sync::atomic::AtomicU64,
}

impl DeviceSlot {
    /// An empty slot (a test's; the process's is [`DeviceSlot::process`]).
    pub const fn new() -> DeviceSlot {
        DeviceSlot {
            devices: std::sync::Mutex::new(Vec::new()),
            private: std::sync::atomic::AtomicU64::new(0),
        }
    }

    /// The process's slot.
    pub fn process() -> &'static DeviceSlot {
        static PROCESS: DeviceSlot = DeviceSlot::new();
        &PROCESS
    }

    /// What the slot opens a device with: the renderer's list ([`DeviceWish::renderer`]: f16, subgroups, timestamps,
    /// depth32-stencil8, the adapter's limits) and whatever the first caller asked beyond it. Features cannot be added
    /// to an open device, so the slot asks for the kit's whole list once rather than the first view's subset.
    pub fn process_wish(first: &DeviceWish) -> DeviceWish {
        DeviceWish::renderer().union(*first)
    }

    /// The device for `registry_id`: the slot's (its newest after a loss) when its wish covers `wish`, else a private
    /// one opened by `open` with `wish` alone (counted, logged, never kept). The first caller's `open` runs with
    /// [`DeviceSlot::process_wish`].
    pub fn share(
        &self,
        registry_id: u64,
        wish: &DeviceWish,
        open: impl FnOnce(&DeviceWish) -> Result<Gpu, Surface3dError>,
    ) -> Result<std::sync::Arc<Gpu>, Surface3dError> {
        let mut devices = self
            .devices
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((_, kept)) = devices.iter_mut().find(|(id, _)| *id == registry_id) {
            let newest = kept.newest()?;
            *kept = newest.clone();
            if covers(&newest.wish, wish) {
                return Ok(newest);
            }
            drop(devices);
            self.private
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            eprintln!(
                "surface3d: a wish outside the process device ({:?} beyond {:?}) gets a private device",
                wish.features - newest.wish.features,
                newest.wish.features
            );
            return open(wish).map(std::sync::Arc::new);
        }
        let gpu = std::sync::Arc::new(open(&DeviceSlot::process_wish(wish))?);
        devices.push((registry_id, gpu.clone()));
        Ok(gpu)
    }

    /// The slot's newest device for `registry_id` (none before the first [`DeviceSlot::share`]).
    pub fn current(&self, registry_id: u64) -> Option<Result<std::sync::Arc<Gpu>, Surface3dError>> {
        let mut devices = self
            .devices
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (_, kept) = devices.iter_mut().find(|(id, _)| *id == registry_id)?;
        Some(kept.newest().inspect(|newest| *kept = newest.clone()))
    }

    /// Devices handed out beside the slot's because their wish was not covered (a gate's count; the contract wants
    /// 0).
    pub fn private_opens(&self) -> u64 {
        self.private.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// Whether a device opened with `have` serves a caller that asks `want`: every feature, the adapter's limits if asked,
/// wgpu's experimental opt-in if asked. Compared on the asks: a feature the adapter lacks is dropped from both grants
/// alike ([`grant`]).
pub fn covers(have: &DeviceWish, want: &DeviceWish) -> bool {
    have.features.contains(want.features)
        && (have.adapter_limits || !want.adapter_limits)
        && (have.experimental.is_enabled() || !want.experimental.is_enabled())
}

/// A value made on one device and kept outside a view's scene (a texture imported from another queue, a model's
/// buffers, a non-view consumer's pipeline). Producers rebuild their scenes on a replacement
/// ([`super::Scene3d::rebuild`]); nothing rebuilds these, so their owner asks for them through [`EpochBound::get`] with
/// the device it is about to use, and the value is made again once per device it meets.
pub struct EpochBound<T> {
    serial: u64,
    epoch: u64,
    made: u64,
    value: T,
}

impl<T> EpochBound<T> {
    /// `make` run on `gpu`.
    pub fn new(gpu: &Gpu, make: impl FnOnce(&Gpu) -> T) -> EpochBound<T> {
        EpochBound {
            serial: gpu.serial,
            epoch: gpu.epoch,
            made: 1,
            value: make(gpu),
        }
    }

    /// The value for `gpu`: the kept one if it was made on `gpu`, else `make` run on `gpu` (once).
    pub fn get(&mut self, gpu: &Gpu, make: impl FnOnce(&Gpu) -> T) -> &T {
        if gpu.serial != self.serial {
            self.value = make(gpu);
            self.serial = gpu.serial;
            self.epoch = gpu.epoch;
            self.made += 1;
        }
        &self.value
    }

    /// The epoch of the device the value was made on.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// How many times the value has been made (1, and one more per device change).
    pub fn made(&self) -> u64 {
        self.made
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(ptr: usize, registry_id: u64) -> DeviceId {
        DeviceId {
            ptr,
            registry_id,
            name: "Apple M3".into(),
        }
    }

    #[test]
    fn the_adapter_is_the_one_gpui_draws_with() {
        // the same registryID wins, even through another pointer
        assert_eq!(
            pick(&[id(1, 7)], &[Some(id(3, 8)), Some(id(2, 7))]),
            Some(1)
        );
        // GPUI's layers disagree: no pick
        assert_eq!(pick(&[id(1, 7), id(2, 8)], &[Some(id(1, 7))]), None);
        // nothing drawn, or no adapter on that device: no pick
        assert_eq!(pick(&[], &[Some(id(1, 7))]), None);
        assert_eq!(pick(&[id(1, 7)], &[None, Some(id(9, 9))]), None);
    }

    #[test]
    fn a_wish_gets_what_the_adapter_offers_and_nothing_it_does_not() {
        use wgpu::Features as F;
        let adapter = wgpu::Limits {
            max_buffer_size: 1 << 34,
            ..wgpu::Limits::default()
        };
        // asked and offered: granted; asked and absent: dropped, no refusal
        let wish = DeviceWish {
            features: F::SHADER_F16 | F::PIPELINE_STATISTICS_QUERY,
            ..DeviceWish::default()
        };
        let (features, limits) = grant(&wish, F::SHADER_F16 | F::SUBGROUP, &adapter);
        assert_eq!(features, F::SHADER_F16);
        assert_eq!(
            limits,
            wgpu::Limits::default(),
            "WebGPU's defaults unless asked"
        );
        // the adapter's limits when asked
        let (_, limits) = grant(&DeviceWish::renderer(), F::empty(), &adapter);
        assert_eq!(limits.max_buffer_size, 1 << 34);
        // an empty wish is the old device: no feature, default limits
        let (features, limits) = grant(&DeviceWish::default(), F::all(), &adapter);
        assert!(features.is_empty());
        assert_eq!(limits, wgpu::Limits::default());
        // an experimental feature only with wgpu's opt-in
        let coop = DeviceWish {
            features: F::EXPERIMENTAL_COOPERATIVE_MATRIX | F::SHADER_F16,
            ..DeviceWish::default()
        };
        let offered = F::EXPERIMENTAL_COOPERATIVE_MATRIX | F::SHADER_F16;
        assert_eq!(grant(&coop, offered, &adapter).0, F::SHADER_F16);
        let opted = DeviceWish {
            // SAFETY: a test of the grant only; no device is opened.
            experimental: unsafe { wgpu::ExperimentalFeatures::enabled() },
            ..coop
        };
        assert_eq!(grant(&opted, offered, &adapter).0, offered);
    }

    #[test]
    fn views_sharing_a_device_ask_for_the_union() {
        use wgpu::Features as F;
        let a = DeviceWish {
            features: F::SHADER_F16,
            ..DeviceWish::default()
        };
        let b = DeviceWish {
            features: F::TIMESTAMP_QUERY,
            adapter_limits: true,
            ..DeviceWish::default()
        };
        let both = a.union(b);
        assert_eq!(both.features, F::SHADER_F16 | F::TIMESTAMP_QUERY);
        assert!(both.adapter_limits);
        assert!(!both.experimental.is_enabled());
        let caps = Caps {
            asked: both.features,
            features: F::SHADER_F16,
            limits: wgpu::Limits::default(),
        };
        assert!(caps.has(F::SHADER_F16));
        assert!(!caps.has(F::SHADER_F16 | F::TIMESTAMP_QUERY));
    }

    #[test]
    fn the_process_device_serves_every_wish_inside_the_renderer_list() {
        use wgpu::Features as F;
        let process = DeviceSlot::process_wish(&DeviceWish::default());
        // a default view, a timestamped one and the renderer itself are served by the process device
        assert!(covers(&process, &DeviceWish::default()));
        let timed = DeviceWish {
            features: F::TIMESTAMP_QUERY,
            ..DeviceWish::default()
        };
        assert!(covers(&process, &timed));
        assert!(covers(&process, &DeviceWish::renderer()));
        // a feature outside the list, or wgpu's experimental opt-in, is not
        let stats = DeviceWish {
            features: F::PIPELINE_STATISTICS_QUERY,
            ..DeviceWish::default()
        };
        assert!(!covers(&process, &stats));
        let opted = DeviceWish {
            // SAFETY: compared only; no device is opened.
            experimental: unsafe { wgpu::ExperimentalFeatures::enabled() },
            ..DeviceWish::default()
        };
        assert!(!covers(&process, &opted));
        // the first caller's extra ask joins the process wish, beside the renderer's list
        let first = DeviceSlot::process_wish(&stats);
        assert!(covers(&first, &stats) && covers(&first, &DeviceWish::renderer()));
        // a device opened without the adapter's limits does not serve a wish for them
        assert!(!covers(&DeviceWish::default(), &DeviceWish::renderer()));
    }

    #[test]
    fn only_an_integrated_gpu_maps_what_the_gpu_writes() {
        use wgpu::DeviceType as T;
        assert_eq!(
            unified(T::IntegratedGpu),
            wgpu::Features::MAPPABLE_PRIMARY_BUFFERS
        );
        for other in [T::DiscreteGpu, T::VirtualGpu, T::Cpu, T::Other] {
            assert_eq!(unified(other), wgpu::Features::empty(), "{other:?}");
        }
    }
}

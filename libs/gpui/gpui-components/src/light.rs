//! Light on one element, drawn by the GPU in GPUI's own frame: the painter for [`vulpine_gpui_looks::light`] on the
//! in-frame GPU painter every kit window links (a commit on the voidfab/gpui-fast fork).
//!
//! ```ignore
//! // in a canvas's paint, before the crisp marks:
//! light::paint(window, mark_bounds, Light::new(emitters, Bloom::CELL));
//! look::paint(&marks, origin, window, cx);
//! ```
//!
//! - **Selective.** A paint covers one element's bounds padded by its light's reach ([`Light::pad`]), at its place
//!   in the draw order: clipped by its ancestors (the rounded clip groups' corners kept), covered by what is painted
//!   after it. The crisp marks the element paints next sit on top, so text cores and cell edges stay GPUI's own.
//! - **Described, not read back.** The shader sums the marks' blurs in closed form ([`vulpine_gpui_looks::light`]), so no
//!   pass copies the frame and the window needs no renderer patch (no `vulpine-effect`, `framebuffer_only` stays on).
//! - **A trail only while moving.** A light with a [`Trail`] keeps its marks' history in a half-float texture at half
//!   the element's device resolution, written before the frame on the painter's prepare buffer and decayed by the
//!   element's own clock, so a fixed clock draws the same frames. A light without one holds nothing.
//! - **At rest at 0 frames.** The painter never asks for a frame; the element's own motion does, as before.
//!
//! One painter per window, registered at the first paint (its pipelines are compiled from [`MSL`] then, once per
//! window and color format). [`snapshot`] counts the process's paints, trail passes and errors; with
//! [`time_prepares`] on, [`take_prepare_gpu_ms`] reads the prepare buffers' GPU time (a frame's trails).

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;

use block2::RcBlock;
use gpui::{
    px, Bounds, GpuPainterHandle, GpuResetReason, Pixels, Result as GpuResult, Window, WindowId,
};
use gpui_apple::metal;
use gpui_apple::{MetalDrawContext, MetalPrepareContext, MetalSharedPainter};
use objc2::msg_send;
use objc2::runtime::AnyObject;

use vulpine_gpui_looks::light::{Light, Params, Trail, MSL};

/// The trail's texture format (the window's own may be 8-bit; a fading phosphor wants more steps).
const HELD_FORMAT: metal::MTLPixelFormat = metal::MTLPixelFormat::RGBA16Float;
/// Paints a held trail may go unused before its textures are freed.
const HELD_IDLE: u64 = 600;

/// The process's lights, from any thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Snapshot {
    /// Light paints drawn (each element, each frame it shows).
    pub paints: u64,
    /// Trail passes encoded (an element moving under a trail, once per new instant).
    pub trail_passes: u64,
    /// Painters registered (one per window that drew a light).
    pub painters: u64,
    /// Callback errors (logged; the element draws without its light that frame).
    pub errors: u64,
}

static PAINTS: AtomicU64 = AtomicU64::new(0);
static TRAIL_PASSES: AtomicU64 = AtomicU64::new(0);
static PAINTERS: AtomicU64 = AtomicU64::new(0);
static ERRORS: AtomicU64 = AtomicU64::new(0);

pub fn snapshot() -> Snapshot {
    Snapshot {
        paints: PAINTS.load(Relaxed),
        trail_passes: TRAIL_PASSES.load(Relaxed),
        painters: PAINTERS.load(Relaxed),
        errors: ERRORS.load(Relaxed),
    }
}

thread_local! {
    /// Each window's painter (GPUI draws on the main thread).
    static HANDLES: RefCell<HashMap<WindowId, GpuPainterHandle<Light>>> = RefCell::new(HashMap::new());
}

/// Paints `light` over the mark at `mark` (the element's own bounds; the light's emitters are px from its top-left):
/// the bounds padded by the light's reach. Call it in a paint closure, before the crisp marks. A dark light paints
/// nothing; an error is counted and logged, and the element shows without its light.
pub fn paint(window: &mut Window, mark: Bounds<Pixels>, light: Light) {
    if light.is_dark() {
        return;
    }
    let pad = light.pad();
    let light = light.offset(pad, pad);
    let bounds = mark.dilate(px(pad));
    let id = window.window_handle().window_id();
    let handle = HANDLES.with(|handles| handles.borrow().get(&id).cloned());
    let handle = match handle {
        Some(handle) => handle,
        None => match window
            .register_gpu_painter(gpui_apple::metal_shared_painter(Painter::default()))
        {
            Ok(handle) => {
                PAINTERS.fetch_add(1, Relaxed);
                HANDLES.with(|handles| handles.borrow_mut().insert(id, handle.clone()));
                handle
            }
            Err(error) => {
                ERRORS.fetch_add(1, Relaxed);
                eprintln!("native-kit: light: {error:#}");
                return;
            }
        },
    };
    if let Err(error) = window.paint_gpu(bounds, &handle, std::sync::Arc::new(light)) {
        ERRORS.fetch_add(1, Relaxed);
        eprintln!("native-kit: light: {error:#}");
    }
}

/// One element's held trail: two textures (one read, one written each step), what they cover and when.
struct Held {
    textures: [metal::Texture; 2],
    current: usize,
    size: [u32; 2],
    /// The element's clock at the last step; `None`: nothing held yet (the next step starts afresh).
    time: Option<f64>,
    used: u64,
}

#[derive(Default)]
struct Painter {
    library: Option<metal::Library>,
    glow: HashMap<(u64, u64), metal::RenderPipelineState>,
    trail: Option<metal::RenderPipelineState>,
    sampler: Option<metal::SamplerState>,
    blank: Option<metal::Texture>,
    held: HashMap<u64, Held>,
    tick: u64,
}

fn fail<T>(why: impl Into<String>) -> GpuResult<T> {
    Err(std::io::Error::other(why.into()).into())
}

impl Painter {
    fn library(&mut self, device: &metal::DeviceRef) -> GpuResult<metal::Library> {
        if let Some(library) = &self.library {
            return Ok(library.clone());
        }
        match device.new_library_with_source(MSL, &metal::CompileOptions::new()) {
            Ok(library) => {
                self.library = Some(library.clone());
                Ok(library)
            }
            Err(why) => fail(format!("light shader: {why}")),
        }
    }

    fn pipeline(
        &mut self,
        device: &metal::DeviceRef,
        vertex: &str,
        fragment: &str,
        format: metal::MTLPixelFormat,
        samples: u64,
        additive: bool,
    ) -> GpuResult<metal::RenderPipelineState> {
        let library = self.library(device)?;
        let function = |name: &str| match library.get_function(name, None) {
            Ok(function) => Ok(function),
            Err(why) => fail(format!("light shader {name}: {why}")),
        };
        let descriptor = metal::RenderPipelineDescriptor::new();
        descriptor.set_label(fragment);
        let (v, f) = (function(vertex)?, function(fragment)?);
        descriptor.set_vertex_function(Some(&v));
        descriptor.set_fragment_function(Some(&f));
        descriptor.set_raster_sample_count(samples);
        let Some(color) = descriptor.color_attachments().object_at(0) else {
            return fail("light: no color attachment");
        };
        color.set_pixel_format(format);
        if additive {
            // GPUI's premultiplied blending; the light's alpha is 0, so it adds.
            color.set_blending_enabled(true);
            color.set_rgb_blend_operation(metal::MTLBlendOperation::Add);
            color.set_alpha_blend_operation(metal::MTLBlendOperation::Add);
            color.set_source_rgb_blend_factor(metal::MTLBlendFactor::One);
            color.set_source_alpha_blend_factor(metal::MTLBlendFactor::One);
            color.set_destination_rgb_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
            color.set_destination_alpha_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
        }
        match device.new_render_pipeline_state(&descriptor) {
            Ok(state) => Ok(state),
            Err(why) => fail(format!("light pipeline {fragment}: {why}")),
        }
    }

    fn sampler(&mut self, device: &metal::DeviceRef) -> metal::SamplerState {
        self.sampler
            .get_or_insert_with(|| {
                let d = metal::SamplerDescriptor::new();
                d.set_min_filter(metal::MTLSamplerMinMagFilter::Linear);
                d.set_mag_filter(metal::MTLSamplerMinMagFilter::Linear);
                d.set_address_mode_s(metal::MTLSamplerAddressMode::ClampToEdge);
                d.set_address_mode_t(metal::MTLSamplerAddressMode::ClampToEdge);
                device.new_sampler(&d)
            })
            .clone()
    }

    fn texture(device: &metal::DeviceRef, size: [u32; 2]) -> metal::Texture {
        let d = metal::TextureDescriptor::new();
        d.set_texture_type(metal::MTLTextureType::D2);
        d.set_pixel_format(HELD_FORMAT);
        d.set_width(u64::from(size[0].max(1)));
        d.set_height(u64::from(size[1].max(1)));
        d.set_storage_mode(metal::MTLStorageMode::Private);
        d.set_usage(metal::MTLTextureUsage::RenderTarget | metal::MTLTextureUsage::ShaderRead);
        let texture = device.new_texture(&d);
        texture.set_label("native-kit light trail");
        texture
    }

    fn blank(&mut self, device: &metal::DeviceRef) -> metal::Texture {
        self.blank
            .get_or_insert_with(|| Self::texture(device, [1, 1]))
            .clone()
    }
}

/// `items` as a fragment shader's inline bytes at `index`: Metal refuses an empty buffer, so an empty slice sends one
/// zeroed entry (the shader's count says it holds nothing).
fn set_bytes<T: Copy + Default>(encoder: &metal::RenderCommandEncoderRef, index: u64, items: &[T]) {
    let zero = [T::default()];
    let items = if items.is_empty() { &zero[..] } else { items };
    encoder.set_fragment_bytes(
        index,
        std::mem::size_of_val(items) as u64,
        items.as_ptr().cast(),
    );
}

impl MetalSharedPainter for Painter {
    type Snapshot = Light;

    fn prepare(&mut self, context: &mut MetalPrepareContext<'_>, light: &Light) -> GpuResult<()> {
        self.tick += 1;
        let tick = self.tick;
        self.held.retain(|_, h| tick - h.used < HELD_IDLE);
        let Some(trail) = light.trail else {
            // At rest: drop the history, so a later move starts afresh.
            if let Some(held) = self.held.get_mut(&light.key) {
                held.time = None;
            }
            return Ok(());
        };
        let target = context.target;
        let (w, h) = (target.bounds.size.width.0, target.bounds.size.height.0);
        if w <= 0.0 || h <= 0.0 {
            return Ok(());
        }
        // Half the element's device resolution: the trail is blurred light.
        let size = [(w / 2.0).ceil() as u32, (h / 2.0).ceil() as u32];
        let device = context.device;
        let stale = self
            .held
            .get(&light.key)
            .is_none_or(|held| held.size != size);
        if stale {
            self.held.insert(
                light.key,
                Held {
                    textures: [Self::texture(device, size), Self::texture(device, size)],
                    current: 0,
                    size,
                    time: None,
                    used: tick,
                },
            );
        }
        let decay = match self.held.get(&light.key).and_then(|held| held.time) {
            Some(then) if light.time == then => {
                // The same instant drawn again (another element moved): nothing new to hold.
                if let Some(held) = self.held.get_mut(&light.key) {
                    held.used = tick;
                }
                return Ok(());
            }
            Some(then) if light.time > then && light.time - then <= Trail::GAP => {
                trail.decay(light.time - then)
            }
            _ => 0.0,
        };
        let state = match self.trail.clone() {
            Some(state) => state,
            None => {
                let state = self.pipeline(
                    device,
                    "light_trail_vertex",
                    "light_trail",
                    HELD_FORMAT,
                    1,
                    false,
                )?;
                self.trail = Some(state.clone());
                state
            }
        };
        let sampler = self.sampler(device);
        let Some(held) = self.held.get_mut(&light.key) else {
            return Ok(());
        };
        let (read, write) = (held.current, 1 - held.current);
        let pass = metal::RenderPassDescriptor::new();
        let Some(color) = pass.color_attachments().object_at(0) else {
            return fail("light trail: no color attachment");
        };
        color.set_texture(Some(&held.textures[write]));
        color.set_load_action(metal::MTLLoadAction::DontCare);
        color.set_store_action(metal::MTLStoreAction::Store);
        let encoder = context.command_buffer.new_render_command_encoder(pass);
        encoder.set_label("native-kit light trail");
        encoder.set_render_pipeline_state(&state);
        let scale = target.scale_factor;
        let params = Params::new(
            light,
            [0.0, 0.0],
            [w / scale, h / scale],
            scale,
            1.0,
            0,
            decay,
        );
        set_bytes(encoder, 0, std::slice::from_ref(&params));
        set_bytes(encoder, 1, &light.packed());
        encoder.set_fragment_texture(0, Some(&held.textures[read]));
        encoder.set_fragment_sampler_state(0, Some(&sampler));
        encoder.draw_primitives(metal::MTLPrimitiveType::Triangle, 0, 6);
        encoder.end_encoding();
        held.current = write;
        held.time = Some(light.time);
        held.used = tick;
        TRAIL_PASSES.fetch_add(1, Relaxed);
        time_prepare(context.command_buffer);
        Ok(())
    }

    fn paint(&mut self, context: &mut MetalDrawContext<'_>, light: &Light) -> GpuResult<()> {
        let target = context.target;
        let samples = u64::from(target.sample_count.max(1));
        let format = context.color_format;
        let key = (format as u64, samples);
        let state = match self.glow.get(&key) {
            Some(state) => state.clone(),
            None => {
                let state = self.pipeline(
                    context.device,
                    "light_vertex",
                    "light_glow",
                    format,
                    samples,
                    true,
                )?;
                self.glow.insert(key, state.clone());
                state
            }
        };
        let scale = target.scale_factor;
        let (w, h) = (target.bounds.size.width.0, target.bounds.size.height.0);
        let mut params = Params::new(
            light,
            [target.bounds.origin.x.0, target.bounds.origin.y.0],
            [w / scale, h / scale],
            scale,
            target.opacity,
            context.rounded_clips.len() as u32,
            1.0,
        );
        let held = light
            .trail
            .and_then(|_| self.held.get(&light.key))
            .filter(|held| held.time == Some(light.time))
            .map(|held| held.textures[held.current].clone());
        if held.is_none() {
            params.raster[2] = 0.0;
        }
        let texture = match held {
            Some(texture) => texture,
            None => self.blank(context.device),
        };
        let sampler = self.sampler(context.device);
        let encoder = context.encoder;
        encoder.set_render_pipeline_state(&state);
        set_bytes(encoder, 0, std::slice::from_ref(&params));
        set_bytes(encoder, 1, &light.packed());
        set_bytes(encoder, 2, context.rounded_clips);
        encoder.set_fragment_texture(0, Some(&texture));
        encoder.set_fragment_sampler_state(0, Some(&sampler));
        encoder.draw_primitives(metal::MTLPrimitiveType::Triangle, 0, 6);
        PAINTS.fetch_add(1, Relaxed);
        Ok(())
    }

    fn reset(&mut self, _: GpuResetReason) {
        *self = Painter::default();
    }
}

/// The frames' GPU times since the last call, ms: each frame's command buffer from its GPU start to its end
/// (gpui-fast-apple's `VULPINE_GPU_PAINT_TIMING`; empty without it). A light drawn in the frame is in it.
pub fn take_frame_gpu_ms() -> Vec<f64> {
    gpui_apple::gpu_painter::take_frame_gpu_ms()
}

static TIMING: AtomicBool = AtomicBool::new(false);
/// The frame whose prepare buffer was timed last (a frame's lights share one buffer, and Metal reuses a buffer's
/// address from frame to frame: the renderer's frame count tells them apart).
static TIMED: AtomicU64 = AtomicU64::new(u64::MAX);
static PREPARE_MS: Mutex<Vec<f64>> = Mutex::new(Vec::new());

/// Times the prepare buffers that carry trail passes from now on (measurement runs; off by default).
pub fn time_prepares(on: bool) {
    TIMING.store(on, Relaxed);
}

/// The prepare buffers' GPU times since the last call, ms (empty unless [`time_prepares`] is on).
pub fn take_prepare_gpu_ms() -> Vec<f64> {
    PREPARE_MS
        .lock()
        .map(|mut v| std::mem::take(&mut *v))
        .unwrap_or_default()
}

fn time_prepare(commands: &metal::CommandBufferRef) {
    if !TIMING.load(Relaxed) {
        return;
    }
    let frame = gpui_apple::gpu_painter::frames_encoded();
    if TIMED.swap(frame, Relaxed) == frame {
        return;
    }
    let block = RcBlock::new(|buffer: ptr::NonNull<AnyObject>| {
        // SAFETY: Metal hands a completion handler the command buffer that completed; both reads are its
        // CFTimeInterval properties (the fork's `gpu_painter::time_frame` reads the frame's the same way).
        let buffer = unsafe { buffer.as_ref() };
        let start: f64 = unsafe { msg_send![buffer, GPUStartTime] };
        let end: f64 = unsafe { msg_send![buffer, GPUEndTime] };
        if let Ok(mut times) = PREPARE_MS.lock() {
            times.push((end - start) * 1000.0);
        }
    });
    // SAFETY: both pointee types are opaque views of the same Objective-C block pointer ABI, as the fork's
    // `gpu_painter::time_frame` relies on.
    unsafe {
        commands.add_completed_handler(&*RcBlock::as_ptr(&block).cast());
    }
}

// The light drawn in a headless window: its pixels against the CPU twin, its clip, the crisp mark over it, and a trail
// that holds then lets go.
#[cfg(all(test, target_os = "macos"))]
#[path = "light_tests.rs"]
mod frame_tests;

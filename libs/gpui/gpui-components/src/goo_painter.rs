//! The goo's painter: [`super::MSL`] on the in-frame GPU painter every kit window links
//! (a commit on the voidfab/gpui-fast fork), one per window, as `crate::light`'s is.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use gpui::{
    Bounds, GpuPainterHandle, GpuResetReason, Pixels, Result as GpuResult, Window, WindowId,
};
use gpui_apple::metal;
use gpui_apple::{MetalDrawContext, MetalPrepareContext, MetalSharedPainter};

use super::{Goo, MSL};

/// The process's goo paints, from any thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Snapshot {
    /// Groups drawn (each group, each frame it shows).
    pub paints: u64,
    /// Painters registered (one per window that drew a goo).
    pub painters: u64,
    /// Callback errors (logged; the group draws nothing that frame).
    pub errors: u64,
}

static PAINTS: AtomicU64 = AtomicU64::new(0);
static PAINTERS: AtomicU64 = AtomicU64::new(0);
static ERRORS: AtomicU64 = AtomicU64::new(0);

pub fn snapshot() -> Snapshot {
    Snapshot {
        paints: PAINTS.load(Relaxed),
        painters: PAINTERS.load(Relaxed),
        errors: ERRORS.load(Relaxed),
    }
}

thread_local! {
    /// This thread's share of the counts.
    static HERE: Cell<Snapshot> = const {
        Cell::new(Snapshot {
            paints: 0,
            painters: 0,
            errors: 0,
        })
    };
}

/// The goo paints counted on this thread: a test's own window's, since each test drives its headless app (its draws and
/// its GPU frames) on its own thread, whatever the tests beside it paint. [`snapshot`] is the whole process's.
pub fn this_thread() -> Snapshot {
    HERE.with(Cell::get)
}

/// One more of a count, in the process's total and in this thread's.
fn count(total: &AtomicU64, mine: fn(&mut Snapshot) -> &mut u64) {
    total.fetch_add(1, Relaxed);
    HERE.with(|here| {
        let mut counts = here.get();
        *mine(&mut counts) += 1;
        here.set(counts);
    });
}

thread_local! {
    /// Each window's painter (GPUI draws on the main thread).
    static HANDLES: RefCell<HashMap<WindowId, GpuPainterHandle<Goo>>> = RefCell::new(HashMap::new());
}

/// Paints `goo` over `bounds` (the group's box; its pieces are px from its top left). Call it in a paint closure,
/// before the content that rides on it. An empty group paints nothing; an error is counted and logged, and the group
/// shows nothing that frame.
pub fn paint(window: &mut Window, bounds: Bounds<Pixels>, goo: &Goo) {
    if goo.is_empty() {
        return;
    }
    let id = window.window_handle().window_id();
    let handle = HANDLES.with(|handles| handles.borrow().get(&id).cloned());
    let handle = match handle {
        Some(handle) => handle,
        None => match window
            .register_gpu_painter(gpui_apple::metal_shared_painter(Painter::default()))
        {
            Ok(handle) => {
                count(&PAINTERS, |s| &mut s.painters);
                HANDLES.with(|handles| handles.borrow_mut().insert(id, handle.clone()));
                handle
            }
            Err(error) => {
                count(&ERRORS, |s| &mut s.errors);
                eprintln!("native-kit: goo: {error:#}");
                return;
            }
        },
    };
    if let Err(error) = window.paint_gpu(bounds, &handle, Arc::new(goo.clone())) {
        count(&ERRORS, |s| &mut s.errors);
        eprintln!("native-kit: goo: {error:#}");
    }
}

#[derive(Default)]
struct Painter {
    library: Option<metal::Library>,
    fill: HashMap<(u64, u64), metal::RenderPipelineState>,
}

fn fail<T>(why: impl Into<String>) -> GpuResult<T> {
    Err(std::io::Error::other(why.into()).into())
}

impl Painter {
    fn pipeline(
        &mut self,
        device: &metal::DeviceRef,
        format: metal::MTLPixelFormat,
        samples: u64,
    ) -> GpuResult<metal::RenderPipelineState> {
        let key = (format as u64, samples);
        if let Some(state) = self.fill.get(&key) {
            return Ok(state.clone());
        }
        let library = match &self.library {
            Some(library) => library.clone(),
            None => match device.new_library_with_source(MSL, &metal::CompileOptions::new()) {
                Ok(library) => {
                    self.library = Some(library.clone());
                    library
                }
                Err(why) => return fail(format!("goo shader: {why}")),
            },
        };
        let function = |name: &str| match library.get_function(name, None) {
            Ok(function) => Ok(function),
            Err(why) => fail(format!("goo shader {name}: {why}")),
        };
        let descriptor = metal::RenderPipelineDescriptor::new();
        descriptor.set_label("goo_fill");
        let (v, f) = (function("goo_vertex")?, function("goo_fill")?);
        descriptor.set_vertex_function(Some(&v));
        descriptor.set_fragment_function(Some(&f));
        descriptor.set_raster_sample_count(samples);
        let Some(color) = descriptor.color_attachments().object_at(0) else {
            return fail("goo: no color attachment");
        };
        color.set_pixel_format(format);
        // GPUI's premultiplied blending: the goo is drawn over what is under it.
        color.set_blending_enabled(true);
        color.set_rgb_blend_operation(metal::MTLBlendOperation::Add);
        color.set_alpha_blend_operation(metal::MTLBlendOperation::Add);
        color.set_source_rgb_blend_factor(metal::MTLBlendFactor::One);
        color.set_source_alpha_blend_factor(metal::MTLBlendFactor::One);
        color.set_destination_rgb_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
        color.set_destination_alpha_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
        match device.new_render_pipeline_state(&descriptor) {
            Ok(state) => {
                self.fill.insert(key, state.clone());
                Ok(state)
            }
            Err(why) => fail(format!("goo pipeline: {why}")),
        }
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
    type Snapshot = Goo;

    fn prepare(&mut self, _: &mut MetalPrepareContext<'_>, _: &Goo) -> GpuResult<()> {
        Ok(())
    }

    fn paint(&mut self, context: &mut MetalDrawContext<'_>, goo: &Goo) -> GpuResult<()> {
        let target = context.target;
        let samples = u64::from(target.sample_count.max(1));
        let state = self.pipeline(context.device, context.color_format, samples)?;
        let scale = target.scale_factor;
        let (w, h) = (target.bounds.size.width.0, target.bounds.size.height.0);
        let params = goo.params(
            [target.bounds.origin.x.0, target.bounds.origin.y.0],
            [w / scale, h / scale],
            scale,
            target.opacity,
            context.rounded_clips.len() as u32,
        );
        let encoder = context.encoder;
        encoder.set_render_pipeline_state(&state);
        set_bytes(encoder, 0, std::slice::from_ref(&params));
        set_bytes(encoder, 1, &goo.packed());
        set_bytes(encoder, 2, context.rounded_clips);
        encoder.draw_primitives(metal::MTLPrimitiveType::Triangle, 0, 6);
        count(&PAINTS, |s| &mut s.paints);
        Ok(())
    }

    fn reset(&mut self, _: GpuResetReason) {
        *self = Painter::default();
    }
}

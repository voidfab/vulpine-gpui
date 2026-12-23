//! A slab of clear glass, drawn by the GPU in GPUI's own frame: the painter for [`vulpine_gpui_looks::glass_quad`] on
//! the in-frame GPU painter every kit window links (a commit on the voidfab/gpui-fast fork).
//!
//! ```ignore
//! // in a canvas's paint, before what the card says:
//! let slab = GlassQuad { tilt, sweep, ..GlassQuad::flat((w, h), (x, y), 1.0, 9.0) };
//! if !glass::paint(window, &slab) {
//!     // no painter here: fill glass_slab's marks instead
//! }
//! ```
//!
//! One draw a slab, however it is turned or lit. The painter never asks for a frame: a slab at rest costs none, and a
//! sweep's host asks while [`vulpine_gpui_looks::glass_slab::LightSweep::needs_frame`]. One painter per window,
//! registered at the first paint (its pipeline compiled from [`MSL`] then, with fast math off so the GPU matches
//! [`vulpine_gpui_looks::glass_quad::GlassUniforms::pixel`]).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    point, px, Bounds, GpuPainterHandle, GpuResetReason, Result as GpuResult, Window, WindowId,
};
use gpui_apple::metal;
use gpui_apple::{MetalDrawContext, MetalSharedPainter};

use vulpine_gpui_looks::glass_quad::{GlassQuad, GlassUniforms, PackedGlint, MSL};

/// This thread's glass paints (GPUI draws a window on one thread).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlassCounts {
    /// Draws made: one a slab, each frame it shows.
    pub draws: u64,
    /// Painters registered (one per window that drew glass).
    pub painters: u64,
    /// Errors (logged; the slab is not drawn that frame).
    pub errors: u64,
}

thread_local! {
    static COUNTS: Cell<GlassCounts> = const { Cell::new(GlassCounts { draws: 0, painters: 0, errors: 0 }) };
    static HANDLES: RefCell<HashMap<WindowId, GpuPainterHandle<Pane>>> = RefCell::new(HashMap::new());
}

/// The glass paints counted on this thread.
pub fn counts() -> GlassCounts {
    COUNTS.with(Cell::get)
}

fn count(field: fn(&mut GlassCounts) -> &mut u64) {
    COUNTS.with(|c| {
        let mut counts = c.get();
        *field(&mut counts) += 1;
        c.set(counts);
    });
}

fn failed(why: impl std::fmt::Display) -> bool {
    count(|c| &mut c.errors);
    eprintln!("native-kit: glass: {why:#}");
    false
}

/// One slab as the painter draws it.
struct Pane {
    uniforms: GlassUniforms,
    glints: Vec<PackedGlint>,
}

/// Paints `slab` where its corners say (window px), at its place in the draw order. Call it in a paint closure. False:
/// nothing was drawn (the corners span nothing, or the window has no painter), and the caller may fill
/// `glass_slab`'s marks instead.
pub fn paint(window: &mut Window, slab: &GlassQuad) -> bool {
    let scale = window.scale_factor();
    let Some(uniforms) = slab.uniforms(scale) else {
        return false;
    };
    let id = window.window_handle().window_id();
    let known = HANDLES.with(|handles| handles.borrow().get(&id).cloned());
    let handle = match known {
        Some(handle) => handle,
        None => {
            let painter = gpui_apple::metal_shared_painter(Painter::default());
            match window.register_gpu_painter(painter) {
                Ok(handle) => {
                    count(|c| &mut c.painters);
                    HANDLES.with(|handles| handles.borrow_mut().insert(id, handle.clone()));
                    handle
                }
                Err(error) => return failed(error),
            }
        }
    };
    let (x0, y0, x1, y1) = slab.bounds(scale);
    let bounds = Bounds::from_corners(point(px(x0), px(y0)), point(px(x1), px(y1)));
    let pane = Pane {
        uniforms,
        glints: slab.glints(),
    };
    match window.paint_gpu(bounds, &handle, Arc::new(pane)) {
        Ok(()) => true,
        Err(error) => failed(error),
    }
}

#[derive(Default)]
struct Painter {
    library: Option<metal::Library>,
    pipelines: HashMap<(u64, u64), metal::RenderPipelineState>,
}

fn fail<T>(why: impl Into<String>) -> GpuResult<T> {
    count(|c| &mut c.errors);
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
        if let Some(state) = self.pipelines.get(&key) {
            return Ok(state.clone());
        }
        let library = match &self.library {
            Some(library) => library.clone(),
            None => {
                let options = metal::CompileOptions::new();
                // The twin's arithmetic is IEEE f32: keep the GPU's to it.
                options.set_fast_math_enabled(false);
                match device.new_library_with_source(MSL, &options) {
                    Ok(library) => {
                        self.library = Some(library.clone());
                        library
                    }
                    Err(why) => return fail(format!("glass shader: {why}")),
                }
            }
        };
        let function = |name: &str| match library.get_function(name, None) {
            Ok(function) => Ok(function),
            Err(why) => fail(format!("glass shader {name}: {why}")),
        };
        let descriptor = metal::RenderPipelineDescriptor::new();
        descriptor.set_label("glass_fragment");
        let (v, f) = (function("glass_vertex")?, function("glass_fragment")?);
        descriptor.set_vertex_function(Some(&v));
        descriptor.set_fragment_function(Some(&f));
        descriptor.set_raster_sample_count(samples);
        let Some(color) = descriptor.color_attachments().object_at(0) else {
            return fail("glass: no color attachment");
        };
        color.set_pixel_format(format);
        // GPUI's premultiplied "over".
        color.set_blending_enabled(true);
        color.set_rgb_blend_operation(metal::MTLBlendOperation::Add);
        color.set_alpha_blend_operation(metal::MTLBlendOperation::Add);
        color.set_source_rgb_blend_factor(metal::MTLBlendFactor::One);
        color.set_source_alpha_blend_factor(metal::MTLBlendFactor::One);
        color.set_destination_rgb_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
        color.set_destination_alpha_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
        match device.new_render_pipeline_state(&descriptor) {
            Ok(state) => {
                self.pipelines.insert(key, state.clone());
                Ok(state)
            }
            Err(why) => fail(format!("glass pipeline: {why}")),
        }
    }
}

/// `items` as a fragment shader's inline bytes at `index` (Metal takes up to 4 KB): Metal refuses an empty buffer, so
/// an empty slice sends one zeroed entry (the uniforms' count says it holds nothing).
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
    type Snapshot = Pane;

    fn paint(&mut self, context: &mut MetalDrawContext<'_>, pane: &Pane) -> GpuResult<()> {
        let target = context.target;
        let samples = u64::from(target.sample_count.max(1));
        let state = self.pipeline(context.device, context.color_format, samples)?;
        let params = pane.uniforms.placed(
            [target.bounds.origin.x.0, target.bounds.origin.y.0],
            target.opacity,
            pane.glints.len(),
            context.rounded_clips.len(),
        );
        let encoder = context.encoder;
        encoder.set_render_pipeline_state(&state);
        set_bytes(encoder, 0, std::slice::from_ref(&params));
        set_bytes(encoder, 1, &pane.glints);
        set_bytes(encoder, 2, context.rounded_clips);
        encoder.draw_primitives(metal::MTLPrimitiveType::Triangle, 0, 6);
        count(|c| &mut c.draws);
        Ok(())
    }

    fn reset(&mut self, _: GpuResetReason) {
        *self = Painter::default();
    }
}

// The slab in a headless window against its CPU twin: a card and a projected one, one draw each, the same twice, its
// ancestors' clips kept, and no frame asked.
#[cfg(all(test, target_os = "macos"))]
#[path = "glass_tests.rs"]
mod frame_tests;

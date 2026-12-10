//! The soft glow's Metal pass on the in-frame painter (apart from aura.rs, so the view and the dot screen build off
//! macOS): one quad over the strip the glow reaches, [`MSL`] compiled once per window
//! and color format.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;

use gpui::{
    px, Bounds, GpuPainterHandle, GpuResetReason, Pixels, Result as GpuResult, Window, WindowId,
};
use gpui_apple::metal;
use gpui_apple::{MetalDrawContext, MetalPrepareContext, MetalSharedPainter};
use vulpine_gpui_looks::aura::{Aura, MSL};

use super::{ERRORS, PAINTERS, PAINTS};

thread_local! {
    /// Each window's painter (GPUI draws on the main thread).
    static HANDLES: RefCell<HashMap<WindowId, GpuPainterHandle<Shot>>> = RefCell::new(HashMap::new());
}

/// What one paint draws: the look, and the strip's top inside its box (px).
#[derive(Clone, Debug)]
pub struct Shot {
    aura: Aura,
    top: f32,
}

/// Paints `aura` at the foot of `host` (the box it rises in; the look's own size should be the box's). A dark look
/// paints nothing; an error is counted and logged, and the box shows without its glow.
pub fn paint(window: &mut Window, host: Bounds<Pixels>, aura: Aura) {
    if aura.is_dark() {
        return;
    }
    let reach = aura.reach();
    if reach <= 0.0 {
        return;
    }
    let h = f32::from(host.size.height);
    let top = (h - reach).max(0.0);
    let mut bounds = host;
    bounds.origin.y += px(top);
    bounds.size.height = px(h - top);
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
                eprintln!("native-kit: aura: {error:#}");
                return;
            }
        },
    };
    if let Err(error) = window.paint_gpu(bounds, &handle, Arc::new(Shot { aura, top })) {
        ERRORS.fetch_add(1, Relaxed);
        eprintln!("native-kit: aura: {error:#}");
    }
}

#[derive(Default)]
struct Painter {
    library: Option<metal::Library>,
    states: HashMap<(u64, u64), metal::RenderPipelineState>,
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
        if let Some(state) = self.states.get(&(format as u64, samples)) {
            return Ok(state.clone());
        }
        let library = match &self.library {
            Some(library) => library.clone(),
            None => match device.new_library_with_source(MSL, &metal::CompileOptions::new()) {
                Ok(library) => {
                    self.library = Some(library.clone());
                    library
                }
                Err(why) => return fail(format!("aura shader: {why}")),
            },
        };
        let function = |name: &str| match library.get_function(name, None) {
            Ok(function) => Ok(function),
            Err(why) => fail(format!("aura shader {name}: {why}")),
        };
        let descriptor = metal::RenderPipelineDescriptor::new();
        descriptor.set_label("aura_glow");
        let (v, f) = (function("aura_vertex")?, function("aura_glow")?);
        descriptor.set_vertex_function(Some(&v));
        descriptor.set_fragment_function(Some(&f));
        descriptor.set_raster_sample_count(samples);
        let Some(color) = descriptor.color_attachments().object_at(0) else {
            return fail("aura: no color attachment");
        };
        color.set_pixel_format(format);
        // GPUI's premultiplied source-over
        color.set_blending_enabled(true);
        color.set_rgb_blend_operation(metal::MTLBlendOperation::Add);
        color.set_alpha_blend_operation(metal::MTLBlendOperation::Add);
        color.set_source_rgb_blend_factor(metal::MTLBlendFactor::One);
        color.set_source_alpha_blend_factor(metal::MTLBlendFactor::One);
        color.set_destination_rgb_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
        color.set_destination_alpha_blend_factor(metal::MTLBlendFactor::OneMinusSourceAlpha);
        match device.new_render_pipeline_state(&descriptor) {
            Ok(state) => {
                self.states.insert((format as u64, samples), state.clone());
                Ok(state)
            }
            Err(why) => fail(format!("aura pipeline: {why}")),
        }
    }
}

/// `items` as a fragment shader's inline bytes at `index`: Metal refuses an empty buffer, so an empty slice sends one
/// zeroed entry (the counts say it holds nothing).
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
    type Snapshot = Shot;

    fn prepare(&mut self, _: &mut MetalPrepareContext<'_>, _: &Shot) -> GpuResult<()> {
        Ok(())
    }

    fn paint(&mut self, context: &mut MetalDrawContext<'_>, shot: &Shot) -> GpuResult<()> {
        let target = context.target;
        let samples = u64::from(target.sample_count.max(1));
        let state = self.pipeline(context.device, context.color_format, samples)?;
        let params = shot.aura.placed(
            [target.bounds.origin.x.0, target.bounds.origin.y.0],
            shot.top,
            target.scale_factor,
            target.opacity,
            context.rounded_clips.len() as u32,
        );
        let encoder = context.encoder;
        encoder.set_render_pipeline_state(&state);
        set_bytes(encoder, 0, std::slice::from_ref(&params));
        set_bytes(encoder, 1, &shot.aura.lobes);
        set_bytes(encoder, 2, &shot.aura.band);
        set_bytes(encoder, 3, context.rounded_clips);
        encoder.draw_primitives(metal::MTLPrimitiveType::Triangle, 0, 6);
        PAINTS.fetch_add(1, Relaxed);
        Ok(())
    }

    fn reset(&mut self, _: GpuResetReason) {
        *self = Painter::default();
    }
}

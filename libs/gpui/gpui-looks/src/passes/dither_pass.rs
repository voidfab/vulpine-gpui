//! The dither look inside a surface3d view: any [`Scene3d`] drawn through ordered or blue-noise dithering into a small
//! palette, the way [`super::glyphs::GlyphPass`] draws one as terminal glyphs. The `effect` shades what GPUI draws and
//! cannot reach a native surface; this is the look inside one. The rules are [`crate::dither`]'s, run in WGSL; the
//! tests hold the GPU's pixels to those CPU twins.
//!
//! - **How.** With a [`Dither`] on, the scene draws into a texture of the drawable's size on the view's own device,
//!   then one full-screen pass draws the drawable as square cells: each cell's color (four taps, composited over
//!   the palette's ground) goes to OKLab, the cell's threshold (Bayer by the closed form, or the 64x64 blue-noise
//!   tile) picks between its two nearest palette entries ([`crate::dither::pick`]), and the cell is that color.
//!   With the look off the scene draws straight to the drawable and the textures are let go.
//! - **Text stays crisp.** The scene names its text runs' rectangles ([`DitherControl::set_text`], device pixels; the
//!   kit's `surface3d::labels::LabelPass::boxes` gives a label's); inside one, under [`Text::Crisp`], each pixel takes
//!   its nearest palette color at full resolution with no threshold, so letters keep their shapes (the rectangle grows
//!   by a cell, so no dithered cell beside it averages letters into stray dots).
//! - **At rest it draws nothing.** The pass answers what its scene answers; a change of look draws one frame.
//! - **Timed.** The pass is one profiled render pass named `dither` (the kit's `profile` feature times it).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::profile::{self, Profiled};
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::dither::{self, Dither, Text, BLUE_SIDE, MAX_COLORS};

/// The most text rectangles a frame keeps crisp.
pub const MAX_TEXT: usize = 8;

/// The uniform block's vec4s: two heads, the palette in OKLab, the palette as written, the text rectangles.
pub const UNIFORM_VEC4S: usize = 2 + MAX_COLORS * 2 + MAX_TEXT;

#[derive(Debug, Default)]
struct Shared {
    look: Mutex<Option<Dither>>,
    text: Mutex<Vec<[f32; 4]>>,
    passes: AtomicU64,
    plain: AtomicU64,
}

/// One view's dither look and its text rectangles, shared between the window (main thread) and the scene (the
/// producer thread).
#[derive(Clone, Debug, Default)]
pub struct DitherControl(Arc<Shared>);

/// What a [`DitherPass`] drew.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DitherCounts {
    /// Frames drawn through the pass (the look on).
    pub passes: u64,
    /// Frames the scene drew straight to the drawable (the look off).
    pub plain: u64,
}

impl DitherControl {
    pub fn new(look: Option<Dither>) -> DitherControl {
        let control = DitherControl::default();
        control.set(look);
        control
    }

    /// Sets the look (`None`: off); `true` when it changed, so the window asks the view for a frame.
    pub fn set(&self, look: Option<Dither>) -> bool {
        let mut held = self.0.look.lock().expect("dither look lock poisoned");
        if *held == look {
            return false;
        }
        *held = look;
        true
    }

    pub fn look(&self) -> Option<Dither> {
        *self.0.look.lock().expect("dither look lock poisoned")
    }

    /// The text runs' rectangles in the drawable's device pixels (x, y, width, height), at most [`MAX_TEXT`] (the
    /// rest are dithered). A scene sets them in its draw, before the pass reads them.
    pub fn set_text(&self, rects: impl IntoIterator<Item = [f32; 4]>) {
        let mut held = self.0.text.lock().expect("dither text lock poisoned");
        held.clear();
        held.extend(rects.into_iter().take(MAX_TEXT));
    }

    pub fn text(&self) -> Vec<[f32; 4]> {
        self.0
            .text
            .lock()
            .expect("dither text lock poisoned")
            .clone()
    }

    pub fn counts(&self) -> DitherCounts {
        DitherCounts {
            passes: self.0.passes.load(Relaxed),
            plain: self.0.plain.load(Relaxed),
        }
    }
}

/// The uniform block for `look` on a drawable of `size` pixels at `scale`, with `text` rectangles: head 0 (the
/// size, the cell, the pattern), head 1 (the palette's count, the rectangles' count, crisp text), the palette in
/// OKLab, the palette as written, the rectangles.
pub fn uniforms(
    look: &Dither,
    size: (u32, u32),
    scale: f32,
    text: &[[f32; 4]],
) -> [[f32; 4]; UNIFORM_VEC4S] {
    let mut u = [[0f32; 4]; UNIFORM_VEC4S];
    let colors = look.palette.colors();
    let count = colors.len().min(MAX_COLORS);
    let rects = text.len().min(MAX_TEXT);
    u[0] = [
        size.0 as f32,
        size.1 as f32,
        look.cell_px(scale),
        look.pattern.code() as f32,
    ];
    let crisp = if look.text == Text::Crisp { 1.0 } else { 0.0 };
    u[1] = [count as f32, rects as f32, crisp, 0.0];
    for (i, rgb) in colors.iter().take(count).enumerate() {
        let lab = dither::lab(*rgb);
        u[2 + i] = [lab.l, lab.a, lab.b, 1.0];
        u[2 + MAX_COLORS + i] = [rgb[0], rgb[1], rgb[2], 1.0];
    }
    for (i, r) in text.iter().take(rects).enumerate() {
        u[2 + 2 * MAX_COLORS + i] = *r;
    }
    u
}

const SHADER: &str = crate::wgsl::DITHER;

struct Gpus {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    sampler: wgpu::Sampler,
    noise: wgpu::TextureView,
}

fn resources(gpu: &Gpu, format: wgpu::TextureFormat) -> Gpus {
    let device = &gpu.device;
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("dither"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("dither"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_dither"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });
    let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("dither uniforms"),
        size: (UNIFORM_VEC4S * 16) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("dither source"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    Gpus {
        pipeline,
        uniforms,
        sampler,
        noise: noise_texture(gpu),
    }
}

/// The blue-noise tile as an R32Float texture of thresholds (16 KiB, read by `textureLoad`); the palette pass's too.
pub(super) fn noise_texture(gpu: &Gpu) -> wgpu::TextureView {
    let side = BLUE_SIDE as u32;
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("dither blue noise"),
        size: wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let bytes: Vec<u8> = dither::blue_noise_thresholds()
        .iter()
        .flat_map(|t| t.to_le_bytes())
        .collect();
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(side * 4),
            rows_per_image: Some(side),
        },
        wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// The texture the scene draws into under the look, and its bind group.
struct Source {
    size: (u32, u32),
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

/// A scene drawn dithered while its [`DitherControl`] has a look, and as itself while it has none.
pub struct DitherPass<S> {
    inner: S,
    control: DitherControl,
    format: wgpu::TextureFormat,
    gpus: Gpus,
    source: Option<Source>,
}

impl<S: Scene3d> DitherPass<S> {
    /// Wraps `inner` (built on `gpu` for `format`, as any scene); `control` is the window's handle on its look.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        inner: S,
        control: DitherControl,
    ) -> DitherPass<S> {
        DitherPass {
            inner,
            control,
            format,
            gpus: resources(gpu, format),
            source: None,
        }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    pub fn control(&self) -> &DitherControl {
        &self.control
    }

    fn source(
        &mut self,
        device: &wgpu::Device,
        size: (u32, u32),
    ) -> (wgpu::TextureView, wgpu::BindGroup) {
        if self.source.as_ref().is_none_or(|s| s.size != size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("dither source"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("dither"),
                layout: &self.gpus.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.gpus.uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.gpus.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&self.gpus.noise),
                    },
                ],
            });
            self.source = Some(Source { size, view, bind });
        }
        let s = self.source.as_ref().expect("made above");
        (s.view.clone(), s.bind.clone())
    }
}

impl<S: Scene3d> Scene3d for DitherPass<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let Some(look) = self.control.look() else {
            self.source = None;
            self.control.0.plain.fetch_add(1, Relaxed);
            return self.inner.draw(f);
        };
        let device = f.gpu.device.clone();
        let (view, bind) = self.source(&device, f.size);
        let wake = profile::group(f.encoder, "scene", |encoder| {
            let mut inner = Frame {
                gpu: f.gpu,
                encoder,
                target: &view,
                format: f.format,
                size: f.size,
                scale: f.scale,
                now: f.now,
            };
            self.inner.draw(&mut inner)
        });
        let block = uniforms(&look, f.size, f.scale, &self.control.text());
        let bytes: Vec<u8> = block
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        f.gpu.queue.write_buffer(&self.gpus.uniforms, 0, &bytes);
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("dither"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.gpus.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.control.0.passes.fetch_add(1, Relaxed);
        wake
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        if !self.inner.rebuild(gpu, format) {
            return false;
        }
        self.format = format;
        self.gpus = resources(gpu, format);
        self.source = None;
        true
    }
}

#[cfg(test)]
#[path = "dither_pass_tests.rs"]
mod tests;

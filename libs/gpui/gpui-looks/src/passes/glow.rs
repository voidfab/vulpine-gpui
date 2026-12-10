//! The glow resolve over an additive scene: the wrapped scene sums its strands One/One into a half-float accumulate
//! target ([`ACCUM_FORMAT`]), and one full-screen triangle resolves the sums onto the drawable as its [`GlowControl`]
//! says: the hue-preserving [`Resolve::Glow`] (the default; [`crate::glow`], after gpui-maps' arc glow, MIT), so a
//! dense bundle brightens in its own hue instead of washing white, or [`Resolve::Clip`] (each channel cut at 1, what an
//! 8-bit target holds after the same sum: the look before the change).
//!
//! - [`Strands`] is the many-line look it is judged on: bundles of soft strands down a wave, one instance each.
//! - **At rest it draws nothing**: the resolve runs only when the wrapped scene draws, and answers its wake.
//! - **Cost**: one `Rgba16Float` target the drawable's size (8 bytes a pixel) and one full-screen draw, profiled as
//!   `glow resolve`.

use std::sync::{Arc, Mutex};

use super::profile::{self, Profiled};
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::glow::Resolve;

/// What the wrapped scene sums into: premultiplied light and coverage in half floats (8 bits would round a faint
/// strand's share away and cut the sum at 1).
pub const ACCUM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// One-plus-one on every channel: how a strand adds into the accumulate target.
pub const ADDITIVE: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

/// The resolve's handle, shared between the window (main thread) and the scene (the producer thread).
#[derive(Clone, Debug, Default)]
pub struct GlowControl(Arc<Mutex<Resolve>>);

impl GlowControl {
    pub fn new(resolve: Resolve) -> GlowControl {
        GlowControl(Arc::new(Mutex::new(resolve)))
    }

    pub fn resolve(&self) -> Resolve {
        *self.0.lock().expect("glow lock poisoned")
    }

    /// Sets the resolve; `true` when it changed, so the window asks the view for a frame.
    pub fn set(&self, resolve: Resolve) -> bool {
        let mut held = self.0.lock().expect("glow lock poisoned");
        let changed = *held != resolve;
        *held = resolve;
        changed
    }
}

fn full_pipeline(gpu: &Gpu, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let device = &gpu.device;
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("glow"),
        source: wgpu::ShaderSource::Wgsl(crate::wgsl::GLOW.into()),
    });
    device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("glow resolve"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_resolve"),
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
    })
}

struct Target {
    size: (u32, u32),
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

/// An additive scene's sums resolved onto the drawable, as its [`GlowControl`] says.
pub struct GlowPass<S> {
    inner: S,
    control: GlowControl,
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    target: Option<Target>,
}

impl<S: Scene3d> GlowPass<S> {
    /// Wraps `inner` (built on `gpu` for [`ACCUM_FORMAT`], blending [`ADDITIVE`]); the resolve draws into `format`.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        inner: S,
        control: GlowControl,
    ) -> GlowPass<S> {
        GlowPass {
            inner,
            control,
            pipeline: full_pipeline(gpu, format),
            uniforms: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("glow uniforms"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            target: None,
        }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    pub fn control(&self) -> &GlowControl {
        &self.control
    }

    fn target(&mut self, device: &wgpu::Device, size: (u32, u32)) -> &Target {
        if self.target.as_ref().is_none_or(|t| t.size != size) {
            let view = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("glow accumulate"),
                    size: wgpu::Extent3d {
                        width: size.0.max(1),
                        height: size.1.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: ACCUM_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default());
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("glow"),
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                ],
            });
            self.target = Some(Target { size, view, bind });
        }
        self.target.as_ref().expect("made above")
    }
}

impl<S: Scene3d> Scene3d for GlowPass<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let device = f.gpu.device.clone();
        self.target(&device, f.size);
        let t = self.target.as_ref().expect("made above");
        let wake = profile::group(f.encoder, "scene", |encoder| {
            let mut inner = Frame {
                gpu: f.gpu,
                encoder,
                target: &t.view,
                format: ACCUM_FORMAT,
                size: f.size,
                scale: f.scale,
                now: f.now,
            };
            self.inner.draw(&mut inner)
        });
        let block = self.control.resolve().uniforms();
        let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
        f.gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
        let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("glow resolve"),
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
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &t.bind, &[]);
        pass.draw(0..3, 0..1);
        wake
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        if !self.inner.rebuild(gpu, ACCUM_FORMAT) {
            return false;
        }
        self.pipeline = full_pipeline(gpu, format);
        self.target = None;
        true
    }

    fn deadline(&self) -> Option<std::time::Duration> {
        self.inner.deadline()
    }
}

/// One bundle of [`Strands`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bundle {
    pub count: u32,
    /// The strands' colour (linear, 0..1 a channel).
    pub color: [f32; 3],
    /// Each strand's light at its core.
    pub light: f32,
    /// The centre line, 0 the top of the drawable, 1 its bottom.
    pub center: f32,
    /// The wave's height, of the drawable's.
    pub height: f32,
    /// How far the strands' phases spread, in turns (0: every strand on one line).
    pub spread: f32,
    /// Waves across the drawable.
    pub waves: f32,
    /// The ribbon's half-width in points (three sigmas of its Gaussian).
    pub half_width_pt: f32,
    pub seed: u32,
}

impl Bundle {
    /// `count` strands of `color` across the middle, a wave and a half, 3 pt ribbons.
    pub const fn new(count: u32, color: [f32; 3]) -> Bundle {
        Bundle {
            count,
            color,
            light: 0.3,
            center: 0.5,
            height: 0.22,
            spread: 0.12,
            waves: 1.5,
            half_width_pt: 3.0,
            seed: 0,
        }
    }
}

/// The many-line look the stills and the cost run draw: a bundle of the signal filaments' red (120 strands) over a
/// signal-blue one (90) that crosses it, and a few acid-green strands (40) between them.
pub const MANY: [Bundle; 3] = [
    Bundle {
        center: 0.42,
        height: 0.2,
        spread: 0.16,
        seed: 11,
        ..Bundle::new(120, [1.0, 0.16, 0.20])
    },
    Bundle {
        center: 0.58,
        height: 0.24,
        spread: 0.2,
        waves: 1.1,
        seed: 29,
        ..Bundle::new(90, [0.10, 0.24, 1.0])
    },
    Bundle {
        center: 0.5,
        height: 0.3,
        spread: 0.5,
        waves: 2.0,
        light: 0.22,
        half_width_pt: 2.0,
        seed: 47,
        ..Bundle::new(40, [0.22, 1.0, 0.53])
    },
];

/// Bundles of soft strands summed One/One (the many-line look): draw it inside a [`GlowPass`]. A still: it answers
/// [`Wake::Idle`].
pub struct Strands {
    pipeline: wgpu::RenderPipeline,
    bundles: Vec<(Bundle, wgpu::Buffer, wgpu::BindGroup)>,
}

const SEGMENTS: u32 = 96;

impl Strands {
    /// The bundles, built on `gpu` for `format` (the pass's [`ACCUM_FORMAT`]).
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, bundles: &[Bundle]) -> Strands {
        let device = &gpu.device;
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glow strands"),
            source: wgpu::ShaderSource::Wgsl(crate::wgsl::GLOW_STRANDS.into()),
        });
        let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("glow strands"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_strand"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_strand"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(ADDITIVE),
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
        let bundles = bundles
            .iter()
            .map(|b| {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("glow bundle"),
                    size: 48,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("glow bundle"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                });
                (*b, buffer, bind)
            })
            .collect();
        Strands { pipeline, bundles }
    }
}

impl Scene3d for Strands {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        for (b, buffer, _) in &self.bundles {
            let block = [
                b.color[0],
                b.color[1],
                b.color[2],
                b.light,
                b.center,
                b.height,
                b.spread,
                b.waves,
                f.size.0 as f32,
                f.size.1 as f32,
                b.half_width_pt * f.scale,
                b.seed as f32,
            ];
            let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
            f.gpu.queue.write_buffer(buffer, 0, &bytes);
        }
        let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("glow strands"),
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
        pass.set_pipeline(&self.pipeline);
        for (b, _, bind) in &self.bundles {
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..SEGMENTS * 6, 0..b.count);
        }
        Wake::Idle
    }
}

#[cfg(test)]
#[path = "glow_tests.rs"]
mod tests;

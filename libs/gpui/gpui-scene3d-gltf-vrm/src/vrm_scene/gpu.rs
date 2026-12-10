//! The two GPU helpers the VRM scene adds around omuzaki's renderer (`common/kit.rs`):
//!
//! - [`Blit`]: the renderer's target (RGBA8 holding sRGB bytes) copied into the drawable (`Bgra8Unorm`, bytes stored as
//!   written), one full-screen triangle, so the bytes land unchanged. The layer stays 8-bit sRGB: no wide gamut here,
//!   as for the other surface3d scenes.
//! - [`Bracket`]: the frame's GPU time measured from outside the renderer, the way (a timed pass submitted before the
//!   renderer's own command buffers and one after them, on the kit's [`GpuTimer`]). omuzaki times its own passes only
//!   with timestamps inside encoders, which Apple's Metal adapter does not offer.

use vulpine_gpui_surface::gpu_timer::{GpuTimer, Stamp};
use vulpine_gpui_surface::{wgpu, Frame, Gpu};

const BLIT_WGSL: &str = r"
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
struct V { @builtin(position) pos: vec4f, @location(0) uv: vec2f };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: V;
    o.pos = vec4f(uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
    o.uv = uv;
    return o;
}
@fragment fn fs(v: V) -> @location(0) vec4f { return textureSample(src, samp, v.uv); }
";

/// The renderer's picture into the drawable.
pub(super) struct Blit {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    /// The bind group of the last source, made again when the target is (a resize).
    group: Option<(wgpu::Texture, wgpu::BindGroup)>,
}

impl Blit {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Blit {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vrm blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vrm blit"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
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
        Blit {
            pipeline,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("vrm blit"),
                ..Default::default()
            }),
            group: None,
        }
    }

    /// Draws `src` over the whole of `frame.target`.
    pub(super) fn draw(&mut self, frame: &mut Frame<'_>, src: &wgpu::Texture) {
        if self.group.as_ref().is_none_or(|(t, _)| t != src) {
            let view = src.create_view(&wgpu::TextureViewDescriptor::default());
            let group = frame
                .gpu
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("vrm blit"),
                    layout: &self.pipeline.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                });
            self.group = Some((src.clone(), group));
        }
        let Some((_, group)) = &self.group else {
            return;
        };
        let mut pass = frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vrm blit"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// The frame's GPU time from outside the renderer: the span from a pass submitted before its command buffers to one
/// submitted after them. The stamps are read back a frame or more later.
pub(super) struct Bracket {
    timer: Option<GpuTimer>,
    view: wgpu::TextureView,
}

impl Bracket {
    pub(super) fn new(gpu: &Gpu) -> Bracket {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vrm bracket"),
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: vulpine_gpui_surface::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        Bracket {
            timer: GpuTimer::new(gpu),
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
        }
    }

    fn pass(&self, encoder: &mut wgpu::CommandEncoder, begin: Option<u32>, end: Option<u32>) {
        let Some(timer) = &self.timer else { return };
        let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vrm bracket"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
                query_set: timer.query_set(),
                beginning_of_pass_write_index: begin,
                end_of_pass_write_index: end,
            }),
            occlusion_query_set: None,
            multiview_mask: None,
        });
    }

    /// Before the renderer's frame (under the submit lock): hands earlier frames' spans (ms) to `read`, then submits
    /// this frame's start.
    pub(super) fn before(&mut self, gpu: &Gpu, mut read: impl FnMut(f32)) -> Option<Stamp> {
        let timer = self.timer.as_mut()?;
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("vrm bracket before"),
            });
        for (_, ms) in timer.collect(&gpu.device, &mut encoder) {
            read(ms);
        }
        let stamp = timer.begin(1);
        if let Some(s) = stamp {
            self.pass(&mut encoder, Some(s.begin(0)), None);
        }
        gpu.queue.submit([encoder.finish()]);
        stamp
    }

    /// After the renderer's frame (under the submit lock): submits the span's end.
    pub(super) fn after(&mut self, gpu: &Gpu, stamp: Option<Stamp>) {
        let Some(s) = stamp else { return };
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("vrm bracket after"),
            });
        self.pass(&mut encoder, None, Some(s.end(0)));
        gpu.queue.submit([encoder.finish()]);
        if let Some(timer) = self.timer.as_mut() {
            timer.finish(s, 0);
        }
    }
}

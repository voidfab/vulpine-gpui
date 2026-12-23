//! The panel's texture on the scene's own device ([`super::PanelTexture::on_device`]): an sRGB texture with its mip
//! chain that the panel holds itself and hands three-rs as an external texture, so a changed rectangle of the page is
//! written alone (`write_texture` with an origin and an extent) and only the mips under it are rebuilt. three-rs's own
//! upload writes the whole image and every mip on any change; a dragged dial changes a few hundred thousand texels of
//! a 1920x1200 page.
//!
//! The mips are a 2x box filter (one bilinear sample at the center of each 2x2 block of the level above), the filter
//! three-rs's generator uses, drawn level by level with a scissor round the changed rectangle ([`MARGIN`] texels
//! wider: a level of odd size samples its parent a little off the 2x2 grid, up to a texel at its far edge).

use std::borrow::Cow;

use vulpine_gpui_surface::surface3d::wgpu;

use super::{PanelFrame, PanelRect};

/// The format: RGBA, sRGB-encoded, as the panel's window draws it.
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

const SHADER: &str = r"
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) index: u32) -> Out {
    var corners = array(vec2<f32>(-1.0, -1.0), vec2<f32>(-1.0, 3.0), vec2<f32>(3.0, -1.0));
    let p = corners[index];
    var out: Out;
    out.position = vec4<f32>(p, 0.0, 1.0);
    out.uv = p * vec2<f32>(0.5, -0.5) + vec2<f32>(0.5);
    return out;
}

@group(0) @binding(0) var above_sampler: sampler;
@group(0) @binding(1) var above: texture_2d<f32>;

@fragment
fn fs(input: Out) -> @location(0) vec4<f32> {
    return textureSampleLevel(above, above_sampler, input.uv, 0.0);
}
";

/// Texels past the changed rectangle each level rebuilds.
pub const MARGIN: u32 = 2;

/// How many levels a `width` x `height` texture's full chain has.
pub fn levels(width: u32, height: u32) -> u32 {
    32 - width.max(height).max(1).leading_zeros()
}

/// The panel's texture on the device, with what rebuilds its mips.
pub struct DeviceSide {
    texture: wgpu::Texture,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    /// Level `i + 1`'s target view and the bind group that samples level `i`.
    steps: Vec<(wgpu::TextureView, wgpu::BindGroup)>,
    size: (u32, u32),
}

impl DeviceSide {
    /// A clear texture of `size` texels on `device`, its whole mip chain made.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, size: (u32, u32)) -> DeviceSide {
        let (w, h) = (size.0.max(1), size.1.max(1));
        let count = levels(w, h);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vulpine panel texture"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vulpine panel mips"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(SHADER)),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vulpine panel mips"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vulpine panel mips"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vulpine panel mips"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vulpine panel mips"),
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let level = |i: u32| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: i,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let steps = (1..count)
            .map(|i| {
                let above = level(i - 1);
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("vulpine panel mips"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Sampler(&sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&above),
                        },
                    ],
                });
                (level(i), group)
            })
            .collect();
        DeviceSide {
            texture,
            device: device.clone(),
            queue: queue.clone(),
            pipeline,
            steps,
            size: (w, h),
        }
    }

    /// The texture (three-rs samples it as an external texture).
    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    /// Writes `rects` of `frame` (rows top first) into level 0, flipped so the window's top is `v = 1`, and rebuilds
    /// the mips under them. Says how many bytes went to the device.
    pub fn write(&self, frame: &PanelFrame, rects: &[PanelRect]) -> u64 {
        let (w, h) = self.size;
        let row = w as usize * 4;
        let mut bytes = 0u64;
        let mut placed = Vec::with_capacity(rects.len());
        for r in rects {
            // clipped to the frame; an empty one writes nothing
            let x0 = r.x.min(w);
            let y0 = r.y.min(h);
            let x1 = r.x.saturating_add(r.width).min(w);
            let y1 = r.y.saturating_add(r.height).min(h);
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let (rw, rh) = (x1 - x0, y1 - y0);
            let span = rw as usize * 4;
            let mut rows = Vec::with_capacity(span * rh as usize);
            for y in (y0..y1).rev() {
                let start = y as usize * row + x0 as usize * 4;
                rows.extend_from_slice(&frame.rgba[start..start + span]);
            }
            // the texture's rows run bottom first: the rectangle's top row lands at h - y1
            let ty = h - y1;
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: x0, y: ty, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &rows,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(rw * 4),
                    rows_per_image: Some(rh),
                },
                wgpu::Extent3d {
                    width: rw,
                    height: rh,
                    depth_or_array_layers: 1,
                },
            );
            bytes += rows.len() as u64;
            placed.push((x0, ty, rw, rh));
        }
        if !placed.is_empty() {
            self.mips(&placed);
        }
        bytes
    }

    /// Rebuilds each level under the placed rectangles (texture texels, rows bottom first), a level at a time.
    fn mips(&self, placed: &[(u32, u32, u32, u32)]) {
        let (w, h) = self.size;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("vulpine panel mips"),
            });
        for (i, (target, group)) in self.steps.iter().enumerate() {
            let level = i as u32 + 1;
            let (lw, lh) = ((w >> level).max(1), (h >> level).max(1));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vulpine panel mips"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, group, &[]);
            for &(x, y, rw, rh) in placed {
                // the level's texels under the rectangle, MARGIN wider each side
                let x0 = (x >> level).saturating_sub(MARGIN);
                let y0 = (y >> level).saturating_sub(MARGIN);
                let x1 = (((x + rw) >> level) + 1 + MARGIN).min(lw);
                let y1 = (((y + rh) >> level) + 1 + MARGIN).min(lh);
                if x1 > x0 && y1 > y0 {
                    pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
                    pass.draw(0..3, 0..1);
                }
            }
        }
        self.queue.submit(Some(encoder.finish()));
    }
}

//! A style on wgpu (feature `wgpu`): one full-target triangle, the uniform block, the noise field. The host owns the
//! device, the encoder and the target (a GPUI surface3d view, an offscreen texture); this draws one style into it.

use wgpu::util::DeviceExt;

pub use crate::burst_pass::BurstPass;
pub use crate::ring_pass::RingPass;

use crate::shutter::{ShutterUniforms, SHUTTER_FLOATS, SHUTTER_WGSL};
use crate::wave::{self, Wave};
use crate::{noise_field, OrbStyle, Uniforms, FIELD, UNIFORM_FLOATS};

/// One row of the wave texture, written whole.
fn write_wave(queue: &wgpu::Queue, texture: &wgpu::Texture, row: &[f32; wave::TEXELS]) {
    // little-endian floats on the stack: no allocation, and no dependency (a bytemuck edge would change every consumer's lock)
    let mut bytes = [0u8; wave::TEXELS * 4];
    for (chunk, v) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(row) {
        *chunk = v.to_le_bytes();
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(wave::TEXELS as u32 * 4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: wave::TEXELS as u32,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
}

mod petals;

/// One style's pipeline and the resources every style shares (the uniform buffer, the field and its sampler).
#[derive(Debug)]
pub struct StyleRenderer {
    style: &'static OrbStyle,
    format: wgpu::TextureFormat,
    /// Drawn under what the target holds (a backdrop behind the face) rather than over a cleared target.
    under: bool,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    /// The 1-row float texture of the voice's real samples (`crate::wave`), read by the Scope look.
    wave: wgpu::Texture,
    /// The wave the texture holds now (`None`: the row of zeros), so an unchanged frame writes nothing.
    wave_held: std::cell::Cell<Option<Wave>>,
    petals: Option<Box<petals::Petals>>,
}

fn bind_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("orb-styles"),
        entries: &[
            entry(
                0,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ),
            entry(
                1,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
            entry(
                2,
                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            ),
            // The wave, loaded by texel (never sampled), so it needs no filtering.
            entry(
                3,
                wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
        ],
    })
}

/// "Destination over": what the target holds stays in front, the style fills only what it leaves clear (premultiplied,
/// as every style writes).
const UNDER: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
    dst_factor: wgpu::BlendFactor::One,
    operation: wgpu::BlendOperation::Add,
};

fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    style: &OrbStyle,
    under: bool,
    feedback: bool,
) -> wgpu::RenderPipeline {
    let blend = under.then_some(wgpu::BlendState {
        color: UNDER,
        alpha: UNDER,
    });
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(style.id),
        source: wgpu::ShaderSource::Wgsl(style.wgsl().into()),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(style.id),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let targets = [
        Some(wgpu::ColorTargetState {
            format,
            blend,
            write_mask: wgpu::ColorWrites::ALL,
        }),
        Some(FLOAT_FORMAT.into()),
    ];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(style.id),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some(if feedback {
                "petal_live"
            } else {
                style.fragment_entry()
            }),
            targets: &targets[..if feedback { 2 } else { 1 }],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn bind_field(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    field: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
    wave: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("orb-styles"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(field),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(wave),
            },
        ],
    })
}

impl StyleRenderer {
    /// Builds `style` for targets of `format` on `device`; the field is written through `queue` once.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        style: &'static OrbStyle,
    ) -> StyleRenderer {
        Self::build(device, queue, format, style, false)
    }

    /// [`StyleRenderer::new`] for a style drawn under what the target already holds: `draw` loads the target and blends
    /// the style behind it, so a backdrop drawn after the face fills only what the face leaves clear.
    pub fn new_under(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        style: &'static OrbStyle,
    ) -> StyleRenderer {
        Self::build(device, queue, format, style, true)
    }

    fn build(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        style: &'static OrbStyle,
        under: bool,
    ) -> StyleRenderer {
        let layout = bind_layout(device);
        let field = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("orb-styles field"),
            size: wgpu::Extent3d {
                width: FIELD,
                height: FIELD,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let texels: Vec<u8> = noise_field(FIELD)
            .into_iter()
            .flat_map(|v| [v, v, v, 255])
            .collect();
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &field,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &texels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(FIELD * 4),
                rows_per_image: Some(FIELD),
            },
            wgpu::Extent3d {
                width: FIELD,
                height: FIELD,
                depth_or_array_layers: 1,
            },
        );
        let field_view = field.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("orb-styles field"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let wave = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("orb-styles wave"),
            size: wgpu::Extent3d {
                width: wave::TEXELS as u32,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        write_wave(queue, &wave, &wave::rest_texels());
        let wave_view = wave.create_view(&wgpu::TextureViewDescriptor::default());
        let uniforms = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("orb-styles uniforms"),
            contents: &Uniforms::default().to_bytes(),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bind = bind_field(
            device,
            &layout,
            &uniforms,
            &field_view,
            &sampler,
            &wave_view,
        );
        let pipeline = pipeline(device, &layout, format, style, under, false);
        StyleRenderer {
            petals: petals::Petals::for_style(device, &layout, format, style, under),
            style,
            format,
            under,
            layout,
            pipeline,
            bind,
            uniforms,
            wave,
            wave_held: std::cell::Cell::new(None),
        }
    }

    /// The voice's real samples for the Scope look (`None`: no wave, the look draws its synthesized trace). Written
    /// each frame the host draws while a reply plays, and with `None` once it stops; every other look ignores it.
    pub fn set_wave(&self, queue: &wgpu::Queue, wave: Option<&Wave>) {
        // only the Scope reads the texture, and only a changed wave (or its end) is written
        if self.style.id != "scope" || self.wave_held.get().as_ref() == wave {
            return;
        }
        match wave {
            Some(w) => write_wave(queue, &self.wave, &w.texels()),
            None => write_wave(queue, &self.wave, &wave::rest_texels()),
        }
        self.wave_held.set(wave.copied());
    }

    pub fn style(&self) -> &'static OrbStyle {
        self.style
    }

    /// Swaps the style's pipeline; the uniform buffer and the field stay.
    pub fn set_style(&mut self, device: &wgpu::Device, style: &'static OrbStyle) {
        if !std::ptr::eq(self.style, style) {
            self.pipeline = pipeline(device, &self.layout, self.format, style, self.under, false);
            self.petals =
                petals::Petals::for_style(device, &self.layout, self.format, style, self.under);
            self.style = style;
        }
    }

    /// Whether this renderer draws under what the target holds ([`StyleRenderer::new_under`]).
    pub fn under(&self) -> bool {
        self.under
    }

    /// Writes `uniforms` and draws the style over `target`, cleared to transparent first (or, built with
    /// [`StyleRenderer::new_under`], under what `target` holds, which is loaded).
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        uniforms: &Uniforms,
    ) {
        self.draw_timed(encoder, queue, target, uniforms, None);
    }

    /// [`StyleRenderer::draw`] with the pass's timestamp writes, for a host that meters the style's GPU time with the
    /// device's timestamp queries (`None` is `draw`, byte for byte).
    pub fn draw_timed(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        uniforms: &Uniforms,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        const _: () = assert!(UNIFORM_FLOATS * 4 == 320, "OrbUniforms is 320 bytes");
        queue.write_buffer(&self.uniforms, 0, &uniforms.to_bytes());
        let wake = self.petals.as_ref().and_then(|p| p.frame(self, uniforms));
        let colors = [
            Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if self.under {
                        wgpu::LoadOp::Load
                    } else {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    },
                    store: wgpu::StoreOp::Store,
                },
            }),
            wake.as_ref().map(|w| w.attachment()),
        ];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(self.style.id),
            color_attachments: &colors[..if wake.is_some() { 2 } else { 1 }],
            depth_stencil_attachment: None,
            timestamp_writes,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let (pipeline, bind) = wake
            .as_ref()
            .map_or((&self.pipeline, &self.bind), |w| w.resources());
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// The format [`picture`] draws in: 8-bit RGBA, premultiplied (what every style's fragment returns).
pub const PICTURE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// One frame drawn offscreen and read back, `width` x `height` RGBA rows packed tight, premultiplied. `renderer` must
/// have been built for [`PICTURE_FORMAT`]. The stills, the face sheet and the hosts' parity tests read a frame through
/// this one function, so a picture compared across hosts differs only where the hosts do.
pub fn picture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &StyleRenderer,
    uniforms: &Uniforms,
    size: (u32, u32),
) -> Vec<u8> {
    picture_with(device, queue, renderer, uniforms, None, size)
}

/// [`picture`] with a shutter drawn over the style, as a host composes the two (`shutter`: the pass, built for
/// [`PICTURE_FORMAT`], and its block; `None` draws the style alone, byte for byte [`picture`]).
pub fn picture_with(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &StyleRenderer,
    uniforms: &Uniforms,
    shutter: Option<(&ShutterPass, &ShutterUniforms)>,
    size: (u32, u32),
) -> Vec<u8> {
    read_back(device, queue, size, |encoder, view| {
        renderer.draw(encoder, queue, view, uniforms);
        if let Some((pass, block)) = shutter {
            pass.draw(encoder, queue, view, block);
        }
    })
}

/// Several styles drawn in order into one target and read back as [`picture`] is: the first over a cleared target, each
/// after it over (or, built with [`StyleRenderer::new_under`], under) what is there. A face and the backdrop behind it
/// are `[(&face, &face_block), (&backdrop, &backdrop_block)]`.
pub fn picture_layers(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layers: &[(&StyleRenderer, &Uniforms)],
    size: (u32, u32),
) -> Vec<u8> {
    // Each layer's block goes through its own renderer's buffer, written as its pass is recorded: a renderer drawn
    // twice in one picture would see only its last block, so every layer here is its own renderer.
    read_back(device, queue, size, |encoder, view| {
        for (renderer, uniforms) in layers {
            renderer.draw(encoder, queue, view, uniforms);
        }
    })
}

/// The shutter alone over nothing, as a host whose face is not a style draws it (the LED faces, whose speaker GPUI
/// paints under the shutter's surface): `block` over a cleared target, read back as [`picture`] is.
pub fn shutter_picture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pass: &ShutterPass,
    block: &ShutterUniforms,
    size: (u32, u32),
) -> Vec<u8> {
    read_back(device, queue, size, |encoder, view| {
        pass.draw_alone(encoder, queue, view, Some(block));
    })
}

/// The burst pass alone over nothing (a cleared target), read back as [`picture`] is.
pub fn burst_picture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pass: &BurstPass,
    block: &[f32; crate::burst::BURST_FLOATS],
    size: (u32, u32),
) -> Vec<u8> {
    read_back(device, queue, size, |encoder, view| {
        pass.draw(encoder, queue, view, [size.0 as f32, size.1 as f32], block);
    })
}

/// One frame drawn by `fill` into a [`PICTURE_FORMAT`] target and read back, rows packed tight.
fn read_back(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    size: (u32, u32),
    fill: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::TextureView),
) -> Vec<u8> {
    read_back_in(device, queue, PICTURE_FORMAT, 4, size, fill)
}

/// One frame drawn by `renderer` (built for [`FLOAT_FORMAT`]) into a half-float target and read back as f32 RGBA, rows
/// packed tight: what a wide-gamut surface holds (extended values past 0..1 survive, and so would a NaN, which an 8-bit
/// target hides).
pub fn picture_float(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &StyleRenderer,
    uniforms: &Uniforms,
    size: (u32, u32),
) -> Vec<f32> {
    let bytes = read_back_in(device, queue, FLOAT_FORMAT, 8, size, |encoder, view| {
        renderer.draw(encoder, queue, view, uniforms);
    });
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|h| half_to_f32(u16::from_le_bytes(*h)))
        .collect()
}

/// The half-float format [`picture_float`] draws in (the wide-gamut surface's).
pub const FLOAT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// An IEEE half as f32 (NaN and infinities kept).
fn half_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = (h >> 10) & 0x1f;
    let frac = f32::from(h & 0x3ff);
    match exp {
        0 => sign * frac * 2f32.powi(-24),
        0x1f if frac == 0.0 => sign * f32::INFINITY,
        0x1f => f32::NAN,
        e => sign * (1.0 + frac / 1024.0) * 2f32.powi(i32::from(e) - 15),
    }
}

/// One frame drawn by `fill` into a `format` target of `bpp` bytes a pixel and read back, rows packed tight.
fn read_back_in(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
    bpp: u32,
    (width, height): (u32, u32),
    fill: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::TextureView),
) -> Vec<u8> {
    let extent = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("orb-styles picture"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    // A copy's rows are 256-byte aligned; the padding is dropped on the way out.
    let row = width * bpp;
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("orb-styles readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    fill(&mut encoder, &view);
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        extent,
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let mapped = slice
        .get_mapped_range()
        .expect("the readback maps once the device is idle");
    mapped
        .chunks(padded as usize)
        .flat_map(|r| r[..row as usize].iter().copied())
        .collect()
}

/// The hex iris shutter (`crate::shutter`) as a pass over a style's target: one full-target triangle, its own uniform
/// block, blended over what is there (premultiplied, as every style writes). A host draws the style, then this, in the
/// same encoder, and skips it when the shutter's frame says `draw: false` (wide open at rest).
#[derive(Debug)]
pub struct ShutterPass {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
}

impl ShutterPass {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> ShutterPass {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("orb-shutter"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("orb-shutter uniforms"),
            size: (SHUTTER_FLOATS * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("orb-shutter"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("orb-shutter"),
            source: wgpu::ShaderSource::Wgsl(SHUTTER_WGSL.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("orb-shutter"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("orb-shutter"),
            layout: Some(&pipeline_layout),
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
                    blend: Some(wgpu::BlendState {
                        color: over,
                        alpha: over,
                    }),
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
        ShutterPass {
            pipeline,
            bind,
            uniforms,
        }
    }

    /// Writes `block` and draws the shutter over `target` (loaded, not cleared).
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        block: &ShutterUniforms,
    ) {
        self.pass(encoder, queue, target, wgpu::LoadOp::Load, Some(block));
    }

    /// Clears `target` to transparent, then draws `block` over it when there is one (the LED faces' surface holds only
    /// the shutter: wide open it is cleared, and the speaker under it shows).
    pub fn draw_alone(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        block: Option<&ShutterUniforms>,
    ) {
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        self.pass(encoder, queue, target, clear, block);
    }

    fn pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        load: wgpu::LoadOp<wgpu::Color>,
        block: Option<&ShutterUniforms>,
    ) {
        if let Some(block) = block {
            queue.write_buffer(&self.uniforms, 0, &block.to_bytes());
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("orb-shutter"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if block.is_some() {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

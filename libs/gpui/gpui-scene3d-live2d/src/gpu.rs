//! The Live2D scene's GPU half: the pages as one mipmapped array texture, the meshes' UVs and triangles uploaded once,
//! their points written each frame, a style per mesh (multiply and screen colour, opacity, page, mask) in a storage
//! buffer read by `instance_index`, the clip masks drawn first into an R8 array (one layer per distinct mask set, the
//! masks' alpha laid over one another, at the view's size, each mask drawn whatever its own opacity), then every live
//! mesh in draw order with its blend (normal, additive, multiplicative; premultiplied) into a 4x MSAA target resolved
//! into the view. A one-sided mesh (and a one-sided mask) is culled where it faces away: its triangles wound clockwise
//! on screen once the framing has turned the model's units up (a y-down model's flip included), as Live2D's renderers
//! cull counter-clockwise-front meshes; a double-sided one always draws.

use super::model::{BlendMode, Model, Page, Pose};
use vulpine_gpui_surface::profile::Profiled;
use vulpine_gpui_surface::{wgpu, Frame, Gpu};

/// MSAA samples.
const SAMPLES: u32 = 4;
/// Floats a style holds: multiply (rgb, opacity), screen (rgb, page), mask (layer, mode, 0, 0).
const STYLE_FLOATS: usize = 12;
/// The most mask layers (wgpu's default array limit).
pub const MAX_MASK_LAYERS: usize = 256;

const SHADER: &str = r#"
struct View { scale: vec2<f32>, offset: vec2<f32> };
struct Style { multiply: vec4<f32>, screen: vec4<f32>, mask: vec4<f32> };

@group(0) @binding(0) var pages: texture_2d_array<f32>;
@group(0) @binding(1) var page_sampler: sampler;
@group(0) @binding(2) var<storage, read> styles: array<Style>;
@group(0) @binding(3) var<uniform> view: View;
@group(0) @binding(4) var masks: texture_2d_array<f32>;
@group(0) @binding(5) var mask_sampler: sampler;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) ndc: vec2<f32>,
    @location(2) @interpolate(flat) mesh: u32,
};

@vertex
fn vs(@location(0) p: vec2<f32>, @location(1) uv: vec2<f32>, @builtin(instance_index) mesh: u32) -> Out {
    var o: Out;
    let c = p * view.scale + view.offset;
    o.pos = vec4<f32>(c, 0.0, 1.0);
    o.uv = uv;
    o.ndc = c;
    o.mesh = mesh;
    return o;
}

@fragment
fn fs(i: Out) -> @location(0) vec4<f32> {
    let s = styles[i.mesh];
    let t = textureSample(pages, page_sampler, i.uv, i32(s.screen.a));
    let m = t.rgb * s.multiply.rgb;
    let rgb = m + s.screen.rgb * t.a - m * s.screen.rgb;
    let muv = vec2<f32>(i.ndc.x * 0.5 + 0.5, 0.5 - i.ndc.y * 0.5);
    let cover = textureSampleLevel(masks, mask_sampler, muv, i32(s.mask.x), 0.0).r;
    var k = s.multiply.a;
    if (s.mask.y > 1.5) {
        k = k * (1.0 - cover);
    } else if (s.mask.y > 0.5) {
        k = k * cover;
    }
    return vec4<f32>(rgb * k, t.a * k);
}

@fragment
fn fs_mask(i: Out) -> @location(0) vec4<f32> {
    let s = styles[i.mesh];
    let a = textureSample(pages, page_sampler, i.uv, i32(s.screen.a)).a;
    return vec4<f32>(a, a, a, a);
}
"#;

/// Where a mesh sits in the buffers.
#[derive(Clone, Copy, Debug)]
struct Range {
    base_vertex: i32,
    index_start: u32,
    index_count: u32,
}

/// What one frame drew, for the counts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drawn {
    pub meshes: u32,
    pub mask_layers: u32,
}

pub struct Draw {
    /// By blend (normal, additive, multiplicative) then sides (one, two): `blend * 2 + double_sided`.
    pipelines: [wgpu::RenderPipeline; 6],
    /// By sides (one, two).
    mask_pipelines: [wgpu::RenderPipeline; 2],
    layout: wgpu::BindGroupLayout,
    page_view: wgpu::TextureView,
    page_sampler: wgpu::Sampler,
    mask_sampler: wgpu::Sampler,
    /// A 1 x 1 mask the mask passes bind (a pass cannot read the array it draws into).
    no_mask: wgpu::TextureView,
    styles: wgpu::Buffer,
    view: wgpu::Buffer,
    positions: wgpu::Buffer,
    uvs: wgpu::Buffer,
    indices: wgpu::Buffer,
    ranges: Vec<Range>,
    vertex_count: usize,
    /// Each distinct mask set (sorted mesh indices) and the layer each mesh reads (`None`: unclipped or past the
    /// layer cap).
    pub sets: Vec<Vec<u32>>,
    mesh_set: Vec<Option<usize>>,
    /// The size-dependent half: the MSAA target, the mask array, the bind group.
    sized: Option<Sized>,
    format: wgpu::TextureFormat,
}

struct Sized {
    size: (u32, u32),
    msaa: wgpu::TextureView,
    mask_layers: Vec<wgpu::TextureView>,
    bind: wgpu::BindGroup,
    /// The same with the 1 x 1 mask, for the mask passes.
    mask_bind: wgpu::BindGroup,
}

fn blend_state(blend: BlendMode) -> wgpu::BlendState {
    use wgpu::{BlendComponent as C, BlendFactor as F, BlendOperation as O};
    match blend {
        BlendMode::Normal => wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        BlendMode::Additive => wgpu::BlendState {
            color: C {
                src_factor: F::One,
                dst_factor: F::One,
                operation: O::Add,
            },
            alpha: C {
                src_factor: F::Zero,
                dst_factor: F::One,
                operation: O::Add,
            },
        },
        BlendMode::Multiplicative => wgpu::BlendState {
            color: C {
                src_factor: F::Dst,
                dst_factor: F::OneMinusSrcAlpha,
                operation: O::Add,
            },
            alpha: C {
                src_factor: F::Zero,
                dst_factor: F::One,
                operation: O::Add,
            },
        },
    }
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_ne_bytes()).collect()
}

/// Every page at one size (the largest's; a smaller page is scaled up by nearest texel) as mip chains.
fn page_levels(pages: &[Page]) -> (u32, u32, Vec<Vec<Page>>) {
    let w = pages.iter().map(|p| p.width).max().unwrap_or(1).max(1);
    let h = pages.iter().map(|p| p.height).max().unwrap_or(1).max(1);
    let chains = pages
        .iter()
        .map(|p| {
            if p.width == w && p.height == h {
                p.mips()
            } else {
                let mut rgba = vec![0u8; (w * h * 4) as usize];
                for y in 0..h {
                    for x in 0..w {
                        let sx = (x * p.width / w).min(p.width.saturating_sub(1));
                        let sy = (y * p.height / h).min(p.height.saturating_sub(1));
                        let from = ((sy * p.width + sx) * 4) as usize;
                        let to = ((y * w + x) * 4) as usize;
                        rgba[to..to + 4].copy_from_slice(&p.rgba[from..from + 4]);
                    }
                }
                Page {
                    width: w,
                    height: h,
                    rgba,
                }
                .mips()
            }
        })
        .collect();
    (w, h, chains)
}

impl Draw {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, model: &dyn Model) -> Draw {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("live2d"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let entry =
            |binding: u32, ty: wgpu::BindingType, vertex: bool| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: if vertex {
                    wgpu::ShaderStages::VERTEX_FRAGMENT
                } else {
                    wgpu::ShaderStages::FRAGMENT
                },
                ty,
                count: None,
            };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        };
        let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("live2d"),
            entries: &[
                entry(0, texture, false),
                entry(1, sampler, false),
                entry(
                    2,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    true,
                ),
                entry(
                    3,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    true,
                ),
                entry(4, texture, false),
                entry(5, sampler, false),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("live2d"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let buffers = [
            Some(wgpu::VertexBufferLayout {
                array_stride: 8,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2],
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: 8,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![1 => Float32x2],
            }),
        ];
        let pipeline = |entry: &str,
                        target: wgpu::TextureFormat,
                        blend: wgpu::BlendState,
                        samples: u32,
                        double_sided: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("live2d"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    buffers: &buffers,
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: (!double_sided).then_some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let pipelines = [0usize, 1, 2, 3, 4, 5].map(|k| {
            let blend = [
                BlendMode::Normal,
                BlendMode::Additive,
                BlendMode::Multiplicative,
            ][k / 2];
            pipeline("fs", format, blend_state(blend), SAMPLES, k % 2 == 1)
        });
        // the masks' alpha over one another: a + d * (1 - a)
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrc,
            operation: wgpu::BlendOperation::Add,
        };
        let mask_pipelines = [false, true].map(|double_sided| {
            pipeline(
                "fs_mask",
                wgpu::TextureFormat::R8Unorm,
                wgpu::BlendState {
                    color: over,
                    alpha: over,
                },
                1,
                double_sided,
            )
        });

        // pages: one array texture, mipmapped
        let (pw, ph, chains) = page_levels(model.pages());
        let levels = chains.first().map_or(1, Vec::len) as u32;
        let layers = chains.len().max(1) as u32;
        let pages = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("live2d pages"),
            size: wgpu::Extent3d {
                width: pw,
                height: ph,
                depth_or_array_layers: layers,
            },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (layer, chain) in chains.iter().enumerate() {
            for (level, page) in chain.iter().enumerate() {
                gpu.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &pages,
                        mip_level: level as u32,
                        origin: wgpu::Origin3d {
                            x: 0,
                            y: 0,
                            z: layer as u32,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &page.rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(page.width * 4),
                        rows_per_image: Some(page.height),
                    },
                    wgpu::Extent3d {
                        width: page.width,
                        height: page.height,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        let page_view = pages.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let page_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("live2d pages"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let mask_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("live2d masks"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let no_mask = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("live2d no mask"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            });

        // the meshes: UVs and triangles once, points each frame
        let meshes = model.meshes();
        let mut ranges = Vec::with_capacity(meshes.len());
        let mut uv_floats: Vec<f32> = Vec::new();
        let mut index_list: Vec<u16> = Vec::new();
        for m in meshes {
            ranges.push(Range {
                base_vertex: (uv_floats.len() / 2) as i32,
                index_start: index_list.len() as u32,
                index_count: m.triangles.len() as u32,
            });
            uv_floats.extend(m.uvs.iter().flatten());
            index_list.extend(&m.triangles);
        }
        if index_list.len() % 2 == 1 {
            index_list.push(0);
        }
        let vertex_count = uv_floats.len() / 2;
        let buffer = |label: &str, size: usize, usage: wgpu::BufferUsages| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size.max(16) as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let uvs = buffer(
            "live2d uvs",
            uv_floats.len() * 4,
            wgpu::BufferUsages::VERTEX,
        );
        gpu.queue.write_buffer(&uvs, 0, &bytes(&uv_floats));
        let index_bytes: Vec<u8> = index_list.iter().flat_map(|i| i.to_ne_bytes()).collect();
        let indices = buffer(
            "live2d indices",
            index_bytes.len(),
            wgpu::BufferUsages::INDEX,
        );
        gpu.queue.write_buffer(&indices, 0, &index_bytes);
        let positions = buffer(
            "live2d points",
            vertex_count * 8,
            wgpu::BufferUsages::VERTEX,
        );
        let styles = buffer(
            "live2d styles",
            meshes.len() * STYLE_FLOATS * 4,
            wgpu::BufferUsages::STORAGE,
        );
        let view = buffer("live2d view", 16, wgpu::BufferUsages::UNIFORM);

        // the distinct mask sets, each a layer
        let mut sets: Vec<Vec<u32>> = Vec::new();
        let mesh_set = meshes
            .iter()
            .map(|m| {
                if m.masks.is_empty() {
                    return None;
                }
                let mut s = m.masks.clone();
                s.sort_unstable();
                s.dedup();
                match sets.iter().position(|x| *x == s) {
                    Some(i) => Some(i),
                    None if sets.len() < MAX_MASK_LAYERS => {
                        sets.push(s);
                        Some(sets.len() - 1)
                    }
                    None => None,
                }
            })
            .collect();
        Draw {
            pipelines,
            mask_pipelines,
            layout,
            page_view,
            page_sampler,
            mask_sampler,
            no_mask,
            styles,
            view,
            positions,
            uvs,
            indices,
            ranges,
            vertex_count,
            sets,
            mesh_set,
            sized: None,
            format,
        }
    }

    fn ensure_sized(&mut self, gpu: &Gpu, size: (u32, u32)) {
        if self.sized.as_ref().is_none_or(|s| s.size != size) {
            let device = &gpu.device;
            let extent = |layers: u32| wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: layers,
            };
            let msaa = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("live2d msaa"),
                    size: extent(1),
                    mip_level_count: 1,
                    sample_count: SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default());
            let layers = self.sets.len().max(1) as u32;
            let masks = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("live2d masks"),
                size: extent(layers),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let mask_layers = (0..layers)
                .map(|l| {
                    masks.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2),
                        base_array_layer: l,
                        array_layer_count: Some(1),
                        ..Default::default()
                    })
                })
                .collect();
            let mask_view = masks.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            });
            let group = |masks: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("live2d"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&self.page_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&self.page_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: self.styles.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: self.view.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(masks),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Sampler(&self.mask_sampler),
                        },
                    ],
                })
            };
            let bind = group(&mask_view);
            let mask_bind = group(&self.no_mask);
            self.sized = Some(Sized {
                size,
                msaa,
                mask_layers,
                bind,
                mask_bind,
            });
        }
    }

    /// Encodes one frame of `pose` into the frame's target through `clip` (scale, offset: model units to clip
    /// space), over `ground` (premultiplied).
    pub fn encode(
        &mut self,
        f: &mut Frame<'_>,
        model: &dyn Model,
        pose: &Pose,
        clip: ([f32; 2], [f32; 2]),
        ground: [f32; 4],
    ) -> Drawn {
        let (gpu, size, target) = (f.gpu, f.size, f.target);
        let encoder = &mut *f.encoder;
        let meshes = model.meshes();
        // points and styles
        let mut points = vec![0f32; self.vertex_count * 2];
        let mut styles = vec![0f32; meshes.len() * STYLE_FLOATS];
        for (i, (m, p)) in meshes.iter().zip(&pose.meshes).enumerate() {
            let s = &mut styles[i * STYLE_FLOATS..(i + 1) * STYLE_FLOATS];
            let Some(p) = p else { continue };
            let base = self.ranges[i].base_vertex as usize * 2;
            for (k, pt) in p.points.iter().take(m.uvs.len()).enumerate() {
                points[base + k * 2] = pt[0];
                points[base + k * 2 + 1] = pt[1];
            }
            s[..3].copy_from_slice(&p.multiply);
            s[3] = p.opacity;
            s[4..7].copy_from_slice(&p.screen);
            s[7] = m.page as f32;
            if let Some(layer) = self.mesh_set[i] {
                s[8] = layer as f32;
                s[9] = if m.inverted { 2.0 } else { 1.0 };
            }
        }
        gpu.queue.write_buffer(&self.positions, 0, &bytes(&points));
        gpu.queue.write_buffer(&self.styles, 0, &bytes(&styles));
        gpu.queue.write_buffer(
            &self.view,
            0,
            &bytes(&[clip.0[0], clip.0[1], clip.1[0], clip.1[1]]),
        );
        let live = |i: usize| pose.meshes.get(i).is_some_and(Option::is_some);
        let visible = |i: usize| {
            pose.meshes
                .get(i)
                .and_then(Option::as_ref)
                .is_some_and(|p| p.opacity > 0.001)
        };
        // which layers this frame reads
        let mut wanted = vec![false; self.sets.len()];
        for (i, set) in self.mesh_set.iter().enumerate() {
            if let Some(l) = set
                && visible(i)
            {
                wanted[*l] = true;
            }
        }
        self.ensure_sized(gpu, size);
        let mut drawn = Drawn::default();
        let Some(sized) = self.sized.as_ref() else {
            return drawn;
        };
        let (ranges, sets) = (&self.ranges, &self.sets);
        for (layer, set) in sets.iter().enumerate() {
            if !wanted[layer] {
                continue;
            }
            drawn.mask_layers += 1;
            let mut pass = encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("live2d mask"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &sized.mask_layers[layer],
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
            let mut sides: Option<bool> = None;
            pass.set_bind_group(0, &sized.mask_bind, &[]);
            pass.set_vertex_buffer(0, self.positions.slice(..));
            pass.set_vertex_buffer(1, self.uvs.slice(..));
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint16);
            for &m in set {
                let m = m as usize;
                if !live(m) {
                    continue;
                }
                let two = meshes[m].double_sided;
                if sides != Some(two) {
                    pass.set_pipeline(&self.mask_pipelines[usize::from(two)]);
                    sides = Some(two);
                }
                let r = ranges[m];
                pass.draw_indexed(
                    r.index_start..r.index_start + r.index_count,
                    r.base_vertex,
                    m as u32..m as u32 + 1,
                );
            }
        }
        let [r, g, b, a] = ground;
        let mut pass = encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("live2d"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &sized.msaa,
                depth_slice: None,
                resolve_target: Some(target),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: f64::from(r),
                        g: f64::from(g),
                        b: f64::from(b),
                        a: f64::from(a),
                    }),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &sized.bind, &[]);
        pass.set_vertex_buffer(0, self.positions.slice(..));
        pass.set_vertex_buffer(1, self.uvs.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint16);
        let mut current: Option<usize> = None;
        for i in pose.draw_order() {
            if !visible(i) {
                continue;
            }
            let k = match meshes[i].blend {
                BlendMode::Normal => 0,
                BlendMode::Additive => 2,
                BlendMode::Multiplicative => 4,
            } + usize::from(meshes[i].double_sided);
            if current != Some(k) {
                pass.set_pipeline(&self.pipelines[k]);
                current = Some(k);
            }
            let r = ranges[i];
            pass.draw_indexed(
                r.index_start..r.index_start + r.index_count,
                r.base_vertex,
                i as u32..i as u32 + 1,
            );
            drawn.meshes += 1;
        }
        drawn
    }
}

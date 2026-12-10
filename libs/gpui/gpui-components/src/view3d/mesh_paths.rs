//! Vector paths in a surface3d frame: fills and strokes as meshes on the view's own device, tessellated by lyon
//! (1.0.19, the version GPUI already links), on a plane of their own like the sharp labels
//! ([`super::sharp_labels::Plane`]: flat, tilted, or a 3D camera's).
//!
//! - **Tessellated once, drawn by the GPU.** A path's fill and its stroke outline are tessellated the first time a
//!   frame draws them and kept by the path's shape (its points, joins and caps; [`VectorCounts::tessellated`]). The
//!   stroke is tessellated at unit width with each vertex's normal (lyon's wgpu example): the vertex shader extrudes
//!   it by the shape's own width, so a width, an ink or a plane that changes every frame (a voice-reactive line)
//!   writes 96 bytes, not a new mesh.
//! - **Antialiased by 4x MSAA in a layer.** A drawable cannot be loaded into a multisampled target, so the shapes are
//!   drawn into a 4x target (memoryless where the GPU has tile memory, [`Gpu::discarded_attachment`]) resolved into
//!   a layer the frame's size, and the layer is composited over the scene premultiplied in a second pass that loads
//!   the drawable (`LoadOp::Load`): the scene's pixels outside the shapes stay its own, byte for byte.
//! - **The other route.** vello's GPU renderer (`vello_gpu` 0.3.0, feature `vello`, [`super::vello_layer`]) draws a
//!   full 2D scene (gradients, blends, clips) straight into the drawable; this pass is the one for paths on a 3D
//!   plane, which vello's affine scenes cannot tilt.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use lyon::path::{LineCap, LineJoin, Path};
use lyon::tessellation::{
    BuffersBuilder, FillOptions, FillTessellator, FillVertex, StrokeOptions, StrokeTessellator,
    StrokeVertex, VertexBuffers,
};

use super::sharp_labels::{Mat4, Plane};
use vulpine_gpui_surface::{wgpu, Frame, Gpu};

pub use lyon;

/// MSAA samples of the vector layer.
pub const SAMPLES: u32 = 4;
/// The tessellation tolerance, the path's own units (points): an arc is cut finer than this off its curve.
pub const TOLERANCE: f32 = 0.02;
/// Meshes kept before the cache starts again.
const MESHES_MAX: usize = 256;

/// A shape's stroke: its ink (straight RGBA), its width in the path's units, its joins and caps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub ink: [f32; 4],
    pub width: f32,
    pub join: LineJoin,
    pub cap: LineCap,
}

impl Stroke {
    /// A round-joined, round-capped stroke.
    pub fn new(ink: [f32; 4], width: f32) -> Stroke {
        Stroke {
            ink,
            width,
            join: LineJoin::Round,
            cap: LineCap::Round,
        }
    }
}

/// One path on a plane, filled, stroked or both.
#[derive(Clone, Debug)]
pub struct PlanePath {
    pub path: Arc<Path>,
    /// Straight RGBA, or no fill.
    pub fill: Option<[f32; 4]>,
    pub stroke: Option<Stroke>,
    pub plane: Plane,
}

impl PlanePath {
    pub fn new(path: Arc<Path>, plane: Plane) -> PlanePath {
        PlanePath {
            path,
            fill: None,
            stroke: None,
            plane,
        }
    }

    pub fn fill(self, ink: [f32; 4]) -> PlanePath {
        PlanePath {
            fill: Some(ink),
            ..self
        }
    }

    pub fn stroke(self, stroke: Stroke) -> PlanePath {
        PlanePath {
            stroke: Some(stroke),
            ..self
        }
    }
}

/// What a [`VectorPass`] has drawn and tessellated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VectorCounts {
    pub frames: u64,
    /// Shapes drawn, summed over frames.
    pub drawn: u64,
    /// Fills and stroke outlines tessellated (each new path, once).
    pub tessellated: u64,
    /// Mesh bytes uploaded.
    pub uploaded_bytes: u64,
}

/// A vertex: its point on the path, its stroke normal (zero for a fill) and its kind (0 fill, 1 stroke).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Vertex {
    at: [f32; 2],
    normal: [f32; 2],
    kind: [u32; 2],
}

const VERTEX_BYTES: u64 = std::mem::size_of::<Vertex>() as u64;

/// One drawn part's uniforms: its plane, its ink (premultiplied) and its stroke width.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Prim {
    plane: Mat4,
    ink: [f32; 4],
    width: [f32; 4],
}

const PRIM_BYTES: u64 = std::mem::size_of::<Prim>() as u64;

/// A tessellated fill or stroke on the device.
struct Mesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    last_frame: u64,
}

/// What a mesh is the tessellation of: the path's events, and for a stroke its join and cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct MeshKey {
    path: u64,
    stroke: Option<(u8, u8)>,
}

fn path_hash(path: &Path) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for event in path.iter() {
        match event {
            lyon::path::Event::Begin { at } => (0u8, at.x.to_bits(), at.y.to_bits()).hash(&mut h),
            lyon::path::Event::Line { to, .. } => {
                (1u8, to.x.to_bits(), to.y.to_bits()).hash(&mut h)
            }
            lyon::path::Event::Quadratic { ctrl, to, .. } => {
                (2u8, ctrl.x.to_bits(), ctrl.y.to_bits()).hash(&mut h);
                (to.x.to_bits(), to.y.to_bits()).hash(&mut h);
            }
            lyon::path::Event::Cubic {
                ctrl1, ctrl2, to, ..
            } => {
                (3u8, ctrl1.x.to_bits(), ctrl1.y.to_bits()).hash(&mut h);
                (ctrl2.x.to_bits(), ctrl2.y.to_bits()).hash(&mut h);
                (to.x.to_bits(), to.y.to_bits()).hash(&mut h);
            }
            lyon::path::Event::End { close, .. } => (4u8, close).hash(&mut h),
        }
    }
    h.finish()
}

fn join_code(j: LineJoin) -> u8 {
    match j {
        LineJoin::Miter => 0,
        LineJoin::MiterClip => 1,
        LineJoin::Round => 2,
        LineJoin::Bevel => 3,
    }
}

fn cap_code(c: LineCap) -> u8 {
    match c {
        LineCap::Butt => 0,
        LineCap::Square => 1,
        LineCap::Round => 2,
    }
}

/// The fill of `path` as triangles.
fn tessellate_fill(path: &Path) -> VertexBuffers<Vertex, u32> {
    let mut out: VertexBuffers<Vertex, u32> = VertexBuffers::new();
    let _ = FillTessellator::new().tessellate_path(
        path,
        &FillOptions::tolerance(TOLERANCE).with_fill_rule(lyon::tessellation::FillRule::NonZero),
        &mut BuffersBuilder::new(&mut out, |v: FillVertex| Vertex {
            at: v.position().to_array(),
            normal: [0.0; 2],
            kind: [0, 0],
        }),
    );
    out
}

/// The stroke outline of `path` at unit width: each vertex on the path with its normal, extruded on the GPU.
fn tessellate_stroke(path: &Path, join: LineJoin, cap: LineCap) -> VertexBuffers<Vertex, u32> {
    let mut out: VertexBuffers<Vertex, u32> = VertexBuffers::new();
    let options = StrokeOptions::tolerance(TOLERANCE)
        .with_line_width(1.0)
        .with_line_join(join)
        .with_line_cap(cap);
    let _ = StrokeTessellator::new().tessellate_path(
        path,
        &options,
        &mut BuffersBuilder::new(&mut out, |v: StrokeVertex| Vertex {
            at: v.position_on_path().to_array(),
            normal: v.normal().to_array(),
            kind: [1, 0],
        }),
    );
    out
}

fn bytes<T: Copy>(items: &[T]) -> Vec<u8> {
    let n = std::mem::size_of_val(items);
    // SAFETY: T is plain old data (#[repr(C)] f32/u32 arrays), read as bytes for an upload.
    unsafe { std::slice::from_raw_parts(items.as_ptr().cast::<u8>(), n) }.to_vec()
}

fn premultiplied(c: [f32; 4]) -> [f32; 4] {
    let a = c[3].clamp(0.0, 1.0);
    [c[0] * a, c[1] * a, c[2] * a, a]
}

pub(crate) const SHADER: &str = r#"
struct Prim {
    plane: mat4x4f,
    ink: vec4f,
    width: vec4f,
};
@group(0) @binding(0) var<storage, read> prims: array<Prim>;

struct Out {
    @builtin(position) pos: vec4f,
    @location(0) @interpolate(flat) ink: vec4f,
};

@vertex
fn vs_vector(
    @builtin(instance_index) prim: u32,
    @location(0) at: vec2f,
    @location(1) normal: vec2f,
    @location(2) kind: vec2u,
) -> Out {
    let p = prims[prim];
    var q = at;
    if (kind.x == 1u) {
        // lyon's normal inflates a unit-width stroke by one on each side
        q = at + normal * p.width.x * 0.5;
    }
    var o: Out;
    o.pos = p.plane * vec4f(q, 0.0, 1.0);
    o.ink = p.ink;
    return o;
}

@fragment
fn fs_vector(i: Out) -> @location(0) vec4f {
    return i.ink;
}

"#;

pub(crate) const COMPOSITE_SHADER: &str = r#"
@group(0) @binding(0) var layer: texture_2d<f32>;

@vertex
fn vs_composite(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    // one triangle over the frame
    let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(i & 2u) * 2.0 - 1.0;
    return vec4f(x, y, 0.0, 1.0);
}

@fragment
fn fs_composite(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    return textureLoad(layer, vec2i(pos.xy), 0);
}
"#;

fn premultiplied_blend() -> wgpu::BlendState {
    let c = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    };
    wgpu::BlendState { color: c, alpha: c }
}

fn module(device: &wgpu::Device, source: &'static str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("surface3d vectors"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

fn mesh_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let module = module(device, SHADER);
    let attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Uint32x2];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("surface3d vectors"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_vector"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: VERTEX_BYTES,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &attributes,
            })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_vector"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(premultiplied_blend()),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: SAMPLES,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

fn composite_pipeline(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    let module = module(device, COMPOSITE_SHADER);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("surface3d vectors composite"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_composite"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_composite"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(premultiplied_blend()),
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

/// The frame-sized targets: the 4x one drawn into, the layer it resolves to and the layer's bind group.
struct Targets {
    size: (u32, u32),
    msaa: wgpu::TextureView,
    layer: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

/// The vector paths of one view, on its device. Make it in the scene's build; draw with it once a frame, after the
/// scene (and before labels that should read over the shapes).
pub struct VectorPass {
    format: wgpu::TextureFormat,
    mesh: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    prims: wgpu::Buffer,
    prim_capacity: u64,
    prims_bind: wgpu::BindGroup,
    targets: Option<Targets>,
    meshes: HashMap<MeshKey, Mesh>,
    frame: u64,
    counts: VectorCounts,
}

fn prim_buffer(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("surface3d vector prims"),
        size: capacity * PRIM_BYTES,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl VectorPass {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> VectorPass {
        let mesh = gpu.pipeline("surface3d-vectors", format, mesh_pipeline);
        let composite = gpu.pipeline("surface3d-vectors-composite", format, composite_pipeline);
        let prim_capacity = 16;
        let prims = prim_buffer(&gpu.device, prim_capacity);
        let prims_bind = Self::bind_prims(&gpu.device, &mesh, &prims);
        VectorPass {
            format,
            mesh,
            composite,
            prims,
            prim_capacity,
            prims_bind,
            targets: None,
            meshes: HashMap::new(),
            frame: 0,
            counts: VectorCounts::default(),
        }
    }

    fn bind_prims(
        device: &wgpu::Device,
        mesh: &wgpu::RenderPipeline,
        prims: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("surface3d vector prims"),
            layout: &mesh.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: prims.as_entire_binding(),
            }],
        })
    }

    pub fn counts(&self) -> VectorCounts {
        self.counts
    }

    fn targets(&mut self, gpu: &Gpu, size: (u32, u32)) -> &Targets {
        if self.targets.as_ref().map(|t| t.size) != Some(size) {
            let extent = wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            };
            let msaa = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("surface3d vectors msaa"),
                size: extent,
                mip_level_count: 1,
                sample_count: SAMPLES,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: gpu.discarded_attachment(),
                view_formats: &[],
            });
            let layer = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("surface3d vectors layer"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let layer = layer.create_view(&wgpu::TextureViewDescriptor::default());
            let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("surface3d vectors layer"),
                layout: &self.composite.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&layer),
                }],
            });
            self.targets = Some(Targets {
                size,
                msaa: msaa.create_view(&wgpu::TextureViewDescriptor::default()),
                layer,
                bind,
            });
        }
        self.targets.as_ref().expect("made above")
    }

    /// The mesh for `key`, tessellated and uploaded the first time.
    fn mesh(&mut self, gpu: &Gpu, key: MeshKey, path: &Path, stroke: Option<&Stroke>) -> bool {
        if let Some(m) = self.meshes.get_mut(&key) {
            m.last_frame = self.frame;
            return m.count > 0;
        }
        if self.meshes.len() >= MESHES_MAX {
            let frame = self.frame;
            self.meshes.retain(|_, m| m.last_frame == frame);
        }
        let buffers = match stroke {
            Some(s) => tessellate_stroke(path, s.join, s.cap),
            None => tessellate_fill(path),
        };
        self.counts.tessellated += 1;
        let make = |label: &'static str, data: &[u8], usage: wgpu::BufferUsages| {
            let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: (data.len() as u64).max(16).next_multiple_of(4),
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            if !data.is_empty() {
                gpu.queue.write_buffer(&buffer, 0, data);
            }
            buffer
        };
        let v = bytes(&buffers.vertices);
        let i = bytes(&buffers.indices);
        self.counts.uploaded_bytes += (v.len() + i.len()) as u64;
        let mesh = Mesh {
            vertices: make("surface3d vector vertices", &v, wgpu::BufferUsages::VERTEX),
            indices: make("surface3d vector indices", &i, wgpu::BufferUsages::INDEX),
            count: buffers.indices.len() as u32,
            last_frame: self.frame,
        };
        let drawn = mesh.count > 0;
        self.meshes.insert(key, mesh);
        drawn
    }

    /// Draws `shapes` over what the frame's scene drew, in the frame's own encoder and drawable: fills first, each
    /// shape's stroke over its fill, in order. Nothing is encoded for no shapes.
    pub fn draw(&mut self, frame: &mut Frame<'_>, shapes: &[PlanePath]) {
        if shapes.is_empty() {
            return;
        }
        let gpu = frame.gpu;
        self.frame += 1;
        let mut parts: Vec<(MeshKey, Prim)> = Vec::with_capacity(shapes.len() * 2);
        for s in shapes {
            let path = path_hash(&s.path);
            if let Some(ink) = s.fill {
                let key = MeshKey { path, stroke: None };
                if self.mesh(gpu, key, &s.path, None) {
                    parts.push((
                        key,
                        Prim {
                            plane: s.plane.clip_from_points,
                            ink: premultiplied(ink),
                            width: [0.0; 4],
                        },
                    ));
                }
            }
            if let Some(stroke) = s.stroke.filter(|k| k.width > 0.0 && k.width.is_finite()) {
                let key = MeshKey {
                    path,
                    stroke: Some((join_code(stroke.join), cap_code(stroke.cap))),
                };
                if self.mesh(gpu, key, &s.path, Some(&stroke)) {
                    parts.push((
                        key,
                        Prim {
                            plane: s.plane.clip_from_points,
                            ink: premultiplied(stroke.ink),
                            width: [stroke.width, 0.0, 0.0, 0.0],
                        },
                    ));
                }
            }
        }
        if parts.is_empty() {
            return;
        }
        let n = parts.len() as u64;
        if n > self.prim_capacity {
            self.prim_capacity = n.next_power_of_two();
            self.prims = prim_buffer(&gpu.device, self.prim_capacity);
            self.prims_bind = Self::bind_prims(&gpu.device, &self.mesh, &self.prims);
        }
        let prims: Vec<Prim> = parts.iter().map(|(_, p)| *p).collect();
        gpu.queue.write_buffer(&self.prims, 0, &bytes(&prims));
        self.targets(gpu, frame.size);
        let targets = self.targets.as_ref().expect("made above");
        {
            let mut pass = frame
                .encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("surface3d vectors"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &targets.msaa,
                        depth_slice: None,
                        resolve_target: Some(&targets.layer),
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Discard,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            pass.set_pipeline(&self.mesh);
            pass.set_bind_group(0, &self.prims_bind, &[]);
            for (i, (key, _)) in parts.iter().enumerate() {
                let Some(mesh) = self.meshes.get(key) else {
                    continue;
                };
                pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.count, 0, i as u32..i as u32 + 1);
            }
        }
        {
            let mut pass = frame
                .encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("surface3d vectors composite"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: frame.target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            pass.set_pipeline(&self.composite);
            pass.set_bind_group(0, &targets.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.counts.frames += 1;
        self.counts.drawn += shapes.len() as u64;
    }
}

/// One sample path: the path, its fill and its stroke.
pub type SamplePath = (Arc<Path>, Option<[f32; 4]>, Option<Stroke>);

/// The sample scene the gate pins and the showcase's vector tile draws: a filled and stroked badge (a rounded
/// shield), a stroked wave and a ring, in the plane's points with their top left at `at`, 200 x 120 points.
pub fn sample_paths(at: [f32; 2]) -> Vec<SamplePath> {
    use lyon::math::point;
    let [x, y] = at;
    let mut badge = Path::builder();
    badge.begin(point(x + 20.0, y + 10.0));
    badge.line_to(point(x + 90.0, y + 10.0));
    badge.quadratic_bezier_to(point(x + 100.0, y + 10.0), point(x + 100.0, y + 20.0));
    badge.line_to(point(x + 100.0, y + 60.0));
    badge.cubic_bezier_to(
        point(x + 100.0, y + 90.0),
        point(x + 70.0, y + 105.0),
        point(x + 55.0, y + 112.0),
    );
    badge.cubic_bezier_to(
        point(x + 40.0, y + 105.0),
        point(x + 10.0, y + 90.0),
        point(x + 10.0, y + 60.0),
    );
    badge.line_to(point(x + 10.0, y + 20.0));
    badge.quadratic_bezier_to(point(x + 10.0, y + 10.0), point(x + 20.0, y + 10.0));
    badge.close();
    let mut wave = Path::builder();
    wave.begin(point(x + 115.0, y + 60.0));
    for i in 0..4 {
        let x0 = x + 115.0 + i as f32 * 20.0;
        let dy = if i % 2 == 0 { -30.0 } else { 30.0 };
        wave.quadratic_bezier_to(point(x0 + 10.0, y + 60.0 + dy), point(x0 + 20.0, y + 60.0));
    }
    wave.end(false);
    let mut ring = Path::builder();
    let (cx, cy, r) = (x + 55.0, y + 55.0, 22.0);
    let k = 0.552_284_8 * r;
    ring.begin(point(cx + r, cy));
    ring.cubic_bezier_to(
        point(cx + r, cy + k),
        point(cx + k, cy + r),
        point(cx, cy + r),
    );
    ring.cubic_bezier_to(
        point(cx - k, cy + r),
        point(cx - r, cy + k),
        point(cx - r, cy),
    );
    ring.cubic_bezier_to(
        point(cx - r, cy - k),
        point(cx - k, cy - r),
        point(cx, cy - r),
    );
    ring.cubic_bezier_to(
        point(cx + k, cy - r),
        point(cx + r, cy - k),
        point(cx + r, cy),
    );
    ring.close();
    vec![
        (
            Arc::new(badge.build()),
            Some([0.95, 0.45, 0.12, 1.0]),
            Some(Stroke::new([1.0, 0.92, 0.75, 1.0], 3.0)),
        ),
        (
            Arc::new(wave.build()),
            None,
            Some(Stroke::new([0.45, 0.85, 1.0, 1.0], 5.0)),
        ),
        (
            Arc::new(ring.build()),
            None,
            Some(Stroke::new([0.1, 0.08, 0.2, 1.0], 6.0)),
        ),
    ]
}

/// [`sample_paths`] as shapes on `plane`.
pub fn sample_shapes(at: [f32; 2], plane: Plane) -> Vec<PlanePath> {
    sample_paths(at)
        .into_iter()
        .map(|(path, fill, stroke)| PlanePath {
            path,
            fill,
            stroke,
            plane,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_hashes_by_its_points() {
        let a = sample_paths([0.0, 0.0]);
        let b = sample_paths([0.0, 0.0]);
        let c = sample_paths([1.0, 0.0]);
        assert_eq!(path_hash(&a[0].0), path_hash(&b[0].0));
        assert_ne!(path_hash(&a[0].0), path_hash(&c[0].0));
        assert_ne!(path_hash(&a[0].0), path_hash(&a[1].0));
    }

    #[test]
    fn fills_and_unit_strokes_tessellate() {
        let paths = sample_paths([0.0, 0.0]);
        let fill = tessellate_fill(&paths[0].0);
        assert!(fill.indices.len() >= 3 * 8, "{}", fill.indices.len());
        assert!(fill.vertices.iter().all(|v| v.kind == [0, 0]));
        let stroke = tessellate_stroke(&paths[1].0, LineJoin::Round, LineCap::Round);
        assert!(!stroke.indices.is_empty());
        // unit width: every normal is about one long (longer at a miter, never zero)
        assert!(stroke.vertices.iter().all(|v| v.kind == [1, 0]));
        let lens: Vec<f32> = stroke
            .vertices
            .iter()
            .map(|v| (v.normal[0].powi(2) + v.normal[1].powi(2)).sqrt())
            .collect();
        assert!(lens.iter().all(|l| *l > 0.5 && *l < 4.5), "{lens:?}");
    }

    #[test]
    fn vertices_and_prims_have_the_shaders_layout() {
        assert_eq!(VERTEX_BYTES, 24);
        assert_eq!(PRIM_BYTES, 96);
    }

    #[test]
    fn the_shaders_parse() {
        for src in [SHADER, COMPOSITE_SHADER] {
            let module = wgpu::naga::front::wgsl::parse_str(src).map_err(|e| e.emit_to_string(src));
            let module = module.expect("parses");
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("validates");
        }
    }
}

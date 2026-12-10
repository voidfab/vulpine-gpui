//! A script visual's `ui.scene` in a 3D view (feature `visual`): boxes, spheres, cylinders and lines, y up, lit by one
//! key light over an ambient floor, with depth, framed on the scene's bounds by an orbit camera the reader drags (and
//! an optional turntable spin).
//!
//! - **One pipeline per kind of mark, instanced**: a unit cube, a unit sphere and a unit cylinder in one vertex
//!   buffer; each solid is an instance (its center, its size, its color). Lines are a line list. A scene of 2,000
//!   primitives is one draw per mesh.
//! - **Input on the producer** ([`vulpine_gpui_surface::input`]): a drag orbits (yaw, pitch), the wheel zooms; no GPUI view is
//!   notified, so a drag draws 0 GPUI frames.
//! - **0 frames at rest**: a still scene draws once (again on a resize or a drag); a spinning one plays for
//!   [`PLAY_S`] after it opens and while the pointer is over it, then holds still. Under Reduce Motion it never spins.
//! - **The low-power rule** ([`super::quality::rule`]): hot or in Low Power Mode the spin stops (the picture holds).
//!
//! Not here (zeron has them): glTF models, shadows, bloom, glass, a scene whose `draw` runs every frame.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use gpui::{ElementId, Window};

use super::quality::{read_power, rule, Power, PowerCap};
use super::View3d;
use crate::a11y::{Name, Node};
use vulpine_gpui_surface::input::{Input, Pointer, Routing};
use vulpine_gpui_surface::profile::Profiled;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Options, Scene3d, Stats, Wake};

/// Seconds a spinning scene plays after it opens.
pub const PLAY_S: f64 = 8.0;
/// Seconds it keeps spinning after the pointer leaves it.
pub const HOVER_S: f64 = 2.0;
/// The most solids and line segments a scene draws.
pub const SOLIDS_MAX: usize = 2_000;
pub const SEGMENTS_MAX: usize = 4_000;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const FOV_Y: f32 = 0.70;

/// A solid's mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolidForm {
    /// Centered on `at`, `size` its sides.
    Box,
    /// Centered on `at`, `size[0]` its radius.
    Sphere,
    /// Its base centered on `at`, `size[0]` its radius and `size[1]` its height.
    Cylinder,
}

/// One solid, in scene units, its color linear RGBA (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solid {
    pub shape: SolidForm,
    pub at: [f32; 3],
    pub size: [f32; 3],
    pub color: [f32; 4],
}

/// One line segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub color: [f32; 4],
}

/// What a scene view draws.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneSpec {
    pub solids: Vec<Solid>,
    pub segments: Vec<Segment>,
    /// Yaw and pitch (radians) and zoom of the camera's start.
    pub camera: [f32; 3],
    /// Turntable radians a second (0: still).
    pub spin: f32,
    pub orbit: bool,
    /// The clear color (the card's ground), linear RGBA.
    pub ground: [f32; 4],
}

/// Whether a script picture moves: a spinning scene spins (`Live`), holds still (`Still`: Reduce Motion) or spins
/// without end (`Canary`), and so does a shader (the app edge's `shadertoy`, which shares this type) and the thinking
/// lattice (vulpine-gpui-scene3d-scenes' `lattice`). `Canary` is an idle test's must-fail control (a window's
/// `--shader-canary`, whose script visuals' pictures must be seen moving at rest by tests/visual_idle.rs, or its read
/// is blind).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Movement {
    #[default]
    Live,
    Still,
    Canary,
}

impl Movement {
    /// Whether a moving picture plays this frame: `Live` while `in_window` (its play window, a hover, a press),
    /// `Canary` always, `Still` never.
    pub fn plays(self, in_window: bool) -> bool {
        match self {
            Movement::Live => in_window,
            Movement::Canary => true,
            Movement::Still => false,
        }
    }
}

/// What the window and the view's producer share.
#[derive(Default)]
pub struct Link {
    spec: Mutex<Option<SceneSpec>>,
    power_override: Mutex<Option<Power>>,
    pub frames: AtomicU64,
    pub moving_frames: AtomicU64,
    pub rests: AtomicU64,
    pub at_rest: AtomicBool,
}

impl Link {
    fn power(&self) -> Power {
        self.power_override
            .lock()
            .ok()
            .and_then(|p| *p)
            .unwrap_or_else(read_power)
    }
}

/// The bounds of a scene's marks (a unit cube about the origin when it is empty): min and max corners.
pub fn bounds(spec: &SceneSpec) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    let mut grow = |p: [f32; 3]| {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    };
    for s in &spec.solids {
        let (a, b) = match s.shape {
            SolidForm::Box => (
                [
                    s.at[0] - s.size[0] / 2.0,
                    s.at[1] - s.size[1] / 2.0,
                    s.at[2] - s.size[2] / 2.0,
                ],
                [
                    s.at[0] + s.size[0] / 2.0,
                    s.at[1] + s.size[1] / 2.0,
                    s.at[2] + s.size[2] / 2.0,
                ],
            ),
            SolidForm::Sphere => {
                let r = s.size[0];
                (
                    [s.at[0] - r, s.at[1] - r, s.at[2] - r],
                    [s.at[0] + r, s.at[1] + r, s.at[2] + r],
                )
            }
            SolidForm::Cylinder => {
                let r = s.size[0];
                (
                    [s.at[0] - r, s.at[1], s.at[2] - r],
                    [s.at[0] + r, s.at[1] + s.size[1], s.at[2] + r],
                )
            }
        };
        grow(a);
        grow(b);
    }
    for seg in &spec.segments {
        grow(seg.a);
        grow(seg.b);
    }
    if lo[0] > hi[0] {
        return ([-0.5; 3], [0.5; 3]);
    }
    (lo, hi)
}

type Mat4 = [f32; 16];

fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    // column-major: out[c][r] = sum_k a[k][r] * b[c][k]
    let mut out = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            out[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    out
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt().max(1e-6);
    [a[0] / l, a[1] / l, a[2] / l]
}

fn look_at(eye: [f32; 3], center: [f32; 3]) -> Mat4 {
    let f = normalize(sub(center, eye));
    let s = normalize(cross(f, [0.0, 1.0, 0.0]));
    let u = cross(s, f);
    [
        s[0],
        u[0],
        -f[0],
        0.0,
        s[1],
        u[1],
        -f[1],
        0.0,
        s[2],
        u[2],
        -f[2],
        0.0,
        -dot(s, eye),
        -dot(u, eye),
        dot(f, eye),
        1.0,
    ]
}

/// A right-handed perspective onto wgpu's 0..1 depth.
fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y / 2.0).tan();
    let mut m = [0.0; 16];
    m[0] = f / aspect.max(1e-3);
    m[5] = f;
    m[10] = far / (near - far);
    m[11] = -1.0;
    m[14] = near * far / (near - far);
    m
}

/// The camera's view-projection for a scene's bounds at yaw, pitch and zoom, on a picture of `aspect`.
pub fn view_projection(
    bounds: ([f32; 3], [f32; 3]),
    yaw: f32,
    pitch: f32,
    zoom: f32,
    aspect: f32,
) -> Mat4 {
    let (lo, hi) = bounds;
    let center = [
        (lo[0] + hi[0]) / 2.0,
        (lo[1] + hi[1]) / 2.0,
        (lo[2] + hi[2]) / 2.0,
    ];
    let half = sub(hi, center);
    let radius = dot(half, half).sqrt().max(0.25);
    let distance = radius / (FOV_Y / 2.0).sin() * 1.08 / zoom.clamp(0.1, 10.0);
    let pitch = pitch.clamp(-1.45, 1.45);
    let eye = [
        center[0] + distance * pitch.cos() * yaw.sin(),
        center[1] + distance * pitch.sin(),
        center[2] + distance * pitch.cos() * yaw.cos(),
    ];
    let near = (distance - radius * 1.5).max(distance * 0.02);
    let far = distance + radius * 2.5;
    mul(
        &perspective(FOV_Y, aspect, near, far),
        &look_at(eye, center),
    )
}

/// The three meshes in one buffer: (position, normal) vertices, indices, and each mesh's index range.
/// The three unit meshes in one buffer.
pub struct Meshes {
    /// Position and normal.
    pub vertices: Vec<[f32; 6]>,
    pub indices: Vec<u32>,
    /// Each mesh's first index and index count: the cube, the sphere, the cylinder.
    pub ranges: [(u32, u32); 3],
}

pub fn meshes() -> Meshes {
    let mut v: Vec<[f32; 6]> = Vec::new();
    let mut i: Vec<u32> = Vec::new();
    // the cube: six faces, four vertices each, side 1 about the origin
    let start = i.len() as u32;
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        ([0.0, -1.0, 0.0], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    for (n, a, b) in faces {
        let base = v.len() as u32;
        for (sa, sb) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p = [
                0.5 * (n[0] + sa * a[0] + sb * b[0]),
                0.5 * (n[1] + sa * a[1] + sb * b[1]),
                0.5 * (n[2] + sa * a[2] + sb * b[2]),
            ];
            v.push([p[0], p[1], p[2], n[0], n[1], n[2]]);
        }
        // both windings are drawn (no culling), so either order is fine
        i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let cube = (start, i.len() as u32 - start);
    // the sphere: radius 1, 16 rings of 24
    let start = i.len() as u32;
    let (rings, segs) = (16u32, 24u32);
    let base = v.len() as u32;
    for r in 0..=rings {
        let phi = std::f32::consts::PI * r as f32 / rings as f32;
        for s in 0..=segs {
            let theta = std::f32::consts::TAU * s as f32 / segs as f32;
            let n = [phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin()];
            v.push([n[0], n[1], n[2], n[0], n[1], n[2]]);
        }
    }
    for r in 0..rings {
        for s in 0..segs {
            let a = base + r * (segs + 1) + s;
            let b = a + segs + 1;
            i.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    let sphere = (start, i.len() as u32 - start);
    // the cylinder: radius 1, from y 0 to 1, its side and two caps
    let start = i.len() as u32;
    let base = v.len() as u32;
    for s in 0..=segs {
        let theta = std::f32::consts::TAU * s as f32 / segs as f32;
        let (x, z) = (theta.cos(), theta.sin());
        v.push([x, 0.0, z, x, 0.0, z]);
        v.push([x, 1.0, z, x, 0.0, z]);
    }
    for s in 0..segs {
        let a = base + s * 2;
        i.extend([a, a + 1, a + 2, a + 2, a + 1, a + 3]);
    }
    for (y, ny) in [(0.0, -1.0), (1.0, 1.0)] {
        let center = v.len() as u32;
        v.push([0.0, y, 0.0, 0.0, ny, 0.0]);
        for s in 0..=segs {
            let theta = std::f32::consts::TAU * s as f32 / segs as f32;
            v.push([theta.cos(), y, theta.sin(), 0.0, ny, 0.0]);
        }
        for s in 0..segs {
            i.extend([center, center + 1 + s, center + 2 + s]);
        }
    }
    let cylinder = (start, i.len() as u32 - start);
    Meshes {
        vertices: v,
        indices: i,
        ranges: [cube, sphere, cylinder],
    }
}

const SHADER: &str = r#"
struct U {
    view_proj: mat4x4f,
    // xyz: toward the light; w: the ambient share
    light: vec4f,
};
@group(0) @binding(0) var<uniform> u: U;

struct SolidIn {
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) at: vec4f,
    @location(3) size: vec4f,
    @location(4) color: vec4f,
};
struct SolidOut {
    @builtin(position) clip: vec4f,
    @location(0) normal: vec3f,
    @location(1) color: vec4f,
};

@vertex
fn vs_solid(v: SolidIn) -> SolidOut {
    var out: SolidOut;
    let world = v.at.xyz + v.pos * v.size.xyz;
    out.clip = u.view_proj * vec4f(world, 1.0);
    out.normal = normalize(v.normal / max(v.size.xyz, vec3f(1e-4)));
    out.color = v.color;
    return out;
}

@fragment
fn fs_solid(o: SolidOut) -> @location(0) vec4f {
    let lit = max(dot(normalize(o.normal), normalize(u.light.xyz)), 0.0);
    let sky = 0.5 + 0.5 * normalize(o.normal).y;
    let shade = u.light.w * (0.75 + 0.25 * sky) + (1.0 - u.light.w) * lit;
    return vec4f(o.color.rgb * shade, 1.0);
}

struct LineIn {
    @location(0) pos: vec3f,
    @location(1) color: vec4f,
};
struct LineOut {
    @builtin(position) clip: vec4f,
    @location(0) color: vec4f,
};

@vertex
fn vs_line(v: LineIn) -> LineOut {
    var out: LineOut;
    out.clip = u.view_proj * vec4f(v.pos, 1.0);
    out.color = v.color;
    return out;
}

@fragment
fn fs_line(o: LineOut) -> @location(0) vec4f {
    return vec4f(o.color.rgb, 1.0);
}
"#;

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_ne_bytes()).collect()
}

struct Pipelines {
    solid: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
}

fn pipelines(device: &wgpu::Device, format: wgpu::TextureFormat) -> Pipelines {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("prims"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let depth = Some(wgpu::DepthStencilState {
        format: DEPTH,
        depth_write_enabled: Some(true),
        depth_compare: Some(wgpu::CompareFunction::Less),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    });
    let target = [Some(wgpu::ColorTargetState {
        format,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    })];
    // wgpu 30: a pipeline's vertex buffers are each `Option` (a gap is `None`).
    let solid_buffers = [
        Some(wgpu::VertexBufferLayout {
            array_stride: 24,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3],
        }),
        Some(wgpu::VertexBufferLayout {
            array_stride: 48,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![2 => Float32x4, 3 => Float32x4, 4 => Float32x4],
        }),
    ];
    let line_buffers = [Some(wgpu::VertexBufferLayout {
        array_stride: 28,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4],
    })];
    let make = |vs: &str, fs: &str, buffers: &[Option<wgpu::VertexBufferLayout>], topology| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("prims"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(vs),
                buffers,
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(fs),
                targets: &target,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology,
                ..Default::default()
            },
            depth_stencil: depth.clone(),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    };
    Pipelines {
        solid: make(
            "vs_solid",
            "fs_solid",
            &solid_buffers,
            wgpu::PrimitiveTopology::TriangleList,
        ),
        line: make(
            "vs_line",
            "fs_line",
            &line_buffers,
            wgpu::PrimitiveTopology::LineList,
        ),
    }
}

/// The instance floats of a scene's solids, grouped by mesh (box, sphere, cylinder), and each group's count.
pub fn instances(solids: &[Solid]) -> (Vec<f32>, [u32; 3]) {
    let mut out = Vec::with_capacity(solids.len().min(SOLIDS_MAX) * 12);
    let mut counts = [0u32; 3];
    for (k, shape) in [SolidForm::Box, SolidForm::Sphere, SolidForm::Cylinder]
        .into_iter()
        .enumerate()
    {
        for s in solids.iter().take(SOLIDS_MAX).filter(|s| s.shape == shape) {
            let size = match shape {
                SolidForm::Box => s.size,
                SolidForm::Sphere => [s.size[0]; 3],
                SolidForm::Cylinder => [s.size[0], s.size[1], s.size[0]],
            };
            out.extend([
                s.at[0], s.at[1], s.at[2], 0.0, size[0], size[1], size[2], 0.0,
            ]);
            out.extend(s.color);
            counts[k] += 1;
        }
    }
    (out, counts)
}

/// A scene's GPU half, rebuilt when the spec changes.
struct Geometry {
    instances: Option<wgpu::Buffer>,
    counts: [u32; 3],
    lines: Option<wgpu::Buffer>,
    line_vertices: u32,
}

/// A primitives scene: its pipelines, meshes, geometry, camera and rest rule.
pub struct PrimScene {
    pipes: Pipelines,
    mesh_vertices: wgpu::Buffer,
    mesh_indices: wgpu::Buffer,
    ranges: [(u32, u32); 3],
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    /// The line pipeline's own (an auto layout belongs to its one pipeline).
    bind_line: wgpu::BindGroup,
    geometry: Geometry,
    depth: Option<((u32, u32), wgpu::TextureView)>,
    spec: SceneSpec,
    bounds: ([f32; 3], [f32; 3]),
    link: Arc<Link>,
    input: Input,
    motion: Movement,
    yaw: f32,
    pitch: f32,
    zoom: f32,
    dragging: Option<[f32; 2]>,
    start: Option<f64>,
    last: Option<f64>,
    hover_until: f64,
}

fn geometry(device: &wgpu::Device, spec: &SceneSpec) -> Geometry {
    use wgpu::util::DeviceExt;
    let (floats, counts) = instances(&spec.solids);
    let instances = (!floats.is_empty()).then(|| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("prims instances"),
            contents: &bytes(&floats),
            usage: wgpu::BufferUsages::VERTEX,
        })
    });
    let mut line = Vec::new();
    for seg in spec.segments.iter().take(SEGMENTS_MAX) {
        for p in [seg.a, seg.b] {
            line.extend(p);
            line.extend(seg.color);
        }
    }
    let line_vertices = (line.len() / 7) as u32;
    let lines = (!line.is_empty()).then(|| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("prims lines"),
            contents: &bytes(&line),
            usage: wgpu::BufferUsages::VERTEX,
        })
    });
    Geometry {
        instances,
        counts,
        lines,
        line_vertices,
    }
}

impl PrimScene {
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        spec: SceneSpec,
        link: Arc<Link>,
        input: Input,
        motion: Movement,
    ) -> PrimScene {
        use wgpu::util::DeviceExt;
        let device = &gpu.device;
        let pipes = pipelines(device, format);
        let Meshes {
            vertices: verts,
            indices,
            ranges,
        } = meshes();
        let flat: Vec<f32> = verts.iter().flatten().copied().collect();
        let mesh_vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("prims meshes"),
            contents: &bytes(&flat),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_bytes: Vec<u8> = indices.iter().flat_map(|i| i.to_ne_bytes()).collect();
        let mesh_indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("prims indices"),
            contents: &index_bytes,
            usage: wgpu::BufferUsages::INDEX,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("prims uniforms"),
            size: 20 * 4,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_for = |pipeline: &wgpu::RenderPipeline| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("prims"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                }],
            })
        };
        let bind = bind_for(&pipes.solid);
        let bind_line = bind_for(&pipes.line);
        let geometry = geometry(device, &spec);
        let [yaw, pitch, zoom] = spec.camera;
        PrimScene {
            pipes,
            mesh_vertices,
            mesh_indices,
            ranges,
            uniforms,
            bind,
            bind_line,
            geometry,
            depth: None,
            bounds: bounds(&spec),
            spec,
            link,
            input,
            motion,
            yaw,
            pitch,
            zoom,
            dragging: None,
            start: None,
            last: None,
            hover_until: 0.0,
        }
    }

    fn take_input(&mut self, now: f64) -> bool {
        let mut touched = false;
        for event in self.input.take() {
            match event {
                Pointer::Down { at, .. } => self.dragging = Some(at),
                Pointer::Drag { at } => {
                    if let (Some(from), true) = (self.dragging, self.spec.orbit) {
                        self.yaw -= (at[0] - from[0]) * 0.008;
                        self.pitch = (self.pitch + (at[1] - from[1]) * 0.008).clamp(-1.45, 1.45);
                        touched = true;
                    }
                    self.dragging = Some(at);
                }
                Pointer::Up { .. } => self.dragging = None,
                Pointer::Scroll { delta, .. } if self.spec.orbit => {
                    self.zoom = (self.zoom * (1.0 - delta[1] * 0.002)).clamp(0.3, 5.0);
                    touched = true;
                }
                Pointer::Leave => {
                    self.hover_until = now + HOVER_S;
                    continue;
                }
                _ => {}
            }
            self.hover_until = f64::MAX;
        }
        touched
    }

    fn depth_view(
        &mut self,
        device: &wgpu::Device,
        size: (u32, u32),
        usage: wgpu::TextureUsages,
    ) -> wgpu::TextureView {
        if self.depth.as_ref().is_none_or(|(s, _)| *s != size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("prims depth"),
                size: wgpu::Extent3d {
                    width: size.0.max(1),
                    height: size.1.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.depth = Some((size, view));
        }
        self.depth.as_ref().expect("made above").1.clone()
    }

    fn encode(&mut self, f: &mut Frame<'_>) {
        let device = f.gpu.device.clone();
        let aspect = f.size.0 as f32 / f.size.1.max(1) as f32;
        let vp = view_projection(self.bounds, self.yaw, self.pitch, self.zoom, aspect);
        let light = normalize([0.45, 0.85, 0.35]);
        let mut u = Vec::with_capacity(20);
        u.extend(vp);
        u.extend([light[0], light[1], light[2], 0.32]);
        f.gpu.queue.write_buffer(&self.uniforms, 0, &bytes(&u));
        // Cleared on load and discarded on store, so memoryless where the GPU keeps it in tile memory
        let depth = self.depth_view(&device, f.size, f.gpu.discarded_attachment());
        let [r, g, b, _] = self.spec.ground;
        let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("prims"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: f64::from(r),
                        g: f64::from(g),
                        b: f64::from(b),
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.bind, &[]);
        if let Some(instances) = &self.geometry.instances {
            pass.set_pipeline(&self.pipes.solid);
            pass.set_vertex_buffer(0, self.mesh_vertices.slice(..));
            pass.set_vertex_buffer(1, instances.slice(..));
            pass.set_index_buffer(self.mesh_indices.slice(..), wgpu::IndexFormat::Uint32);
            let mut first = 0u32;
            for (k, &(start, count)) in self.ranges.iter().enumerate() {
                let n = self.geometry.counts[k];
                if n > 0 {
                    pass.draw_indexed(start..start + count, 0, first..first + n);
                }
                first += n;
            }
        }
        if let Some(lines) = &self.geometry.lines {
            pass.set_pipeline(&self.pipes.line);
            pass.set_bind_group(0, &self.bind_line, &[]);
            pass.set_vertex_buffer(0, lines.slice(..));
            pass.draw(0..self.geometry.line_vertices, 0..1);
        }
    }

    fn rest(&mut self) -> Wake {
        self.last = None;
        if !self.link.at_rest.swap(true, Relaxed) {
            self.link.rests.fetch_add(1, Relaxed);
        }
        Wake::Idle
    }
}

impl Scene3d for PrimScene {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let now = f.now;
        let start = *self.start.get_or_insert(now);
        self.link.frames.fetch_add(1, Relaxed);
        if let Some(spec) = self.link.spec.lock().ok().and_then(|mut s| s.take()) {
            self.geometry = geometry(&f.gpu.device, &spec);
            self.bounds = bounds(&spec);
            self.spec = spec;
        }
        self.take_input(now);
        // the low-power rule: hot or in Low Power Mode the spin stops, the picture holds
        let calm = matches!(rule(self.link.power()), PowerCap::Drop(_));
        let spinning = self.spec.spin != 0.0
            && calm
            && self
                .motion
                .plays(now < start + PLAY_S || now < self.hover_until);
        if spinning {
            let dt = self.last.map_or(0.0, |l| (now - l).clamp(0.0, 0.1)) as f32;
            self.yaw += self.spec.spin * dt;
        }
        self.encode(f);
        if spinning || self.dragging.is_some() {
            self.link.at_rest.store(false, Relaxed);
            self.link.moving_frames.fetch_add(1, Relaxed);
            self.last = Some(now);
            if spinning {
                return Wake::Frame;
            }
            // a drag: the next event wakes the next frame
            self.last = None;
            return Wake::Idle;
        }
        self.rest()
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        let fresh = PrimScene::new(
            gpu,
            format,
            self.spec.clone(),
            self.link.clone(),
            self.input.clone(),
            self.motion,
        );
        let (yaw, pitch, zoom) = (self.yaw, self.pitch, self.zoom);
        *self = fresh;
        self.yaw = yaw;
        self.pitch = pitch;
        self.zoom = zoom;
        true
    }
}

/// A scene in a window: its surface, its pointer route and the link to its scene.
pub struct PrimView {
    surface: View3d,
    link: Arc<Link>,
    _input: Input,
}

impl PrimView {
    /// Opens a scene view in `window` on the shared `gpu` (main thread, outside a frame).
    pub fn open(
        window: &mut Window,
        gpu: Arc<Gpu>,
        spec: SceneSpec,
        motion: Movement,
    ) -> Result<PrimView, String> {
        let link = Arc::new(Link::default());
        let input = Input::with(Routing {
            hover: spec.spin != 0.0,
            scroll: spec.orbit,
        });
        let (scene_link, scene_input) = (link.clone(), input.clone());
        let options = Options {
            name: "prims".into(),
            max_fps: Some(60.0),
            ..Options::default()
        };
        let surface = View3d::open_with(window, gpu, options, move |gpu, format| {
            PrimScene::new(gpu, format, spec, scene_link, scene_input, motion)
        })
        .map_err(|e| e.to_string())?;
        surface
            .route_input(window, &input)
            .map_err(|e| e.to_string())?;
        Ok(PrimView {
            surface,
            link,
            _input: input,
        })
    }

    pub fn element(&self, id: impl Into<ElementId>, name: impl Into<Name>) -> Node {
        self.surface.clipped_element(id, name)
    }

    /// A new scene (its script's state changed): one frame with it.
    pub fn set_spec(&self, spec: SceneSpec) {
        if let Ok(mut held) = self.link.spec.lock() {
            *held = Some(spec);
        }
        self.surface.request_frame();
    }

    pub fn set_power_override(&self, power: Option<Power>) {
        if let Ok(mut held) = self.link.power_override.lock() {
            *held = power;
        }
    }

    pub fn link(&self) -> &Arc<Link> {
        &self.link
    }

    pub fn laid_out(&self) -> u64 {
        self.surface.laid_out()
    }

    pub fn hide(&self) {
        self.surface.hide();
    }

    pub fn shown(&self) -> bool {
        self.surface.shown()
    }

    pub fn stats(&self) -> Stats {
        self.surface.stats()
    }

    pub fn remove(self, window: &mut Window) {
        self.surface.remove(window);
    }
}

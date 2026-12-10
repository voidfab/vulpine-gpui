//! The show's 3D scene: a low-poly fox, modelled here in code (CC0, written for this kit: no model file), lit or not,
//! and framed to its own silhouette at every size and pose.
//!
//! a host's 3D fox is out of reach (it depends on this kit), so the fox is the kit's own: ellipsoids and
//! cones, flat shaded. Every frame the camera fits the model's posed points to the view ([`fit`]): the projected box
//! centred and its larger side at [`FIT`] of the view's, so the model is centred and neither tiny nor cropped at any
//! aspect. `Look::Off` draws the albedo only (lighting off); `Look::On` lights it with a warm key, a sky and ground
//! fill and a cool rim. The ground is the known colour [`GROUND`], which the framing check (`checks::Silhouette`)
//! reads the silhouette against.
//!
//! No copy ever: the mesh goes up through a buffer mapped at creation, the uniforms through `write_buffer` (a buffer
//! copy, which copywatch does not count as a picture copy), and the MSAA and depth targets are render attachments.
//! The surface3d row's `top` case holds it to 0 picture copies.

#![allow(dead_code)]

use vulpine_gpui_surface::wgpu::{self, util::DeviceExt};
use vulpine_gpui_surface::{Frame, Gpu, Scene3d, Wake};

/// The views' ground, a known colour (sRGB bytes).
pub const GROUND: [u8; 3] = [0x10, 0x1a, 0x30];
/// The projected model's larger side, as a share of the view's matching side.
pub const FIT: f32 = 0.72;
/// Vertical field of view, radians.
const FOVY: f32 = std::f32::consts::FRAC_PI_6;
/// The camera's direction from the model (slightly above, from its side).
const VIEW_DIR: [f32; 3] = [0.0, 0.30, 1.0];
const SAMPLES: u32 = 4;
const FLOATS: usize = 9;
const UNIFORM_FLOATS: usize = 44;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// Lighting off: the albedo only.
    Off,
    /// Lighting on: key, fill and rim.
    On,
}

impl Look {
    pub fn word(self) -> &'static str {
        match self {
            Look::Off => "lighting off",
            Look::On => "lighting on",
        }
    }
}

/// A planted framing fault (the canaries only): the camera's target moved by a share of the view, its distance
/// scaled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plant {
    pub shift: [f32; 2],
    pub zoom: f32,
}

impl Plant {
    pub const NONE: Plant = Plant {
        shift: [0.0, 0.0],
        zoom: 1.0,
    };
}

// ---------------------------------------------------------------- vectors

type V3 = [f32; 3];

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-6);
    mul(a, 1.0 / l)
}
fn lerp(a: V3, b: V3, t: f32) -> V3 {
    add(a, mul(sub(b, a), t))
}
fn hex(c: u32) -> V3 {
    [
        ((c >> 16) & 0xff) as f32 / 255.0,
        ((c >> 8) & 0xff) as f32 / 255.0,
        (c & 0xff) as f32 / 255.0,
    ]
}

// ---------------------------------------------------------------- the model

/// The fox's triangles (position, flat normal, colour; 9 floats a vertex), centred on its box's centre.
pub struct Mesh {
    pub verts: Vec<f32>,
    /// The distinct positions, for the camera's fit.
    pub points: Vec<V3>,
}

#[derive(Default)]
struct Builder {
    tris: Vec<(V3, V3, V3, V3)>,
}

impl Builder {
    /// One triangle, its normal turned away from `inside`.
    fn tri(&mut self, a: V3, b: V3, c: V3, inside: V3, color: V3) {
        let n = norm(cross(sub(b, a), sub(c, a)));
        let centroid = mul(add(add(a, b), c), 1.0 / 3.0);
        if dot(n, sub(centroid, inside)) < 0.0 {
            self.tris.push((a, c, b, color));
        } else {
            self.tris.push((a, b, c, color));
        }
    }

    /// An ellipsoid at `c` with radii `r`, tilted `tilt` radians about z.
    fn ellipsoid(&mut self, c: V3, r: V3, tilt: f32, color: u32, rings: u32, segs: u32) {
        let (s, co) = tilt.sin_cos();
        let at = |ring: u32, seg: u32| {
            let phi = std::f32::consts::PI * ring as f32 / rings as f32;
            let theta = std::f32::consts::TAU * seg as f32 / segs as f32;
            let p = [
                r[0] * phi.sin() * theta.cos(),
                r[1] * phi.cos(),
                r[2] * phi.sin() * theta.sin(),
            ];
            add(c, [p[0] * co - p[1] * s, p[0] * s + p[1] * co, p[2]])
        };
        let color = hex(color);
        for ring in 0..rings {
            for seg in 0..segs {
                let (a, b) = (at(ring, seg), at(ring, seg + 1));
                let (d, e) = (at(ring + 1, seg), at(ring + 1, seg + 1));
                if ring > 0 {
                    self.tri(a, b, d, c, color);
                }
                if ring + 1 < rings {
                    self.tri(b, e, d, c, color);
                }
            }
        }
    }

    /// A frustum from `a` (radius `ra`) to `b` (radius `rb`; 0 is a cone), capped.
    fn frustum(&mut self, a: V3, b: V3, ra: f32, rb: f32, color: u32, segs: u32) {
        let axis = norm(sub(b, a));
        let helper = if axis[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let u = norm(cross(axis, helper));
        let v = cross(axis, u);
        let ring = |c: V3, r: f32, i: u32| {
            let t = std::f32::consts::TAU * i as f32 / segs as f32;
            add(c, add(mul(u, r * t.cos()), mul(v, r * t.sin())))
        };
        let mid = lerp(a, b, 0.5);
        let color = hex(color);
        for i in 0..segs {
            let (p0, p1) = (ring(a, ra, i), ring(a, ra, i + 1));
            let (q0, q1) = (ring(b, rb, i), ring(b, rb, i + 1));
            self.tri(p0, p1, q0, mid, color);
            if rb > 0.0 {
                self.tri(p1, q1, q0, mid, color);
                self.tri(b, q0, q1, mid, color);
            }
            self.tri(a, p0, p1, mid, color);
        }
    }

    fn mesh(self) -> Mesh {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for (a, b, c, _) in &self.tris {
            for p in [a, b, c] {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        let centre = mul(add(lo, hi), 0.5);
        let mut verts = Vec::with_capacity(self.tris.len() * 3 * FLOATS);
        let mut points: Vec<V3> = Vec::new();
        for (a, b, c, color) in &self.tris {
            let n = norm(cross(sub(*b, *a), sub(*c, *a)));
            for p in [a, b, c] {
                let q = sub(*p, centre);
                verts.extend(q);
                verts.extend(n);
                verts.extend(*color);
                points.push(q);
            }
        }
        points.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        points.dedup_by(|a, b| sub(*a, *b).iter().all(|d| d.abs() < 1e-4));
        Mesh { verts, points }
    }
}

const ORANGE: u32 = 0xe8772e;
const CREAM: u32 = 0xf5e8d2;
const DARK: u32 = 0x2a1c18;
const INK: u32 = 0x0d0d10;

/// The fox, facing +x, standing on y = 0.
pub fn fox() -> Mesh {
    let mut b = Builder::default();
    b.ellipsoid([0.0, 0.62, 0.0], [0.62, 0.30, 0.30], 0.0, ORANGE, 8, 12);
    b.ellipsoid([0.45, 0.60, 0.0], [0.22, 0.26, 0.24], 0.0, CREAM, 6, 10);
    b.frustum([0.45, 0.72, 0.0], [0.72, 0.95, 0.0], 0.18, 0.16, ORANGE, 10);
    b.ellipsoid([0.78, 1.02, 0.0], [0.25, 0.22, 0.23], 0.0, ORANGE, 7, 12);
    b.ellipsoid([0.86, 0.95, 0.0], [0.18, 0.13, 0.20], 0.0, CREAM, 6, 10);
    b.frustum([0.95, 0.98, 0.0], [1.30, 0.93, 0.0], 0.11, 0.0, CREAM, 10);
    b.ellipsoid([1.29, 0.93, 0.0], [0.045, 0.045, 0.045], 0.0, INK, 4, 6);
    for z in [-0.11f32, 0.11] {
        b.ellipsoid([1.00, 1.07, z], [0.035, 0.035, 0.035], 0.0, INK, 4, 6);
        let base = [0.74, 1.16, z * 1.1];
        let tip = [0.70, 1.46, z * 1.8];
        let mid = lerp(base, tip, 0.7);
        b.frustum(base, mid, 0.09, 0.03, ORANGE, 8);
        b.frustum(mid, tip, 0.03, 0.0, DARK, 8);
    }
    for (x, z) in [
        (0.38f32, 0.15f32),
        (0.38, -0.15),
        (-0.38, 0.15),
        (-0.38, -0.15),
    ] {
        b.frustum([x, 0.48, z], [x, 0.04, z], 0.07, 0.055, DARK, 8);
        b.ellipsoid([x + 0.04, 0.03, z], [0.08, 0.035, 0.06], 0.0, DARK, 4, 8);
    }
    b.ellipsoid([-0.85, 0.70, 0.0], [0.45, 0.17, 0.17], -0.35, ORANGE, 7, 12);
    b.ellipsoid([-1.23, 0.84, 0.0], [0.15, 0.12, 0.12], -0.35, CREAM, 5, 10);
    b.mesh()
}

// ---------------------------------------------------------------- the camera

/// The pose at time `t`: a slow sway about the vertical, three-quarters to the viewer.
pub fn yaw_at(t: f64) -> f32 {
    0.55 + 0.45 * (0.9 * t).sin() as f32
}

fn rotate_y(p: V3, yaw: f32) -> V3 {
    let (s, c) = yaw.sin_cos();
    [p[0] * c + p[2] * s, p[1], -p[0] * s + p[2] * c]
}

/// The camera that frames `points` posed by `yaw` in a view of `aspect` (width / height): (eye, target), with the
/// projected box centred and its larger side at [`FIT`] of the view.
pub fn fit(points: &[V3], yaw: f32, aspect: f32, plant: Plant) -> (V3, V3) {
    let dir = norm(VIEW_DIR);
    let f = mul(dir, -1.0);
    let right = norm(cross(f, [0.0, 1.0, 0.0]));
    let up = cross(right, f);
    let tan_v = (FOVY / 2.0).tan();
    let tan_h = tan_v * aspect;
    let posed: Vec<V3> = points.iter().map(|p| rotate_y(*p, yaw)).collect();
    let radius = posed
        .iter()
        .map(|p| dot(*p, *p).sqrt())
        .fold(0.0f32, f32::max);
    // the projected box at distance d from target t: (x0, x1, y0, y1) in NDC
    let project = |t: V3, d: f32| {
        let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in &posed {
            let q = sub(*p, t);
            let z = dot(q, f) + d;
            let x = dot(q, right) / (z * tan_h);
            let y = dot(q, up) / (z * tan_v);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
        }
        (x0, x1, y0, y1)
    };
    let mut target = [0.0, 0.0, 0.0];
    let mut d = radius * 3.0;
    for _ in 0..4 {
        // the distance whose box's larger half-extent is FIT
        let (mut near, mut far) = (radius * 1.05, radius * 60.0);
        for _ in 0..28 {
            let mid = 0.5 * (near + far);
            let (x0, x1, y0, y1) = project(target, mid);
            let half = ((x1 - x0) / 2.0).max((y1 - y0) / 2.0);
            if half > FIT {
                near = mid;
            } else {
                far = mid;
            }
        }
        d = far;
        let (x0, x1, y0, y1) = project(target, d);
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        target = add(
            target,
            add(mul(right, cx * d * tan_h), mul(up, cy * d * tan_v)),
        );
    }
    let target = add(
        target,
        add(
            mul(right, -plant.shift[0] * 2.0 * d * tan_h),
            mul(up, plant.shift[1] * 2.0 * d * tan_v),
        ),
    );
    let eye = add(target, mul(dir, d * plant.zoom));
    (eye, target)
}

type M4 = [f32; 16];

/// Column-major.
fn perspective(aspect: f32, near: f32, far: f32) -> M4 {
    let f = 1.0 / (FOVY / 2.0).tan();
    let mut m = [0.0; 16];
    m[0] = f / aspect;
    m[5] = f;
    m[10] = far / (near - far);
    m[11] = -1.0;
    m[14] = near * far / (near - far);
    m
}

fn look_at(eye: V3, target: V3) -> M4 {
    let f = norm(sub(target, eye));
    let s = norm(cross(f, [0.0, 1.0, 0.0]));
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

fn mat_mul(a: &M4, b: &M4) -> M4 {
    let mut m = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            m[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    m
}

fn yaw_matrix(yaw: f32) -> M4 {
    let (s, c) = yaw.sin_cos();
    [
        c, 0.0, -s, 0.0, 0.0, 1.0, 0.0, 0.0, s, 0.0, c, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]
}

// ---------------------------------------------------------------- the renderer

const SHADER: &str = r#"
struct U {
    view_proj: mat4x4<f32>,
    model: mat4x4<f32>,
    eye: vec4<f32>,
    light: vec4<f32>,
    params: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: U;

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) n: vec3<f32>,
    @location(1) c: vec3<f32>,
    @location(2) w: vec3<f32>,
};

@vertex
fn vs(@location(0) pos: vec3<f32>, @location(1) nrm: vec3<f32>, @location(2) col: vec3<f32>) -> VOut {
    var o: VOut;
    let w = u.model * vec4<f32>(pos, 1.0);
    o.w = w.xyz;
    o.n = (u.model * vec4<f32>(nrm, 0.0)).xyz;
    o.c = col;
    o.clip = u.view_proj * w;
    return o;
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
    if (u.params.x < 0.5) {
        return vec4<f32>(i.c, 1.0);
    }
    let n = normalize(i.n);
    let l = normalize(u.light.xyz);
    let v = normalize(u.eye.xyz - i.w);
    let key = max(dot(n, l), 0.0) * vec3<f32>(1.0, 0.90, 0.76);
    let sky = mix(vec3<f32>(0.20, 0.16, 0.22), vec3<f32>(0.42, 0.50, 0.70), n.y * 0.5 + 0.5);
    let rim = pow(1.0 - max(dot(n, v), 0.0), 3.0) * vec3<f32>(0.35, 0.55, 0.95);
    let lit = i.c * (sky + key * 0.95) + rim * 0.7;
    return vec4<f32>(lit / (vec3<f32>(1.0) + lit * 0.18), 1.0);
}
"#;

struct Targets {
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
}

/// The fox's GPU half: its pipeline, mesh, uniforms and the MSAA and depth targets of the current size.
pub struct Renderer {
    pipeline: wgpu::RenderPipeline,
    vbuf: wgpu::Buffer,
    count: u32,
    ubuf: wgpu::Buffer,
    bind: wgpu::BindGroup,
    format: wgpu::TextureFormat,
    targets: Option<Targets>,
    points: Vec<V3>,
}

impl Renderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Renderer {
        let mesh = fox();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("show fox"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("show fox"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: (FLOATS * 4) as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLES,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        });
        let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("show fox mesh"),
            contents: &bytes(&mesh.verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ubuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("show fox uniforms"),
            size: (UNIFORM_FLOATS * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("show fox"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: ubuf.as_entire_binding(),
            }],
        });
        Renderer {
            pipeline,
            count: (mesh.verts.len() / FLOATS) as u32,
            vbuf,
            ubuf,
            bind,
            format,
            targets: None,
            points: mesh.points,
        }
    }

    fn targets(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let make = |format, label| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0.max(1),
                        height: size.1.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        self.targets = Some(Targets {
            size,
            color: make(self.format, "show fox msaa"),
            depth: make(wgpu::TextureFormat::Depth32Float, "show fox depth"),
        });
    }

    /// Encodes one frame of the fox at time `t` into `target` (`size` pixels).
    #[allow(clippy::too_many_arguments)]
    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        look: Look,
        t: f64,
        plant: Plant,
    ) {
        self.targets(device, size);
        let aspect = size.0.max(1) as f32 / size.1.max(1) as f32;
        let yaw = yaw_at(t);
        let (eye, at) = fit(&self.points, yaw, aspect, plant);
        let dist = dot(sub(eye, at), sub(eye, at)).sqrt();
        let proj = perspective(aspect, (dist * 0.2).max(0.01), dist * 4.0);
        let view_proj = mat_mul(&proj, &look_at(eye, at));
        let mut u = Vec::with_capacity(UNIFORM_FLOATS);
        u.extend(view_proj);
        u.extend(yaw_matrix(yaw));
        u.extend([eye[0], eye[1], eye[2], 1.0]);
        u.extend([0.55, 0.85, 0.65, 0.0]);
        u.extend([if look == Look::On { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0]);
        queue.write_buffer(&self.ubuf, 0, &bytes(&u));
        let ground = wgpu::Color {
            r: f64::from(GROUND[0]) / 255.0,
            g: f64::from(GROUND[1]) / 255.0,
            b: f64::from(GROUND[2]) / 255.0,
            a: 1.0,
        };
        let targets = self.targets.as_ref().expect("made above");
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("show fox"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &targets.color,
                depth_slice: None,
                resolve_target: Some(target),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(ground),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &targets.depth,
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
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, self.vbuf.slice(..));
        pass.draw(0..self.count, 0..1);
    }
}

fn bytes(f: &[f32]) -> Vec<u8> {
    f.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// Draws the fox into a `size` RGBA picture and reads it back, row by row from the top (the framing check).
pub fn render_offscreen(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut Renderer,
    size: (u32, u32),
    look: Look,
    t: f64,
    plant: Plant,
) -> Result<Vec<u8>, String> {
    let (w, h) = size;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("show fox capture"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let row = w * 4;
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("show fox readback"),
        size: u64::from(padded) * u64::from(h),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("show fox capture"),
    });
    renderer.encode(device, queue, &mut encoder, &view, size, look, t, plant);
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| format!("poll: {e}"))?;
    let mut out = vec![0u8; (row * h) as usize];
    {
        let mapped = readback
            .slice(..)
            .get_mapped_range()
            .map_err(|e| format!("readback: {e:?}"))?;
        for y in 0..h as usize {
            let at = y * padded as usize;
            out[y * row as usize..(y + 1) * row as usize]
                .copy_from_slice(&mapped[at..at + row as usize]);
        }
    }
    readback.unmap();
    Ok(out)
}

// ---------------------------------------------------------------- the scene

/// The fox as a surface3d scene: every frame while it sways (`Wake::Frame`), or one frame per size and then rest.
pub struct FoxScene {
    renderer: Renderer,
    look: Look,
    rest: bool,
    /// The phase offset (the two views sway apart).
    phase: f64,
}

impl FoxScene {
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        look: Look,
        rest: bool,
        phase: f64,
    ) -> FoxScene {
        FoxScene {
            renderer: Renderer::new(&gpu.device, format),
            look,
            rest,
            phase,
        }
    }

    /// Draws one frame into the view; the caller says what comes next.
    pub fn paint(&mut self, f: &mut Frame<'_>) {
        self.renderer.encode(
            &f.gpu.device,
            &f.gpu.queue,
            f.encoder,
            f.target,
            f.size,
            self.look,
            if self.rest { 0.0 } else { f.now + self.phase },
            Plant::NONE,
        );
    }

    pub fn rebuild_on(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) {
        self.renderer = Renderer::new(&gpu.device, format);
    }
}

impl Scene3d for FoxScene {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        self.paint(f);
        if self.rest {
            Wake::Idle
        } else {
            Wake::Frame
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        self.rebuild_on(gpu, format);
        true
    }
}

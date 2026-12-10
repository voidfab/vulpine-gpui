//! The model on the device: the lit pipelines, the upload and the frame.

use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::Instant;

use super::play::{Animator, Player};
use super::{prepare, Control, Materials, Prepared, Source, TextureBudget, SPIN_S};
use crate::glb::{Alpha, Material};
use vulpine_gpui_scene3d::camera::centering_pan;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake};

const SAMPLES: u32 = 4;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const FOV_Y: f32 = 0.70;
/// The clear color, display bytes (the showcase's ground).
pub const GROUND: [f32; 4] = [0.055, 0.063, 0.082, 1.0];
/// The camera's start: yaw and pitch, radians.
pub(super) const YAW: f32 = 0.6;
pub(super) const PITCH: f32 = 0.3;
const CAMERA_FLOATS: usize = 40;
const MATERIAL_FLOATS: usize = 20;

struct Pipes {
    opaque: wgpu::RenderPipeline,
    blend: wgpu::RenderPipeline,
    material_layout: wgpu::BindGroupLayout,
    camera_bind: wgpu::BindGroup,
    camera: wgpu::Buffer,
    sampler: wgpu::Sampler,
    white: wgpu::Texture,
    flat: wgpu::Texture,
}

struct Model {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    draws: Vec<(u32, u32, usize)>,
    binds: Vec<wgpu::BindGroup>,
    blend: Vec<bool>,
    frame: ([f32; 3], f32),
    motion: Option<Motion>,
}

/// A posed model's CPU half: its rig, its vertices as last posed and the bytes the upload reuses.
struct Motion {
    animator: Animator,
    vertices: Vec<[f32; 8]>,
    bytes: Vec<u8>,
    /// The clip and time last posed.
    posed: Option<(usize, f32)>,
}

/// A static glTF model as a scene (see the module's doc).
pub struct MeshyScene {
    source: Source,
    budget: TextureBudget,
    control: Arc<Control>,
    format: wgpu::TextureFormat,
    pipes: Pipes,
    model: Option<Model>,
    loaded: bool,
    targets: Option<((u32, u32), wgpu::TextureView, wgpu::TextureView)>,
    spin_start: Option<f64>,
    player: Player,
}

impl MeshyScene {
    /// A scene for `source` on `gpu`, drawing into `format`. Only its pipelines are made here; the model is read
    /// and uploaded by its first frame (on the view's producer thread).
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        source: Source,
        budget: TextureBudget,
        control: Arc<Control>,
    ) -> MeshyScene {
        MeshyScene {
            source,
            budget,
            control,
            format,
            pipes: pipes(gpu, format),
            model: None,
            loaded: false,
            targets: None,
            spin_start: None,
            player: Player::default(),
        }
    }

    fn load(&mut self, gpu: &Gpu) {
        self.loaded = true;
        let report = prepare(&self.source, self.budget).map(|prepared| {
            let start = Instant::now();
            let (model, mut info) = upload(gpu, &self.pipes, prepared);
            info.upload_ms = start.elapsed().as_secs_f64() * 1e3;
            self.model = Some(model);
            info
        });
        if let Err(why) = &report {
            eprintln!("surface3d meshy: {why}");
        }
        self.control.set_report(report);
    }

    /// Steps the clip and poses the model when its time moved; true while it plays.
    fn animate(&mut self, gpu: &Gpu, now: f64) -> bool {
        let restart = self.control.take_restart();
        let Some(model) = &mut self.model else {
            return false;
        };
        let Some(motion) = &mut model.motion else {
            return false;
        };
        let clips = motion.animator.rig().clips.len();
        if clips == 0 {
            return false;
        }
        let clip = self.control.clip().min(clips - 1);
        if motion.posed.is_some_and(|(c, _)| c != clip) {
            self.player.reset();
        }
        let duration = motion.animator.rig().clips[clip].duration;
        let step = self
            .player
            .step(now, self.control.playback(), restart, duration);
        if step.finished {
            self.control.pause();
        }
        self.control.set_clip_time(step.t);
        if motion.posed != Some((clip, step.t)) {
            let start = Instant::now();
            motion
                .animator
                .write(Some((clip, step.t)), &mut motion.vertices);
            motion.bytes.clear();
            motion.bytes.extend(
                motion
                    .vertices
                    .iter()
                    .flatten()
                    .flat_map(|f| f.to_le_bytes()),
            );
            gpu.queue.write_buffer(&model.vertices, 0, &motion.bytes);
            motion.posed = Some((clip, step.t));
            self.control
                .pose_us
                .store(start.elapsed().as_micros() as u64, Relaxed);
            self.control.posed.fetch_add(1, Relaxed);
        }
        step.moving
    }

    fn targets(&mut self, gpu: &Gpu, size: (u32, u32)) -> (wgpu::TextureView, wgpu::TextureView) {
        if self.targets.as_ref().is_none_or(|(s, _, _)| *s != size) {
            let make = |label, format| {
                gpu.device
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
                        usage: gpu.discarded_attachment(),
                        view_formats: &[],
                    })
                    .create_view(&wgpu::TextureViewDescriptor::default())
            };
            self.targets = Some((
                size,
                make("meshy msaa", self.format),
                make("meshy depth", DEPTH),
            ));
        }
        let (_, color, depth) = self.targets.as_ref().expect("made above");
        (color.clone(), depth.clone())
    }

    fn encode(&mut self, f: &mut Frame<'_>, yaw: f32) {
        let (color, depth) = self.targets(f.gpu, f.size);
        let aspect = f.size.0 as f32 / f.size.1.max(1) as f32;
        let frame = self.model.as_ref().map_or(([0.0; 3], 1.0), |m| m.frame);
        let camera = camera_floats(
            frame,
            yaw,
            PITCH,
            aspect,
            !self.format.is_srgb() && !self.control.light(),
            self.control.look() == Materials::File,
            [
                self.control.emissive_scale(),
                f32::from(u8::from(self.control.light())),
            ],
        );
        let camera = zoomed(camera, self.control.zoom());
        f.gpu
            .queue
            .write_buffer(&self.pipes.camera, 0, &bytes(&camera));
        let [r, g, b, a] = if self.control.transparent_ground() {
            [0.0; 4]
        } else {
            GROUND.map(f64::from)
        };
        let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("meshy"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color,
                depth_slice: None,
                resolve_target: Some(f.target),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                    store: wgpu::StoreOp::Discard,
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
        let Some(model) = &self.model else { return };
        pass.set_bind_group(0, &self.pipes.camera_bind, &[]);
        pass.set_vertex_buffer(0, model.vertices.slice(..));
        pass.set_index_buffer(model.indices.slice(..), wgpu::IndexFormat::Uint32);
        for &(first, count, material) in &model.draws {
            let pipeline = if model.blend[material] {
                &self.pipes.blend
            } else {
                &self.pipes.opaque
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, &model.binds[material], &[]);
            pass.draw_indexed(first..first + count, 0, 0..1);
        }
    }
}

impl Scene3d for MeshyScene {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        if let Some(source) = self.control.take_swap() {
            self.source = source;
            self.model = None;
            self.loaded = false;
            self.player.reset();
        }
        if !self.loaded {
            self.load(f.gpu);
        }
        let now = f.now;
        if self.control.take_spin() {
            self.spin_start = Some(now);
        }
        let playing = self.animate(f.gpu, now);
        let turn = self
            .spin_start
            .map(|s| ((now - s) / SPIN_S).clamp(0.0, 1.0));
        let yaw = yaw_at(self.control.turn(), turn);
        self.encode(f, yaw);
        self.control.frames.fetch_add(1, Relaxed);
        if playing || turn.is_some_and(|t| t < 1.0) {
            self.control.at_rest.store(false, Relaxed);
            return Wake::Frame;
        }
        if turn.is_some_and(|t| t >= 1.0) {
            self.spin_start = None;
        }
        if !self.control.at_rest.swap(true, Relaxed) {
            self.control.rests.fetch_add(1, Relaxed);
        }
        Wake::Idle
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        *self = MeshyScene::new(
            gpu,
            format,
            self.source.clone(),
            self.budget,
            self.control.clone(),
        );
        true
    }
}

/// The camera's view-projection with clip x and y scaled by `zoom` about the view's center (a narrower field of view:
/// the eye, its depth range and the centering stay as they are).
fn zoomed(mut camera: [f32; CAMERA_FLOATS], zoom: f32) -> [f32; CAMERA_FLOATS] {
    if zoom != 1.0 {
        for column in 0..4 {
            camera[column * 4] *= zoom;
            camera[column * 4 + 1] *= zoom;
        }
    }
    camera
}

/// The camera's yaw for a turn past the start (`Control::set_turn`) and a spin's progress (0..1, or none): the starting
/// yaw plus both. No turn and no spin is the starting yaw exactly, the yaw every frame had before the turn existed.
pub(super) fn yaw_at(turn: f32, spin: Option<f64>) -> f32 {
    YAW + turn + spin.map_or(0.0, |t| std::f32::consts::TAU * smooth(t as f32))
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

// ------------------------------------------------------------------------------------------------- the camera

type Mat4 = [f32; 16];

fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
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

/// The camera orbiting the bounding sphere `frame` at `yaw`/`pitch`: its distance, eye, and forward, right and up.
struct Orbit {
    distance: f32,
    eye: [f32; 3],
    forward: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
}

fn orbit(frame: ([f32; 3], f32), yaw: f32, pitch: f32) -> Orbit {
    let (center, radius) = (frame.0, frame.1.max(1e-3));
    let distance = radius / (FOV_Y / 2.0).sin() * 1.05;
    let eye = [
        center[0] + distance * pitch.cos() * yaw.sin(),
        center[1] + distance * pitch.sin(),
        center[2] + distance * pitch.cos() * yaw.cos(),
    ];
    let forward = normalize(sub(center, eye));
    let right = normalize(cross(forward, [0.0, 1.0, 0.0]));
    let up = cross(right, forward);
    Orbit {
        distance,
        eye,
        forward,
        right,
        up,
    }
}

/// `frame`'s center moved across the starting view (its right and up) so the model's `points` sit on the view's center,
/// not only their bounding sphere's: a lopsided model (a pair side by side, a tail) seen in perspective from the
/// starting yaw and pitch otherwise draws off center. The radius is kept, so the model's size on the view is too.
pub(super) fn centered(frame: ([f32; 3], f32), points: &[[f32; 3]]) -> ([f32; 3], f32) {
    let o = orbit(frame, YAW, PITCH);
    let dx = centering_pan(points, o.eye, o.forward, o.right);
    let dy = centering_pan(points, o.eye, o.forward, o.up);
    let c = frame.0;
    let center = [
        c[0] + o.right[0] * dx + o.up[0] * dy,
        c[1] + o.right[1] * dx + o.up[1] * dy,
        c[2] + o.right[2] * dx + o.up[2] * dy,
    ];
    (center, frame.1)
}

/// The camera's uniform: the view-projection framing the bounding sphere `frame` at `yaw`/`pitch`, the eye, a key
/// light from the viewer's upper left, the ambient, the two switches (sRGB encode, the file's ior/specular) and the
/// emissive's scale and linear-light switch (`hdr`).
pub(super) fn camera_floats(
    frame: ([f32; 3], f32),
    yaw: f32,
    pitch: f32,
    aspect: f32,
    encode: bool,
    extensions: bool,
    hdr: [f32; 2],
) -> [f32; CAMERA_FLOATS] {
    let radius = frame.1.max(1e-3);
    let Orbit {
        distance,
        eye,
        forward,
        right,
        up,
    } = orbit(frame, yaw, pitch);
    let view = [
        right[0],
        up[0],
        -forward[0],
        0.0,
        right[1],
        up[1],
        -forward[1],
        0.0,
        right[2],
        up[2],
        -forward[2],
        0.0,
        -dot(right, eye),
        -dot(up, eye),
        dot(forward, eye),
        1.0,
    ];
    let (near, far) = (
        (distance - radius * 1.5).max(distance * 0.02),
        distance + radius * 2.5,
    );
    let f = 1.0 / (FOV_Y / 2.0).tan();
    let mut proj = [0.0; 16];
    proj[0] = f / aspect.max(1e-3);
    proj[5] = f;
    proj[10] = far / (near - far);
    proj[11] = -1.0;
    proj[14] = near * far / (near - far);
    let light = normalize([
        -0.45 * right[0] + 0.75 * up[0] - 0.55 * forward[0],
        -0.45 * right[1] + 0.75 * up[1] - 0.55 * forward[1],
        -0.45 * right[2] + 0.75 * up[2] - 0.55 * forward[2],
    ]);
    let mut out = [0.0; CAMERA_FLOATS];
    out[..16].copy_from_slice(&mul(&proj, &view));
    out[16..20].copy_from_slice(&[eye[0], eye[1], eye[2], 1.0]);
    out[20..24].copy_from_slice(&[light[0], light[1], light[2], 3.0]);
    out[24..28].copy_from_slice(&[1.0, 0.97, 0.92, if encode { 1.0 } else { 0.0 }]);
    out[28..32].copy_from_slice(&[0.62, 0.68, 0.78, 0.55]);
    out[32..36].copy_from_slice(&[0.26, 0.23, 0.21, if extensions { 1.0 } else { 0.0 }]);
    out[36..40].copy_from_slice(&[hdr[0], hdr[1], 0.0, 0.0]);
    out
}

/// A material's uniform (lit.wgsl's `Material`).
pub(super) fn material_floats(m: &Material) -> [f32; MATERIAL_FLOATS] {
    let cutoff = match m.alpha {
        Alpha::Mask(c) => c,
        _ => -1.0,
    };
    let blend = if m.alpha == Alpha::Blend { 1.0 } else { 0.0 };
    [
        m.base_color[0],
        m.base_color[1],
        m.base_color[2],
        m.base_color[3],
        m.emissive[0],
        m.emissive[1],
        m.emissive[2],
        m.normal_scale,
        m.metallic,
        m.roughness,
        m.occlusion_strength,
        cutoff,
        m.specular_color[0],
        m.specular_color[1],
        m.specular_color[2],
        m.specular,
        m.ior,
        blend,
        0.0,
        0.0,
    ]
}

// ------------------------------------------------------------------------------------------------- the device

fn pipes(gpu: &Gpu, format: wgpu::TextureFormat) -> Pipes {
    let device = &gpu.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("meshy lit"),
        source: wgpu::ShaderSource::Wgsl(include_str!("lit.wgsl").into()),
    });
    let uniform = |binding, visibility| wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("meshy camera"),
        entries: &[uniform(0, wgpu::ShaderStages::VERTEX_FRAGMENT)],
    });
    let mut entries = vec![uniform(0, wgpu::ShaderStages::FRAGMENT)];
    for binding in 1..=7 {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        });
    }
    entries.push(wgpu::BindGroupLayoutEntry {
        binding: 8,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    });
    let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("meshy material"),
        entries: &entries,
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("meshy"),
        bind_group_layouts: &[Some(&camera_layout), Some(&material_layout)],
        immediate_size: 0,
    });
    let buffers = [Some(wgpu::VertexBufferLayout {
        array_stride: 32,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2],
    })];
    let make = |blend: bool| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(if blend { "meshy blend" } else { "meshy opaque" }),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &buffers,
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: blend.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            // both faces drawn: lit.wgsl turns a back face's normal toward the viewer
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(!blend),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: SAMPLES,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    };
    let camera = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("meshy camera"),
        size: (CAMERA_FLOATS * 4) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let camera_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("meshy camera"),
        layout: &camera_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: camera.as_entire_binding(),
        }],
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("meshy"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: 8,
        ..Default::default()
    });
    Pipes {
        opaque: make(false),
        blend: make(true),
        material_layout,
        camera_bind,
        camera,
        sampler,
        white: pixel(gpu, [255, 255, 255, 255]),
        flat: pixel(gpu, [128, 128, 255, 255]),
    }
}

/// A 1x1 texture (a slot with no image).
fn pixel(gpu: &Gpu, rgba: [u8; 4]) -> wgpu::Texture {
    texture(
        gpu,
        "meshy default",
        &[super::residency::Level {
            width: 1,
            height: 1,
            rgba: rgba.to_vec(),
        }],
    )
}

/// An RGBA8 texture with its mip chain, viewable as linear or sRGB.
fn texture(gpu: &Gpu, label: &str, levels: &[super::residency::Level]) -> wgpu::Texture {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: levels[0].width,
            height: levels[0].height,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[wgpu::TextureFormat::Rgba8UnormSrgb],
    });
    for (mip, level) in levels.iter().enumerate() {
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: mip as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &level.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(level.width * 4),
                rows_per_image: Some(level.height),
            },
            wgpu::Extent3d {
                width: level.width,
                height: level.height,
                depth_or_array_layers: 1,
            },
        );
    }
    texture
}

fn view(texture: &wgpu::Texture, srgb: bool) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor {
        format: Some(if srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        }),
        ..Default::default()
    })
}

/// Uploads a prepared model (its CPU pixels are dropped here).
fn upload(gpu: &Gpu, pipes: &Pipes, prepared: Prepared) -> (Model, super::Info) {
    use wgpu::util::DeviceExt;
    let device = &gpu.device;
    let vertex_bytes: Vec<u8> = prepared
        .vertices
        .iter()
        .flatten()
        .flat_map(|f| f.to_le_bytes())
        .collect();
    let index_bytes: Vec<u8> = prepared
        .indices
        .iter()
        .flat_map(|i| i.to_le_bytes())
        .collect();
    let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("meshy vertices"),
        contents: if vertex_bytes.is_empty() {
            &[0; 32]
        } else {
            &vertex_bytes
        },
        // a posed model rewrites its vertices each frame its clip moves
        usage: if prepared.animator.is_some() {
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST
        } else {
            wgpu::BufferUsages::VERTEX
        },
    });
    let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("meshy indices"),
        contents: if index_bytes.is_empty() {
            &[0; 4]
        } else {
            &index_bytes
        },
        usage: wgpu::BufferUsages::INDEX,
    });
    let images: Vec<Option<wgpu::Texture>> = prepared
        .textures
        .into_iter()
        .map(|levels| levels.map(|l| texture(gpu, "meshy image", &l)))
        .collect();
    let mut binds = Vec::with_capacity(prepared.materials.len());
    for m in &prepared.materials {
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("meshy material"),
            contents: &bytes(&material_floats(m)),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let views: Vec<wgpu::TextureView> = m
            .textures
            .each()
            .iter()
            .map(|&(slot, srgb, name)| {
                let fallback = if name == "normal" {
                    &pipes.flat
                } else {
                    &pipes.white
                };
                let texture = slot
                    .and_then(|i| images.get(i).and_then(Option::as_ref))
                    .unwrap_or(fallback);
                view(texture, srgb)
            })
            .collect();
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform.as_entire_binding(),
        }];
        for (k, v) in views.iter().enumerate() {
            entries.push(wgpu::BindGroupEntry {
                binding: k as u32 + 1,
                resource: wgpu::BindingResource::TextureView(v),
            });
        }
        entries.push(wgpu::BindGroupEntry {
            binding: 8,
            resource: wgpu::BindingResource::Sampler(&pipes.sampler),
        });
        binds.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("meshy material"),
            layout: &pipes.material_layout,
            entries: &entries,
        }));
    }
    let model = Model {
        vertices,
        indices,
        draws: prepared.draws,
        binds,
        blend: prepared
            .materials
            .iter()
            .map(|m| m.alpha == Alpha::Blend)
            .collect(),
        frame: prepared.frame,
        motion: prepared.animator.map(|animator| Motion {
            animator,
            vertices: prepared.vertices,
            bytes: vertex_bytes,
            posed: None,
        }),
    };
    (model, prepared.info)
}

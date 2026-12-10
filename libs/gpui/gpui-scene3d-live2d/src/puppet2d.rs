//! A 2D puppet as a surface3d scene (the engine's view): the shape of a Live2D model (parameters, keyforms, warp and
//! rotation deformers, art meshes) posed on the CPU and drawn on the view's device, from a rig invented here
//! ([`fox::fox`], CC0). It is the spike the native Live2D tile builds on: no Cubism code, no moc3 reader, no
//! third-party Live2D runtime. Which runtime reads a user's own model is the host's call (a licence question); a reader that yields
//! the same deformers and meshes drops into [`rig::Rig`].
//!
//! - **Posed on the CPU** ([`rig`]): each frame blends every keyed form at the parameters' values and carries each
//!   mesh's points up its deformer chain to canvas units; the scene writes them into one vertex buffer.
//! - **Drawn flat**: one pipeline, premultiplied colour per vertex, 4x MSAA resolved into the target, meshes in draw
//!   order. The ground is the scene's own clear ([`ClearColor::ground`]); transparent for a view over a card.
//! - **Eased to its targets** ([`Link::set`] from any thread, then wake the view): the values approach their targets
//!   at [`RATE`] a second and snap within [`SNAP`].
//! - **At rest it draws nothing**: once every value sits on its target the scene answers [`Wake::Idle`]; a frame at
//!   rest (a resize) draws the held pose once.
//! - **The terminal look**: [`vulpine_gpui_looks::passes::glyphs::GlyphPass`] wraps it as any scene.
//! - **Puppeted by the shared contract**: [`Link::command`] takes the same [`Command`]s as the VRM and the Live2D
//!   scenes (expression picks, a face for the director, a gaze, a lip track), eased by the same [`Ease`] and drawn onto
//!   the fox's parameters by [`drive`]'s recipes on top of the eased values; a held face or a scheduled blink wakes the
//!   view at its moment ([`Wake::At`]).

pub mod drive;
pub mod fox;
pub mod rig;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use rig::Rig;

use vulpine_gpui_scene3d_gltf_vrm::avatar::{Command, Ease};
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake};

/// How fast a value closes on its target: the fraction left after one second is `exp(-RATE)`.
pub const RATE: f32 = 9.0;
/// Within this much of its target (a share of the parameter's range) a value snaps to it.
pub const SNAP: f32 = 0.002;
/// Canvas units from the middle to the view's shorter edge.
pub const EXTENT: f32 = 1.35;
/// The canvas point at the view's middle.
pub const CENTER: [f32; 2] = [0.0, 0.25];
/// MSAA samples (1 and 4 are what every Metal device takes).
const SAMPLES: u32 = 4;
/// Floats a vertex carries: position (2) and premultiplied colour (4).
const VERTEX_FLOATS: usize = 6;

const SHADER: &str = r#"
struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs(@location(0) p: vec2<f32>, @location(1) c: vec4<f32>) -> Out {
    var o: Out;
    o.pos = vec4<f32>(p, 0.0, 1.0);
    o.color = c;
    return o;
}

@fragment
fn fs(i: Out) -> @location(0) vec4<f32> {
    return i.color;
}
"#;

/// How the puppet is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClearColor {
    /// The clear behind the puppet, straight RGBA (alpha 0: transparent).
    pub ground: [f32; 4],
}

impl Default for ClearColor {
    fn default() -> Self {
        // the showcase's near-black ground
        ClearColor {
            ground: [0.03, 0.035, 0.05, 1.0],
        }
    }
}

/// What the scene counted, for a test or a receipt.
#[derive(Debug, Default)]
pub struct Counts {
    /// Frames drawn.
    pub frames: AtomicU64,
    /// Frames drawn while some value still moved.
    pub moving: AtomicU64,
    /// Times the scene came to rest.
    pub rests: AtomicU64,
}

/// The window's handle on a puppet: targets in, counts out, from any thread.
#[derive(Debug)]
pub struct Link {
    names: Vec<&'static str>,
    ranges: Vec<(f32, f32)>,
    /// Each parameter's rest value (the 2D-puppet trait's `Param::default`).
    defaults: Vec<f32>,
    targets: Mutex<Vec<f32>>,
    pub counts: Counts,
    /// The contract's commands waiting for the next frame.
    commands: Mutex<Vec<Command>>,
}

impl Link {
    fn new(rig: &Rig) -> Link {
        Link {
            names: rig.params.iter().map(|p| p.id).collect(),
            ranges: rig.params.iter().map(|p| (p.min, p.max)).collect(),
            defaults: rig.defaults(),
            targets: Mutex::new(rig.defaults()),
            counts: Counts::default(),
            commands: Mutex::new(Vec::new()),
        }
    }

    /// A pick, a face, a gaze or a lip track (the shared [`Command`]). Wake the view after.
    pub fn command(&self, command: Command) {
        if let Ok(mut commands) = self.commands.lock() {
            commands.push(command);
        }
    }

    fn take_commands(&self) -> Vec<Command> {
        self.commands
            .lock()
            .map(|mut c| std::mem::take(&mut *c))
            .unwrap_or_default()
    }

    /// Aims parameter `id` at `value` (clamped to its range); false for a name the rig does not have. Wake the view
    /// after ([`vulpine_gpui_surface::FrameWaker::wake`]) so the scene draws toward it.
    pub fn set(&self, id: &str, value: f32) -> bool {
        let Some(i) = self.names.iter().position(|n| *n == id) else {
            return false;
        };
        let (min, max) = self.ranges[i];
        if let Ok(mut targets) = self.targets.lock() {
            targets[i] = value.clamp(min, max);
        }
        true
    }

    fn targets(&self) -> Vec<f32> {
        self.targets.lock().map(|t| t.clone()).unwrap_or_default()
    }
}

/// The fox's handle is a 2D puppet of the renderers layer (`vulpine_gpui_scene3d::puppet`), the trait an app-edge
/// Live2D adapter implements too, so one director drives either. Implemented on `&Link`, the handle a window holds
/// through its `Arc` (`drive_params(&mut &*link, ...)`); wake the view after, as after [`Link::set`].
impl vulpine_gpui_scene3d::puppet::Puppet2d for &Link {
    fn params(&self) -> Vec<vulpine_gpui_scene3d::puppet::Param> {
        self.names
            .iter()
            .zip(&self.ranges)
            .zip(&self.defaults)
            .map(
                |((id, &(min, max)), &default)| vulpine_gpui_scene3d::puppet::Param {
                    id: (*id).to_string(),
                    min,
                    max,
                    default,
                },
            )
            .collect()
    }

    fn set_param(&mut self, id: &str, value: f32) -> bool {
        let value = match self.names.iter().position(|n| *n == id) {
            Some(i) if value.is_nan() => self.defaults[i],
            _ => value,
        };
        self.set(id, value)
    }

    fn param(&self, id: &str) -> Option<f32> {
        let i = self.names.iter().position(|n| *n == id)?;
        self.targets().get(i).copied()
    }
}

/// The GPU half: the pipeline, the buffers sized for the rig, the MSAA target for the current size.
struct Draw {
    pipeline: wgpu::RenderPipeline,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
    msaa: Option<((u32, u32), wgpu::TextureView)>,
    format: wgpu::TextureFormat,
}

/// The puppet scene.
pub struct Puppet2d {
    rig: Rig,
    /// Mesh indices in draw order.
    order: Vec<usize>,
    values: Vec<f32>,
    link: Arc<Link>,
    look: ClearColor,
    draw: Draw,
    last: Option<f64>,
    at_rest: bool,
    /// The contract's ease (picks, the director, the gaze, the lips).
    ease: Ease,
    /// The values drawn: the eased values with the face and the gaze on top.
    posed: Vec<f32>,
}

fn floats_as_bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_ne_bytes()).collect()
}

fn draw_order(rig: &Rig) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rig.meshes.len()).collect();
    order.sort_by_key(|&i| rig.meshes[i].order);
    order
}

fn gpu_half(gpu: &Gpu, format: wgpu::TextureFormat, rig: &Rig, order: &[usize]) -> Draw {
    let device = &gpu.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("puppet2d"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let layout = wgpu::VertexBufferLayout {
        array_stride: (VERTEX_FLOATS * 4) as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4],
    };
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("puppet2d"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            buffers: &[Some(layout)],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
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
    });
    let point_count: usize = rig.meshes.iter().map(|m| m.points.forms[0].len()).sum();
    let vertices = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("puppet2d vertices"),
        size: (point_count.max(1) * VERTEX_FLOATS * 4) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    // the triangles never change: one index list, meshes in draw order, offset to where each mesh's points sit
    let mut base = vec![0u32; rig.meshes.len()];
    let mut next = 0u32;
    for (i, m) in rig.meshes.iter().enumerate() {
        base[i] = next;
        next += m.points.forms[0].len() as u32;
    }
    let mut index_list: Vec<u32> = Vec::new();
    for &i in order {
        for t in &rig.meshes[i].triangles {
            index_list.extend(t.iter().map(|&v| base[i] + u32::from(v)));
        }
    }
    let index_bytes: Vec<u8> = index_list.iter().flat_map(|i| i.to_ne_bytes()).collect();
    let indices = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("puppet2d indices"),
        size: index_bytes.len().max(4) as u64,
        usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    gpu.queue.write_buffer(&indices, 0, &index_bytes);
    Draw {
        pipeline,
        vertices,
        indices,
        index_count: index_list.len() as u32,
        msaa: None,
        format,
    }
}

/// Canvas units to clip space for a view of `size` pixels: the shorter edge spans [`EXTENT`] each way from
/// [`CENTER`].
pub fn to_clip(size: (u32, u32), p: [f32; 2]) -> [f32; 2] {
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let short = w.min(h);
    [
        (p[0] - CENTER[0]) / EXTENT * short / w,
        (p[1] - CENTER[1]) / EXTENT * short / h,
    ]
}

impl Puppet2d {
    /// The puppet of `rig` on `gpu`, for targets of `format`; the rig's fault when it does not validate.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        rig: Rig,
        look: ClearColor,
    ) -> Result<Puppet2d, rig::RigError> {
        rig.validate()?;
        let order = draw_order(&rig);
        let draw = gpu_half(gpu, format, &rig, &order);
        Ok(Puppet2d {
            values: rig.defaults(),
            link: Arc::new(Link::new(&rig)),
            order,
            rig,
            look,
            draw,
            last: None,
            at_rest: false,
            ease: Ease::default(),
            posed: Vec::new(),
        })
    }

    /// The fox head ([`fox::fox`]) with the default look.
    pub fn fox(gpu: &Gpu, format: wgpu::TextureFormat) -> Result<Puppet2d, rig::RigError> {
        Puppet2d::new(gpu, format, fox::fox(), ClearColor::default())
    }

    /// The handle the window keeps.
    pub fn link(&self) -> Arc<Link> {
        self.link.clone()
    }

    /// The values the puppet is posed at now (eased toward the link's targets, before the contract's face and gaze).
    pub fn values(&self) -> &[f32] {
        &self.values
    }

    /// The values the last frame drew: [`values`](Puppet2d::values) with the face's recipes and the gaze on top.
    pub fn posed(&self) -> &[f32] {
        if self.posed.is_empty() {
            &self.values
        } else {
            &self.posed
        }
    }

    /// The contract's ease (the tests read the director and the gaze).
    pub fn ease(&self) -> &Ease {
        &self.ease
    }

    /// Takes the link's commands at `now`, steps the ease and poses the face and the gaze on the values; whether the
    /// contract's layer still moves.
    fn puppet(&mut self, now: f64) -> bool {
        for command in self.link.take_commands() {
            self.ease.take(command, now);
        }
        let (moving, _) = self.ease.step(now);
        self.posed = drive::posed(
            &self.rig.params,
            &self.values,
            &self.ease.face(),
            &self.ease.gaze_pose(),
        );
        moving
    }

    /// Moves each value toward its target over `dt` seconds; true while any still moves.
    fn step(&mut self, dt: f32) -> bool {
        let targets = self.link.targets();
        let keep = (-RATE * dt).exp();
        let mut moving = false;
        for (i, v) in self.values.iter_mut().enumerate() {
            let Some(&target) = targets.get(i) else {
                continue;
            };
            let p = &self.rig.params[i];
            let snap = SNAP * (p.max - p.min).abs().max(f32::EPSILON);
            let next = target + (*v - target) * keep;
            if (next - target).abs() <= snap {
                *v = target;
            } else {
                *v = next;
                moving = true;
            }
        }
        moving
    }

    fn vertex_floats(&self, size: (u32, u32)) -> Vec<f32> {
        let posed = self.rig.pose(self.posed());
        let mut out = Vec::new();
        for (m, mesh) in self.rig.meshes.iter().zip(&posed) {
            let a = m.color[3] * mesh.opacity;
            let color = [m.color[0] * a, m.color[1] * a, m.color[2] * a, a];
            for &p in &mesh.points {
                out.extend_from_slice(&to_clip(size, p));
                out.extend_from_slice(&color);
            }
        }
        out
    }

    fn msaa_view(&mut self, gpu: &Gpu, size: (u32, u32)) -> wgpu::TextureView {
        if let Some((at, view)) = &self.draw.msaa
            && *at == size
        {
            return view.clone();
        }
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("puppet2d msaa"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: self.draw.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.draw.msaa = Some((size, view.clone()));
        view
    }

    fn encode(&mut self, f: &mut Frame<'_>) {
        let floats = self.vertex_floats(f.size);
        f.gpu
            .queue
            .write_buffer(&self.draw.vertices, 0, &floats_as_bytes(&floats));
        let msaa = self.msaa_view(f.gpu, f.size);
        let [r, g, b, a] = self.look.ground;
        let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("puppet2d"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &msaa,
                depth_slice: None,
                resolve_target: Some(f.target),
                ops: wgpu::Operations {
                    // premultiplied, as the layer reads it
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: f64::from(r * a),
                        g: f64::from(g * a),
                        b: f64::from(b * a),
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
        pass.set_pipeline(&self.draw.pipeline);
        pass.set_vertex_buffer(0, self.draw.vertices.slice(..));
        pass.set_index_buffer(self.draw.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.draw.index_count, 0, 0..1);
    }

    /// The meshes in the order they draw (names), for a test.
    pub fn draw_order(&self) -> Vec<&'static str> {
        self.order
            .iter()
            .map(|&i| self.rig.meshes[i].name)
            .collect()
    }
}

impl Scene3d for Puppet2d {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        self.link.counts.frames.fetch_add(1, Relaxed);
        let dt = self
            .last
            .map_or(1.0 / 60.0, |l| (f.now - l).clamp(0.0, 0.1) as f32);
        let eased = self.step(dt);
        let puppeted = self.puppet(f.now);
        let moving = eased || puppeted;
        self.encode(f);
        if moving {
            self.link.counts.moving.fetch_add(1, Relaxed);
            self.last = Some(f.now);
            self.at_rest = false;
            return Wake::Frame;
        }
        self.last = None;
        if !self.at_rest {
            self.at_rest = true;
            self.link.counts.rests.fetch_add(1, Relaxed);
        }
        self.ease.rest();
        // A held pick, a face's next moment or a scheduled blink wakes the view then
        match self.ease.next_release() {
            Some(at) => Wake::At(at),
            None => Wake::Idle,
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        self.draw = gpu_half(gpu, format, &self.rig, &self.order);
        true
    }
}

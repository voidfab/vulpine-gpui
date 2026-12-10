//! A Chladni sand look: [`GRAINS`] grains on a vibrating square plate gather on the nodal lines of the
//! plate's standing modes, and the figure re-forms when the drive frequency moves. The caller feeds two numbers, a
//! level (0..1, how hard the plate is driven) and a frequency (Hz, the played reply's dominant pitch); the look knows
//! nothing else. One compute pass moves the grains, one instanced draw paints them straight from the same storage
//! buffer (no readback); at rest the scene answers [`Wake::Idle`].
//!
//! The grain dynamics are cymatrox's (Yaogo Gerard, MIT; `granular.wgsl`, the plate `w = sum A sin(m pi x) sin(n pi y)`,
//! the force `F = -k grad(w^2)` toward the nodal lines, semi-implicit Euler with drag and wall restitution) in its own
//! frame: the drive is mapped to a few modes here on the CPU ([`modes_for`]), the force uses the time-averaged field
//! (an audio-rate phase cannot be resolved at a frame rate), and the level adds a hashed kick that lifts the sand
//! off the lines while the plate is loud. The cymatrox notice is `LICENSE-cymatrox` beside this crate.
//!
//! Library-shaped: it names no type of this product; it needs a [`Gpu`] and the [`Scene3d`] trait.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Arc;

use vulpine_gpui_looks::passes::shaders::TimedShaders;
use vulpine_gpui_surface::profile::Profiled;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake};

/// The grains a plate holds (100k is the design's budget line).
pub const GRAINS: u32 = 100_000;
/// Mode slots the shader sums (a mode and its mirror take two).
pub const MODES: usize = 8;
/// Physics steps per frame.
pub const SUBSTEPS: u32 = 2;
/// The step, seconds (a frame is 1/120 s: two substeps of 1/240).
pub const DT: f32 = 1.0 / 240.0;
/// Seconds the plate keeps drawing after the level falls to nothing (the sand settles).
pub const SETTLE_S: f64 = 2.5;
/// The lowest and highest drive frequency the mapping covers, Hz.
pub const BAND_HZ: (f32, f32) = (80.0, 2400.0);
/// Mode number (sqrt(m^2 + n^2)) at the band's low and high ends.
pub const MODE_RANGE: (f32, f32) = (2.0, 10.0);

/// One mode slot: the mode numbers and its weight in the field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eigenmode {
    pub m: u32,
    pub n: u32,
    pub weight: f32,
}

/// The mode radius `sqrt(m^2 + n^2)` the drive frequency excites: log-spaced across [`BAND_HZ`].
pub fn radius_for(freq_hz: f32) -> f32 {
    let (lo, hi) = BAND_HZ;
    let t = ((freq_hz.clamp(lo, hi) / lo).ln() / (hi / lo).ln()).clamp(0.0, 1.0);
    MODE_RANGE.0 + (MODE_RANGE.1 - MODE_RANGE.0) * t
}

/// The mode slots a drive at `radius` excites: the four (m, n) pairs (m <= n) whose radius is nearest, weighted by a
/// Gaussian of the distance, each with its mirror (n, m) so the figure is the symmetric plate's. Unused slots weigh 0.
pub fn modes_for(radius: f32) -> [Eigenmode; MODES] {
    let mut pairs: Vec<(f32, u32, u32)> = Vec::new();
    for m in 1..=14u32 {
        for n in m..=14u32 {
            let r = ((m * m + n * n) as f32).sqrt();
            pairs.push(((r - radius).abs(), m, n));
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut out = [Eigenmode {
        m: 1,
        n: 1,
        weight: 0.0,
    }; MODES];
    let mut at = 0;
    for &(d, m, n) in &pairs {
        let w = (-(d / 0.7) * (d / 0.7)).exp();
        let slots = if m == n { 1 } else { 2 };
        if at + slots > MODES {
            break;
        }
        out[at] = Eigenmode { m, n, weight: w };
        if slots == 2 {
            out[at + 1] = Eigenmode {
                m: n,
                n: m,
                weight: w,
            };
        }
        at += slots;
    }
    out
}

/// The window's handle: the level and the frequency, written by whoever hears the voice.
#[derive(Debug)]
pub struct ChladniControl {
    level: AtomicU32,
    freq: AtomicU32,
}

impl ChladniControl {
    pub fn new() -> Arc<ChladniControl> {
        Arc::new(ChladniControl {
            level: AtomicU32::new(0f32.to_bits()),
            freq: AtomicU32::new(220f32.to_bits()),
        })
    }

    /// How hard the plate is driven, 0..1.
    pub fn set_level(&self, level: f32) {
        self.level.store(level.clamp(0.0, 1.0).to_bits(), Relaxed);
    }

    /// The drive frequency, Hz.
    pub fn set_frequency(&self, hz: f32) {
        self.freq.store(hz.to_bits(), Relaxed);
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Relaxed))
    }

    pub fn frequency(&self) -> f32 {
        f32::from_bits(self.freq.load(Relaxed))
    }
}

/// The grains' start: a hashed scatter over the plate, still.
pub fn scatter(count: u32) -> Vec<[f32; 4]> {
    let mut s = 0x9e37_79b9u32;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        (s >> 8) as f32 / (1u32 << 24) as f32
    };
    (0..count).map(|_| [next(), next(), 0.0, 0.0]).collect()
}

const SHADER: &str = r#"
struct Mode { v: vec4f };       // m, n, weight, unused
struct P {
    head: vec4f,                // amplitude, dt, drag, coupling
    wall: vec4f,                // restitution, time, kick, frame aspect (w / h)
    view: vec4f,                // width px, height px, grain radius px, brightness
    modes: array<Mode, 8>,
};
@group(0) @binding(0) var<uniform> p: P;
@group(0) @binding(1) var<storage, read_write> grains: array<vec4f>;   // pos.xy, vel.zw

const PI: f32 = 3.14159265358979;

fn hash(i: u32, frame: u32) -> vec2f {
    var x = i * 747796405u + frame * 2891336453u + 2891336453u;
    x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    let a = (x >> 22u) ^ x;
    let y = a * 1664525u + 1013904223u;
    return vec2f(f32(a & 0xffffu), f32(y & 0xffffu)) / 65535.0 - 0.5;
}

@compute @workgroup_size(64)
fn step(@builtin(global_invocation_id) gid: vec3u) {
    let i = gid.x;
    if (i >= arrayLength(&grains)) { return; }
    var g = grains[i];
    var w = 0.0;
    var gw = vec2f(0.0);
    for (var k = 0u; k < 8u; k = k + 1u) {
        let mo = p.modes[k].v;
        if (mo.z <= 0.0) { continue; }
        let am = mo.x * PI;
        let an = mo.y * PI;
        let sx = sin(am * g.x); let cx = cos(am * g.x);
        let sy = sin(an * g.y); let cy = cos(an * g.y);
        let a = p.head.x * mo.z;
        w += a * sx * sy;
        gw += a * vec2f(am * cx * sy, an * sx * cy);
    }
    var v = g.zw + (-p.head.w * 2.0 * w * gw) * p.head.y;
    let t = u32(p.wall.y * 240.0);
    v += hash(i, t) * p.wall.z * p.head.y;
    v = v * exp(-p.head.z * p.head.y);
    var q = g.xy + v * p.head.y;
    if (q.x < 0.0) { q.x = -q.x; v.x = -v.x * p.wall.x; }
    if (q.x > 1.0) { q.x = 2.0 - q.x; v.x = -v.x * p.wall.x; }
    if (q.y < 0.0) { q.y = -q.y; v.y = -v.y * p.wall.x; }
    if (q.y > 1.0) { q.y = 2.0 - q.y; v.y = -v.y * p.wall.x; }
    q = clamp(q, vec2f(0.0), vec2f(1.0));
    grains[i] = vec4f(q, v);
}

struct VIn { @location(0) st: vec4f };
struct VOut {
    @builtin(position) pos: vec4f,
    @location(0) off: vec2f,
    @location(1) heat: f32,
};

const CORNERS = array<vec2f, 6>(
    vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
    vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0),
);

@vertex
fn vs_grain(@builtin(vertex_index) vi: u32, g: VIn) -> VOut {
    var o: VOut;
    // The plate is the largest square that fits, centered.
    let side = min(p.view.x, p.view.y) * 0.94;
    let center = (g.st.xy - 0.5) * side;
    let c = CORNERS[vi];
    let px = center + c * p.view.z;
    o.pos = vec4f(px.x / (p.view.x * 0.5), px.y / (p.view.y * 0.5), 0.0, 1.0);
    o.off = c;
    o.heat = clamp(length(g.st.zw) * 6.0, 0.0, 1.0);
    return o;
}

@fragment
fn fs_grain(i: VOut) -> @location(0) vec4f {
    let d = dot(i.off, i.off);
    if (d > 1.0) { discard; }
    let sand = vec3f(0.86, 0.74, 0.52);
    let hot = vec3f(1.0, 0.55, 0.22);
    let col = mix(sand, hot, i.heat) * p.view.w * (1.0 - d * 0.5);
    return vec4f(col, 1.0);
}
"#;

/// The plate and its sand.
pub struct Chladni {
    step: wgpu::ComputePipeline,
    draw: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind_c: wgpu::BindGroup,
    bind_r: wgpu::BindGroup,
    grains: wgpu::Buffer,
    control: Arc<ChladniControl>,
    radius: f32,
    last: Option<f64>,
    quiet_since: Option<f64>,
    frame: u32,
    sim_time: f32,
}

impl Chladni {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, control: Arc<ChladniControl>) -> Chladni {
        Self::with_grains(gpu, format, control, GRAINS)
    }

    pub fn with_grains(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        control: Arc<ChladniControl>,
        count: u32,
    ) -> Chladni {
        let device = &gpu.device;
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("chladni"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let step = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("chladni step"),
            layout: None,
            module: &module,
            entry_point: Some("step"),
            compilation_options: Default::default(),
            cache: None,
        });
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let draw = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("chladni draw"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_grain"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 16,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x4],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_grain"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: add,
                        alpha: add,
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
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("chladni uniforms"),
            size: 48 + 16 * MODES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let start: Vec<u8> = scatter(count)
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let grains = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("chladni grains"),
            size: start.len() as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        gpu.queue.write_buffer(&grains, 0, &start);
        let entries = |layout: &wgpu::BindGroupLayout| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("chladni"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: grains.as_entire_binding(),
                    },
                ],
            })
        };
        let bind_c = entries(&step.get_bind_group_layout(0));
        // The draw pipeline's layout holds the uniform only (the vertex stage reads no storage).
        let bind_r = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("chladni draw"),
            layout: &draw.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        Chladni {
            step,
            draw,
            uniforms,
            bind_c,
            bind_r,
            grains,
            control,
            radius: radius_for(220.0),
            last: None,
            quiet_since: None,
            frame: 0,
            sim_time: 0.0,
        }
    }

    /// The uniform block for this frame.
    fn block(&self, level: f32, size: (u32, u32), grain_px: f32) -> Vec<u8> {
        let modes = modes_for(self.radius);
        let mut v: Vec<f32> = vec![
            // amplitude, dt, drag, coupling: the plate is driven even at a whisper so the figure holds.
            1.0,
            DT,
            9.0,
            0.9 + 2.6 * level,
            0.35,
            self.sim_time,
            level * level * 0.9,
            size.0 as f32 / size.1.max(1) as f32,
            size.0 as f32,
            size.1 as f32,
            grain_px,
            0.55,
        ];
        for m in modes {
            v.extend([m.m as f32, m.n as f32, m.weight, 0.0]);
        }
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }
}

impl Scene3d for Chladni {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let level = self.control.level();
        let dt = self
            .last
            .map_or(1.0 / 120.0, |l| (f.now - l).clamp(0.0, 0.05));
        self.last = Some(f.now);
        // The figure glides to the new frequency rather than jumping between modes.
        let target = radius_for(self.control.frequency());
        self.radius += (target - self.radius) * (1.0 - (-(dt as f32) * 6.0).exp());
        self.sim_time += dt as f32;
        self.frame = self.frame.wrapping_add(1);
        let grain_px = (1.1 * f.scale).max(1.0);
        f.gpu
            .queue
            .write_buffer(&self.uniforms, 0, &self.block(level, f.size, grain_px));
        {
            let mut pass = f
                .encoder
                .profiled_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("chladni step"),
                    timestamp_writes: None,
                });
            pass.set_pipeline(&self.step);
            pass.set_bind_group(0, &self.bind_c, &[]);
            let groups = (self.grains.size() / 16).div_ceil(64) as u32;
            for _ in 0..SUBSTEPS {
                pass.dispatch_workgroups(groups, 1, 1);
            }
        }
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("chladni draw"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.018,
                            g: 0.016,
                            b: 0.02,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.draw);
            pass.set_bind_group(0, &self.bind_r, &[]);
            pass.set_vertex_buffer(0, self.grains.slice(..));
            pass.draw(0..6, 0..(self.grains.size() / 16) as u32);
        }
        if level > 0.01 {
            self.quiet_since = None;
        } else if self.quiet_since.is_none() {
            self.quiet_since = Some(f.now);
        }
        match self.quiet_since {
            Some(t) if f.now - t >= SETTLE_S => Wake::Idle,
            _ => Wake::Frame,
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        let n = (self.grains.size() / 16) as u32;
        let (radius, sim) = (self.radius, self.sim_time);
        *self = Chladni::with_grains(gpu, format, self.control.clone(), n);
        self.radius = radius;
        self.sim_time = sim;
        true
    }
}

#[cfg(test)]
#[path = "chladni_tests.rs"]
mod tests;

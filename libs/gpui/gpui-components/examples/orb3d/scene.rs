//! The Glyph's orb on surface3d. What carries over:
//!
//! - the orb family's drive: `orbPose` (a pose per phase), `stepOrbDrive` (the eased values, the flow, the spin, the
//!   breath) and its rest test, which here answers vulpine-gpui-motion's `Wake` (`Idle` once the face is at rest, so
//!   the producer draws nothing, as R3F's `frameloop="demand"` canvas stops);
//! - the uniforms `ClassicScene` writes per frame from the drive;
//! - `classicFragment`, ported to WGSL (`orb.wgsl`);
//! - `classicNoiseField` (the tileable fbm field the shader samples) and `splitmix32` (the seven petal offsets), the
//!   same integer arithmetic, so the field is the page's byte for byte (`noise_field_matches_the_page`).
//!
//! The colours are the (`#ff7a3d`, `#ffd23d`), turned to three's linear values; the ground is the page's `#05070c`.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use vulpine_gpui_surface::wgpu::{self, util::DeviceExt};
use vulpine_gpui_surface::{Frame, Gpu, Wake};

pub const SHADER: &str = include_str!("orb.wgsl");

/// The noise field's side (`classicNoiseField(size = 128)`).
pub const FIELD: u32 = 128;

/// The field pass: one byte a texel from a storage buffer into the field's texture (a draw, not a texture copy).
const FIELD_SHADER: &str = r#"
@group(0) @binding(0) var<storage, read> field: array<u32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    return vec4f(p, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let v = f32(field[u32(pos.y) * 128u + u32(pos.x)]) / 255.0;
    return vec4f(v, v, v, 1.0);
}
"#;

/// The disc's radius over the canvas's half-height: a `circleGeometry` of 3.5 seen by R3F's default camera (fov 75,
/// at z 5).
pub fn disc_radius() -> f32 {
    (3.5 / (5.0 * (37.5f64.to_radians()).tan())) as f32
}

// ---------------------------------------------------------------- the drive (Orb.tsx, carried)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Listening,
    Armed,
    Thinking,
    Speaking,
}

impl Phase {
    pub const ALL: [Phase; 5] = [
        Phase::Thinking,
        Phase::Listening,
        Phase::Speaking,
        Phase::Armed,
        Phase::Idle,
    ];

    pub fn parse(word: &str) -> Option<Phase> {
        Phase::ALL.into_iter().find(|p| p.word() == word)
    }

    pub fn word(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Listening => "listening",
            Phase::Armed => "armed",
            Phase::Thinking => "thinking",
            Phase::Speaking => "speaking",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Phase::Idle => "Idle",
            Phase::Listening => "Listening",
            Phase::Armed => "Armed",
            Phase::Thinking => "Thinking",
            Phase::Speaking => "Speaking",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Level {
    Mic,
    Voice,
    None,
}

/// `OrbPose`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    energy: f64,
    energy_gain: f64,
    swell: f64,
    swell_gain: f64,
    core: f64,
    core_gain: f64,
    flow: f64,
    flow_gain: f64,
    spin: f64,
    breathe: bool,
    level: Level,
    grey: f64,
}

fn base(energy: f64, swell: f64, core: f64) -> Pose {
    Pose {
        energy,
        energy_gain: 0.0,
        swell,
        swell_gain: 0.0,
        core,
        core_gain: 0.0,
        flow: 0.0,
        flow_gain: 0.0,
        spin: 0.0,
        breathe: false,
        level: Level::None,
        grey: 0.0,
    }
}

/// `orbPose(phase, audioEnabled, reducedMotion = false)`.
pub fn pose(phase: Phase, audio_enabled: bool) -> Pose {
    if !audio_enabled {
        return Pose {
            grey: 1.0,
            ..base(0.3, 0.08, 0.04)
        };
    }
    match phase {
        Phase::Listening => Pose {
            energy_gain: 0.3,
            swell_gain: 0.55,
            core_gain: 0.5,
            flow: 0.35,
            flow_gain: 0.5,
            spin: 0.14,
            level: Level::Mic,
            ..base(0.62, 0.3, 0.46)
        },
        Phase::Armed => Pose {
            energy_gain: 0.2,
            swell_gain: 0.45,
            core_gain: 0.34,
            flow: 0.55,
            flow_gain: 0.5,
            spin: 0.22,
            level: Level::Mic,
            ..base(0.9, 0.5, 0.8)
        },
        Phase::Thinking => Pose {
            flow: 1.5,
            spin: 0.9,
            breathe: true,
            ..base(0.5, 0.18, 0.24)
        },
        Phase::Speaking => Pose {
            energy_gain: 0.25,
            swell_gain: 0.3,
            core_gain: 0.5,
            flow: 0.5,
            flow_gain: 0.9,
            spin: 0.26,
            level: Level::Voice,
            ..base(0.8, 0.34, 0.5)
        },
        Phase::Idle => base(0.34, 0.12, 0.05),
    }
}

fn level(source: Level, input: f64, output: f64) -> f64 {
    let raw = match source {
        Level::Mic => input,
        Level::Voice => output,
        Level::None => 0.0,
    };
    if raw.is_finite() {
        raw.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// `OrbDrive`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EasedDrive {
    level: f64,
    energy: f64,
    energy_ease: f64,
    swell: f64,
    swell_ease: f64,
    core: f64,
    core_ease: f64,
    flow: f64,
    spin: f64,
    grey: f64,
    breath: f64,
    time: f64,
    rotation: f64,
}

fn approach(value: f64, target: f64, dt: f64, tau: f64) -> f64 {
    value + (target - value) * (1.0 - (-dt / tau).exp())
}

impl EasedDrive {
    /// `createOrbDrive`.
    pub fn new(p: &Pose) -> EasedDrive {
        EasedDrive {
            level: 0.0,
            energy: p.energy,
            energy_ease: p.energy,
            swell: p.swell,
            swell_ease: p.swell,
            core: p.core,
            core_ease: p.core,
            flow: 0.0,
            spin: 0.0,
            grey: p.grey,
            breath: 0.0,
            time: 0.0,
            rotation: 0.0,
        }
    }

    /// `stepOrbDrive` (reduced motion off): true once the face is at rest.
    pub fn step(&mut self, p: &Pose, input: f64, output: f64, dt: f64) -> bool {
        let target = level(p.level, input, output);
        let tau_level = if target > self.level { 0.1 } else { 0.26 };
        self.level = approach(self.level, target, dt, tau_level);
        self.energy_ease = approach(self.energy_ease, p.energy, dt, 0.22);
        self.swell_ease = approach(self.swell_ease, p.swell, dt, 0.22);
        self.core_ease = approach(self.core_ease, p.core, dt, 0.22);
        self.energy = approach(
            self.energy,
            self.energy_ease + p.energy_gain * self.level,
            dt,
            0.08,
        );
        self.swell = approach(
            self.swell,
            self.swell_ease + p.swell_gain * self.level,
            dt,
            0.08,
        );
        self.core = approach(
            self.core,
            self.core_ease + p.core_gain * self.level,
            dt,
            0.08,
        );
        self.flow = approach(self.flow, p.flow + p.flow_gain * self.level, dt, 0.45);
        self.spin = approach(self.spin, p.spin, dt, 0.6);
        if p.flow == 0.0 && self.flow < 0.004 {
            self.flow = 0.0;
        }
        if p.spin == 0.0 && self.spin < 0.004 {
            self.spin = 0.0;
        }
        self.grey = approach(self.grey, p.grey, dt, 0.3);
        self.time += self.flow * dt;
        // The turn is not wrapped: it feeds the wobble's clock (`animation_clock`), which a wrap ran back once a turn
        // (f64 holds days of turning)
        self.rotation += self.spin * dt;
        if p.breathe || self.breath != 0.0 {
            self.breath += dt * ((std::f64::consts::PI * 2.0) / 2.8);
            if !p.breathe && self.breath.cos() > 0.995 {
                self.breath = 0.0;
            } else if self.breath > std::f64::consts::PI * 2.0 {
                self.breath -= std::f64::consts::PI * 2.0;
            }
        }
        (self.level - target).abs() < 0.002
            && (self.energy_ease - p.energy).abs() < 0.002
            && (self.energy - (p.energy + p.energy_gain * target)).abs() < 0.003
            && (self.swell - (p.swell + p.swell_gain * target)).abs() < 0.003
            && (self.core - (p.core + p.core_gain * target)).abs() < 0.003
            && (self.grey - p.grey).abs() < 0.003
            && self.flow == 0.0
            && self.spin == 0.0
            && !p.breathe
            && self.breath == 0.0
    }

    /// `orbAnimationClock`: the wobble's clock (`uAnimation`), the surface time and a twentieth of the body's turn. It
    /// only runs forward.
    pub fn animation_clock(&self) -> f64 {
        0.1 + self.time * 0.6 + self.rotation * 0.05
    }

    /// `orbBreath`: the 0..1 breath wave.
    pub fn breath_wave(&self) -> f64 {
        if self.breath != 0.0 {
            0.5 - 0.5 * self.breath.cos()
        } else {
            0.0
        }
    }
}

// ---------------------------------------------------------------- the page's integer arithmetic

/// `splitmix32(seed)`: the generator the page draws the petal offsets from.
pub fn splitmix32(seed: u32) -> impl FnMut() -> f64 {
    let mut a = seed;
    move || {
        a = a.wrapping_add(0x9e37_79b9);
        let mut t = a ^ (a >> 16);
        t = t.wrapping_mul(0x21f0_aaad);
        t ^= t >> 15;
        t = t.wrapping_mul(0x735a_2d97);
        t ^= t >> 15;
        f64::from(t) / 4_294_967_296.0
    }
}

/// The seven petal offsets (`ClassicScene`'s `offsets` for `seed`, 1000 by default).
pub fn petal_offsets(seed: u32) -> [f32; 7] {
    let mut random = splitmix32(seed);
    std::array::from_fn(|_| (random() * std::f64::consts::PI * 2.0) as f32)
}

/// `classicNoiseField(size)`: one byte a texel (the page stores it in r, g and b).
pub fn noise_field(size: u32) -> Vec<u8> {
    let lattice = |period: u32, seed: u32| -> Vec<f64> {
        let mut s = seed;
        (0..period * period)
            .map(|_| {
                s = (s ^ (s >> 15))
                    .wrapping_mul(0x2c1b_3c6d)
                    .wrapping_add(0x9e37_79b9);
                f64::from(s) / 4_294_967_296.0
            })
            .collect()
    };
    let octaves: Vec<(u32, f64, Vec<f64>)> = [4u32, 8, 16, 32]
        .iter()
        .enumerate()
        .map(|(k, &period)| {
            (
                period,
                0.5f64.powi(k as i32 + 1),
                lattice(period, 1000 + k as u32 * 77),
            )
        })
        .collect();
    let smooth = |t: f64| t * t * (3.0 - 2.0 * t);
    let mut out = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut n = 0.0;
            let mut total = 0.0;
            for (period, amp, v) in &octaves {
                let fx = (f64::from(x) / f64::from(size)) * f64::from(*period);
                let fy = (f64::from(y) / f64::from(size)) * f64::from(*period);
                let x0 = fx.floor() as u32;
                let y0 = fy.floor() as u32;
                let tx = smooth(fx - f64::from(x0));
                let ty = smooth(fy - f64::from(y0));
                let at = |i: u32, j: u32| v[((j % period) * period + (i % period)) as usize];
                let top = at(x0, y0) + (at(x0 + 1, y0) - at(x0, y0)) * tx;
                let bottom = at(x0, y0 + 1) + (at(x0 + 1, y0 + 1) - at(x0, y0 + 1)) * tx;
                n += (top + (bottom - top) * ty) * amp;
                total += amp;
            }
            out.push(((n / total).clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    }
    out
}

/// An sRGB hex colour as three's linear working values (`new THREE.Color("#ff7a3d")` with colour management on).
pub fn linear(hex: u32) -> [f32; 3] {
    let channel = |c: u32| {
        let c = f64::from(c & 0xff) / 255.0;
        let l = if c < 0.04045 {
            c * 0.0773993808
        } else {
            (c * 0.9478672986 + 0.0521327014).powf(2.4)
        };
        l as f32
    };
    [channel(hex >> 16), channel(hex >> 8), channel(hex)]
}

// ---------------------------------------------------------------- the scene

/// What the window changes and the scene reads (main thread writes, the producer reads).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inputs {
    pub phase: Phase,
    pub audio_enabled: bool,
}

/// The orb as a surface3d scene.
pub struct OrbScene {
    inputs: Arc<Mutex<Inputs>>,
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    field_pass: Option<(wgpu::RenderPipeline, wgpu::BindGroup, wgpu::TextureView)>,
    drive: Option<EasedDrive>,
    last: Option<f64>,
    offsets: [f32; 7],
    color1: [f32; 3],
    color2: [f32; 3],
    ground: [f32; 3],
    /// Frames drawn (the stats row reads it).
    pub frames: Arc<AtomicU64>,
}

const COLOR1: u32 = 0xff7a3d;
const COLOR2: u32 = 0xffd23d;
const GROUND: u32 = 0x05070c;

impl OrbScene {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, inputs: Arc<Mutex<Inputs>>) -> OrbScene {
        let device = &gpu.device;
        let field = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("orb noise field"),
            size: wgpu::Extent3d {
                width: FIELD,
                height: FIELD,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let field_view = field.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("orb noise sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("orb uniforms"),
            size: UNIFORM_FLOATS as u64 * 4,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("orb"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("orb"),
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
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("orb"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&field_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        // The field: the page's bytes, one u32 a texel in a storage buffer, drawn into the texture on the first
        // frame (no texture upload: copywatch counts none).
        let words: Vec<u32> = noise_field(FIELD).into_iter().map(u32::from).collect();
        let field_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("orb noise bytes"),
            contents: &words
                .iter()
                .flat_map(|w| w.to_le_bytes())
                .collect::<Vec<u8>>(),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let field_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("orb noise field"),
            source: wgpu::ShaderSource::Wgsl(FIELD_SHADER.into()),
        });
        let field_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("orb noise field"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &field_module,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &field_module,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let field_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("orb noise field"),
            layout: &field_pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: field_buffer.as_entire_binding(),
            }],
        });
        OrbScene {
            inputs,
            pipeline,
            bind,
            uniforms,
            field_pass: Some((field_pipeline, field_bind, field_view)),
            drive: None,
            last: None,
            offsets: petal_offsets(1000),
            color1: linear(COLOR1),
            color2: linear(COLOR2),
            ground: [
                ((GROUND >> 16) & 0xff) as f32 / 255.0,
                ((GROUND >> 8) & 0xff) as f32 / 255.0,
                (GROUND & 0xff) as f32 / 255.0,
            ],
            frames: Arc::new(AtomicU64::new(0)),
        }
    }

    /// The uniforms for one frame (`ClassicScene`'s `useOrbDriver` callback) and whether the face is at rest.
    fn uniforms_for(&mut self, now: f64, aspect: f32) -> ([f32; UNIFORM_FLOATS], bool) {
        let inputs = self.inputs.lock().map(|i| *i).unwrap_or(Inputs {
            phase: Phase::Idle,
            audio_enabled: true,
        });
        let p = pose(inputs.phase, inputs.audio_enabled);
        // R3F's delta, clamped as useOrbDriver clamps it; the first frame of a run steps 1/60 s
        let dt = match self.last {
            Some(last) if now > last => (now - last).min(0.05),
            _ => 1.0 / 60.0,
        };
        self.last = Some(now);
        let drive = self.drive.get_or_insert_with(|| EasedDrive::new(&p));
        let settled = drive.step(&p, 0.0, 0.0, dt);
        let d = *drive;
        let breath = d.breath_wave();
        let grey = linear(0x766f64);
        let tint = |c: [f32; 3]| -> [f32; 3] {
            let k = (d.grey * 0.88) as f32;
            std::array::from_fn(|i| c[i] + (grey[i] - c[i]) * k)
        };
        let (c1, c2) = (tint(self.color1), tint(self.color2));
        let o = self.offsets;
        let u = [
            c1[0],
            c1[1],
            c1[2],
            1.0,
            c2[0],
            c2[1],
            c2[2],
            1.0,
            o[0],
            o[1],
            o[2],
            o[3],
            o[4],
            o[5],
            o[6],
            0.0,
            (6.0 + d.time * 0.9) as f32,
            d.animation_clock() as f32,
            d.swell.min(1.0) as f32,
            (d.energy * 0.8).min(1.0) as f32,
            (d.core + breath * 0.18).min(1.0) as f32,
            (d.energy * (1.0 - 0.22 * breath)) as f32,
            0.0,
            aspect,
            disc_radius(),
            self.ground[0],
            self.ground[1],
            self.ground[2],
        ];
        (u, settled)
    }

    pub fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        if let Some((pipeline, bind, view)) = self.field_pass.take() {
            let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("orb noise field"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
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
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        let aspect = f.size.0 as f32 / f.size.1.max(1) as f32;
        let (u, settled) = self.uniforms_for(f.now, aspect);
        let bytes: Vec<u8> = u.iter().flat_map(|v| v.to_le_bytes()).collect();
        f.gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
        {
            let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("orb"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.target,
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
            pass.set_bind_group(0, &self.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.frames.fetch_add(1, Relaxed);
        if settled {
            // the next phase change starts from a fresh clock, not a 0.05 s jump
            self.last = None;
            Wake::Idle
        } else {
            Wake::Frame
        }
    }
}

/// The uniform block's floats (`struct U` in orb.wgsl: four vec4s, then twelve scalars).
pub const UNIFORM_FLOATS: usize = 28;

#[cfg(test)]
mod tests {
    use super::*;

    /// `classicNoiseField(128)` and the offsets of `splitmix32(1000)`, as the page computes them (bun 1.4.3 on the two
    /// functions copied out of Orb.tsx): an FNV-1a hash of the field's 65,536 RGBA bytes, its first two texels and the
    /// first three offsets.
    #[test]
    fn noise_field_matches_the_page() {
        let field = noise_field(FIELD);
        assert_eq!(field.len(), 16_384);
        let fnv = field
            .iter()
            .flat_map(|b| [*b, *b, *b, 255])
            .fold(0x811c_9dc5u32, |h, b| {
                (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
            });
        assert_eq!(fnv, 0x65ae_8930, "field fnv {fnv:#010x}");
        assert_eq!(&field[..2], &[163, 162]);
        let offsets = petal_offsets(1000);
        for (got, want) in offsets.iter().zip([1.326_180_1f32, 2.765_493, 1.252_748]) {
            assert!((got - want).abs() < 1e-5, "offset {got} vs {want}");
        }
    }

    #[test]
    fn thinking_never_rests_and_idle_does() {
        let thinking = pose(Phase::Thinking, true);
        let mut d = EasedDrive::new(&thinking);
        assert!((0..600).all(|_| !d.step(&thinking, 0.0, 0.0, 1.0 / 60.0)));
        let idle = pose(Phase::Idle, true);
        // from thinking, the face eases to rest within ten seconds and stays there
        let rested = (0..600).position(|_| d.step(&idle, 0.0, 0.0, 1.0 / 60.0));
        assert!(rested.is_some(), "the face never came to rest");
        let mut fresh = EasedDrive::new(&idle);
        assert!(fresh.step(&idle, 0.0, 0.0, 1.0 / 60.0));
    }

    /// In the port: the wobble's clock only runs forward. A turn wrapped at 2π ran it back by 0.31 once a turn (a jolt
    /// of the rim every 7 s while thinking); Orb.tsx stopped wrapping, so the port does too.
    #[test]
    fn the_wobble_clock_never_runs_back_across_a_turn() {
        let thinking = pose(Phase::Thinking, true);
        let mut d = EasedDrive::new(&thinking);
        let mut last = d.animation_clock();
        for frame in 0..60 * 30 {
            d.step(&thinking, 0.0, 0.0, 1.0 / 60.0);
            let now = d.animation_clock();
            assert!(
                now >= last,
                "frame {frame}: the wobble clock ran back from {last} to {now}"
            );
            last = now;
        }
        let turns = d.rotation / (std::f64::consts::PI * 2.0);
        assert!(
            turns > 3.0,
            "thirty seconds of thinking turn the body several times ({turns:.1})"
        );
    }

    #[test]
    fn colours_are_threes_linear_values() {
        let [r, g, b] = linear(0xff7a3d);
        assert!((r - 1.0).abs() < 1e-6);
        assert!((g - 0.1946).abs() < 1e-3, "{g}");
        assert!((b - 0.0467).abs() < 1e-3, "{b}");
        assert!((disc_radius() - 0.91226).abs() < 1e-4);
    }
}

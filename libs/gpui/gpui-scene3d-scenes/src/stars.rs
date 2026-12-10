//! An EDR starfield: [`STARS`] points drawn additively as small Gaussian splats into linear light, a slow drift toward
//! them with an exposure ramp from a quarter of SDR white to four times it, so the bright stars pass white on an EDR
//! layer (put it inside [`vulpine_gpui_looks::passes::bloom::Bloom`] and
//! [`vulpine_gpui_looks::passes::edr_pass::EdrPass`]).
//!
//! - **The stars** ([`field`]): made in code from a fixed seed (no file): a position in a box ahead of the camera,
//!   a size, a power-law luminance (a few bright, most faint) and a color temperature from blue-white to orange.
//! - **The coverage term** ([`StarsControl::set_coverage`]): a star smaller than a pixel is drawn at the pixel's size
//!   with its peak scaled by its true area over the drawn one, so its energy holds and it does not shimmer as it
//!   crosses pixels; off, every sub-pixel star is drawn at full peak (the comparison).
//! - **At rest it draws nothing**: the drift plays [`DRIFT_S`] seconds and rests on its last frame; `replay` plays it
//!   again.
//!
//! omegaflow's starfield is the technique reference (re-derived; nothing copied).

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;

use vulpine_gpui_looks::passes::shaders::TimedShaders;
use vulpine_gpui_surface::profile::Profiled;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake};

/// The stars drawn.
pub const STARS: u32 = 20_000;
/// The drift's length, seconds.
pub const DRIFT_S: f64 = 8.0;
/// The exposure at the drift's start and end, multiples of each star's own luminance.
pub const EXPOSURE: (f32, f32) = (0.25, 4.0);
/// The brightest star's luminance at exposure 1 (multiples of SDR white): the field's peak is this times
/// [`EXPOSURE`]'s end.
pub const STAR_PEAK: f32 = 6.0;
/// The field's seed.
pub const SEED: u32 = 0x5eed_51a7;
/// How far the camera moves through the box in one drift (the box is 1 deep).
const TRAVEL: f32 = 0.35;

/// One star: where it is, how big and bright, and its color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Star {
    pub pos: [f32; 3],
    /// Its radius at depth 1, px.
    pub size: f32,
    /// Linear RGB times luminance.
    pub color: [f32; 3],
}

/// The bytes of one star in the vertex buffer: position, size, color, a pad (eight floats).
const STAR_BYTES: u64 = 32;

fn star_bytes(stars: &[Star]) -> Vec<u8> {
    stars
        .iter()
        .flat_map(|s| {
            [
                s.pos[0], s.pos[1], s.pos[2], s.size, s.color[0], s.color[1], s.color[2], 0.0,
            ]
        })
        .flat_map(f32::to_le_bytes)
        .collect()
}

/// xorshift32: a fixed, portable sequence.
fn next(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state >> 8) as f32 / (1u32 << 24) as f32
}

/// The field's stars from `seed`.
pub fn field(seed: u32, count: u32) -> Vec<Star> {
    let mut s = seed.max(1);
    (0..count)
        .map(|_| {
            let x = next(&mut s) * 2.0 - 1.0;
            let y = next(&mut s) * 2.0 - 1.0;
            let z = next(&mut s);
            let u = next(&mut s).max(1e-3);
            let lum = (0.003 / u.powf(1.8)).min(STAR_PEAK);
            let warm = next(&mut s);
            let tint = [0.70 + 0.30 * warm, 0.78 + 0.02 * warm, 1.0 - 0.45 * warm];
            Star {
                pos: [x * 1.6, y, z],
                size: 0.12 + 1.4 * next(&mut s).powi(4),
                color: tint.map(|c| c * lum),
            }
        })
        .collect()
}

/// The exposure `t` seconds into the drift (geometric from [`EXPOSURE`]'s start to its end).
pub fn exposure_at(t: f64) -> f32 {
    let k = (t / DRIFT_S).clamp(0.0, 1.0) as f32;
    EXPOSURE.0 * (EXPOSURE.1 / EXPOSURE.0).powf(k)
}

/// The window's handle (the caller wakes the view).
#[derive(Debug)]
pub struct StarsControl {
    coverage: AtomicBool,
    replay: AtomicBool,
    pub at_rest: AtomicBool,
}

impl StarsControl {
    pub fn new() -> Arc<StarsControl> {
        Arc::new(StarsControl {
            coverage: AtomicBool::new(true),
            replay: AtomicBool::new(true),
            at_rest: AtomicBool::new(false),
        })
    }

    /// The coverage term on or off; `true` when it changed.
    pub fn set_coverage(&self, on: bool) -> bool {
        self.coverage.swap(on, Relaxed) != on
    }

    pub fn coverage(&self) -> bool {
        self.coverage.load(Relaxed)
    }

    /// Plays the drift again from its start.
    pub fn replay(&self) {
        self.replay.store(true, Relaxed);
    }
}

const SHADER: &str = r#"
struct U {
    head: vec4f,   // width, height, travel, exposure
    look: vec4f,   // coverage (0 or 1), unused x3
};
@group(0) @binding(0) var<uniform> u: U;

struct StarIn {
    @location(0) pos: vec3f,
    @location(1) size: f32,
    @location(2) color: vec3f,
};

struct SplatOut {
    @builtin(position) pos: vec4f,
    @location(0) offset: vec2f,
    @location(1) color: vec3f,
    @location(2) sigma: f32,
};

const CORNERS = array<vec2f, 6>(
    vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
    vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0),
);

@vertex
fn vs_star(@builtin(vertex_index) vi: u32, s: StarIn) -> SplatOut {
    var o: SplatOut;
    let depth = 0.03 + fract(s.pos.z - u.head.z) * 0.97;
    let half_h = u.head.y * 0.5;
    let center = vec2f(s.pos.x, s.pos.y) / depth * 0.35;
    // Its true radius in px, and the drawn one (never under a pixel).
    let true_px = s.size / depth;
    let sigma = max(true_px, 1.0);
    var peak = 1.0;
    if (u.look.x > 0.5) { peak = min((true_px * true_px) / (sigma * sigma), 1.0); }
    let fade = smoothstep(0.03, 0.12, depth) * (1.0 - smoothstep(0.85, 1.0, depth));
    let reach = sigma * 3.0;
    let corner = CORNERS[vi];
    let px = center * half_h + corner * reach;
    o.pos = vec4f(px.x / (u.head.x * 0.5), px.y / half_h, 0.0, 1.0);
    o.offset = corner * reach;
    o.color = s.color * u.head.w * peak * fade * (0.35 + 0.65 * (1.0 - depth));
    o.sigma = sigma;
    return o;
}

@fragment
fn fs_star(i: SplatOut) -> @location(0) vec4f {
    let d2 = dot(i.offset, i.offset) / (i.sigma * i.sigma);
    return vec4f(i.color * exp(-0.5 * d2), 0.0);
}
"#;

/// The starfield as a linear-light scene.
pub struct Starfield {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    stars: wgpu::Buffer,
    control: Arc<StarsControl>,
    started: Option<f64>,
}

impl Starfield {
    /// The field drawing linear light into `format` (the bloom's or the EDR pass's source), steered by `control`.
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, control: Arc<StarsControl>) -> Starfield {
        let device = &gpu.device;
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("stars"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("stars"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_star"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: STAR_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32, 2 => Float32x3],
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_star"),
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
            label: Some("stars uniforms"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let data = star_bytes(&field(SEED, STARS));
        let stars = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stars"),
            size: data.len() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        gpu.queue.write_buffer(&stars, 0, &data);
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stars"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        Starfield {
            pipeline,
            uniforms,
            bind,
            stars,
            control,
            started: None,
        }
    }
}

impl Scene3d for Starfield {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        if self.control.replay.swap(false, Relaxed) {
            self.started = Some(f.now);
        }
        let t = self.started.map_or(DRIFT_S, |s| (f.now - s).min(DRIFT_S));
        let block = [
            f.size.0 as f32,
            f.size.1 as f32,
            TRAVEL * (t / DRIFT_S) as f32,
            exposure_at(t),
            if self.control.coverage() { 1.0 } else { 0.0 },
            0.0,
            0.0,
            0.0,
        ];
        let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
        f.gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("stars"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.002,
                            g: 0.0025,
                            b: 0.006,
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
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.stars.slice(..));
            pass.draw(0..6, 0..STARS);
        }
        if t < DRIFT_S {
            self.control.at_rest.store(false, Relaxed);
            Wake::Frame
        } else {
            self.started = None;
            self.control.at_rest.store(true, Relaxed);
            Wake::Idle
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        *self = Starfield::new(gpu, format, self.control.clone());
        true
    }
}

#[cfg(test)]
#[path = "stars_tests.rs"]
mod tests;

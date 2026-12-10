//! A ripple look: a small wave grid, driven at its centre by a level, whose wavefronts spread and bounce
//! off the pane's walls. The scheme is the textbook staggered pressure / velocity leapfrog for `p_t = -c^2 div v`,
//! `v_t = -grad p` with rigid walls and a faint damping (derived here from those two equations; acoustic_engine, GPL,
//! was not copied), stable under the 2D CFL bound ([`STEP`] is 0.9 of it). The grid is [`N`] x [`N`] on the CPU (a few
//! thousand cells a step); the field goes up as a 64 x 64 texture a frame.
//!
//! At rest it draws nothing: when the energy falls under [`REST_ENERGY`] with no drive the grid is cleared, painted
//! once, and the scene answers [`Wake::Idle`] until a level comes again.
//!
//! No type of this product appears here: a level in, the [`Scene3d`] trait out.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Arc;

use vulpine_gpui_looks::passes::shaders::TimedShaders;
use vulpine_gpui_surface::profile::Profiled;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake};

/// The grid's side, cells.
pub const N: usize = 64;
/// The time step in cell-widths per unit speed: 0.9 of the 2D CFL limit `1 / sqrt(2)`.
pub const STEP: f32 = 0.9 / std::f32::consts::SQRT_2;
/// The drive's wavelength, cells.
pub const WAVELENGTH: f32 = 9.0;
/// Steps per frame.
pub const STEPS_PER_FRAME: usize = 2;
/// The field's energy under which, undriven, the grid rests.
pub const REST_ENERGY: f32 = 1e-4;
/// Per-step loss (a faint damping so the pane settles).
const LOSS: f32 = 0.0012;

/// The leapfrog grid.
pub struct Grid {
    p: Vec<f32>,
    vx: Vec<f32>,
    vy: Vec<f32>,
    steps: u64,
}

impl Default for Grid {
    fn default() -> Self {
        Self::new()
    }
}

impl Grid {
    pub fn new() -> Grid {
        Grid {
            p: vec![0.0; N * N],
            vx: vec![0.0; (N + 1) * N],
            vy: vec![0.0; N * (N + 1)],
            steps: 0,
        }
    }

    pub fn pressure(&self) -> &[f32] {
        &self.p
    }

    /// Pressure squared summed (the field's energy to a constant).
    pub fn energy(&self) -> f32 {
        let kinetic: f32 = self.vx.iter().chain(&self.vy).map(|v| v * v).sum();
        let potential: f32 = self.p.iter().map(|p| p * p).sum();
        0.5 * (kinetic + potential)
    }

    pub fn clear(&mut self) {
        self.p.fill(0.0);
        self.vx.fill(0.0);
        self.vy.fill(0.0);
    }

    /// One step with a point source of strength `drive` at the centre.
    pub fn step(&mut self, drive: f32) {
        let k = 1.0 - LOSS;
        // v_t = -grad p, on the faces between cells; the wall faces (0 and N) keep v = 0 (rigid).
        for j in 0..N {
            for i in 1..N {
                let v = &mut self.vx[j * (N + 1) + i];
                *v = (*v - STEP * (self.p[j * N + i] - self.p[j * N + i - 1])) * k;
            }
        }
        for j in 1..N {
            for i in 0..N {
                let v = &mut self.vy[j * N + i];
                *v = (*v - STEP * (self.p[j * N + i] - self.p[(j - 1) * N + i])) * k;
            }
        }
        // p_t = -div v.
        for j in 0..N {
            for i in 0..N {
                let div = self.vx[j * (N + 1) + i + 1] - self.vx[j * (N + 1) + i]
                    + self.vy[(j + 1) * N + i]
                    - self.vy[j * N + i];
                self.p[j * N + i] = (self.p[j * N + i] - STEP * div) * k;
            }
        }
        let omega = std::f32::consts::TAU * STEP / WAVELENGTH;
        self.p[N / 2 * N + N / 2] += drive * (omega * self.steps as f32).sin();
        self.steps += 1;
    }
}

/// The window's handle: the level, 0..1.
#[derive(Debug)]
pub struct RippleControl {
    level: AtomicU32,
}

impl RippleControl {
    pub fn new() -> Arc<RippleControl> {
        Arc::new(RippleControl {
            level: AtomicU32::new(0),
        })
    }

    pub fn set_level(&self, level: f32) {
        self.level.store(level.clamp(0.0, 1.0).to_bits(), Relaxed);
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Relaxed))
    }
}

/// The field as bytes: a warm crest, a cool trough, a dark rest.
pub fn paint(p: &[f32]) -> Vec<u8> {
    p.iter()
        .flat_map(|&v| {
            let x = (v * 7.0).tanh();
            let (warm, cool) = (x.max(0.0), (-x).max(0.0));
            let c =
                |g: f32, w: f32, k: f32| ((g + w * warm + k * cool).clamp(0.0, 1.0) * 255.0) as u8;
            [
                c(0.04, 1.0, 0.1),
                c(0.04, 0.46, 0.55),
                c(0.05, 0.12, 0.9),
                255,
            ]
        })
        .collect()
}

/// The ripples as a scene.
pub struct RippleField {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    texture: wgpu::Texture,
    uniforms: wgpu::Buffer,
    grid: Grid,
    control: Arc<RippleControl>,
    resting: bool,
}

impl RippleField {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, control: Arc<RippleControl>) -> RippleField {
        let device = &gpu.device;
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ripple"),
            source: wgpu::ShaderSource::Wgsl(FIELD_SHADER.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ripple"),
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
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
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
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ripple field"),
            size: wgpu::Extent3d {
                width: N as u32,
                height: N as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ripple uniforms"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ripple"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        RippleField {
            pipeline,
            bind,
            texture,
            uniforms,
            grid: Grid::new(),
            control,
            resting: false,
        }
    }

    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    fn upload(&self, gpu: &Gpu) {
        gpu.queue.write_texture(
            self.texture.as_image_copy(),
            &paint(self.grid.pressure()),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(N as u32 * 4),
                rows_per_image: Some(N as u32),
            },
            wgpu::Extent3d {
                width: N as u32,
                height: N as u32,
                depth_or_array_layers: 1,
            },
        );
    }
}

const FIELD_SHADER: &str = r#"
struct U { size: vec4f };
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var field: texture_2d<f32>;
@group(0) @binding(2) var lin: sampler;

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) fc: vec4f) -> @location(0) vec4f {
    // The pane's largest centered square holds the grid; outside it the ground.
    let side = min(u.size.x, u.size.y);
    let uv = (fc.xy - 0.5 * (u.size.xy - vec2f(side))) / side;
    if (uv.x < 0.0 || uv.y < 0.0 || uv.x > 1.0 || uv.y > 1.0) { return vec4f(0.04, 0.04, 0.05, 1.0); }
    return textureSampleLevel(field, lin, uv, 0.0);
}
"#;

impl Scene3d for RippleField {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let level = self.control.level();
        let driven = level > 0.01;
        if driven || !self.resting {
            for _ in 0..STEPS_PER_FRAME {
                self.grid.step(level * 0.35);
            }
            self.resting = false;
            if !driven && self.grid.energy() < REST_ENERGY {
                self.grid.clear();
                self.resting = true;
            }
            self.upload(f.gpu);
        }
        let block: Vec<u8> = [f.size.0 as f32, f.size.1 as f32, 0.0, 0.0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        f.gpu.queue.write_buffer(&self.uniforms, 0, &block);
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ripple"),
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
        if self.resting {
            Wake::Idle
        } else {
            Wake::Frame
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        let (grid, resting) = (std::mem::take(&mut self.grid), self.resting);
        *self = RippleField::new(gpu, format, self.control.clone());
        self.grid = grid;
        self.resting = resting;
        self.upload(gpu);
        true
    }
}

#[cfg(test)]
#[path = "ripple_tests.rs"]
mod tests;

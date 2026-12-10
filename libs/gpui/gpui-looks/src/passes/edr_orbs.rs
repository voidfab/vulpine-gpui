//! Glowing orbs at set multiples of SDR white: the scene the EDR pass is judged on. Linear light for
//! [`super::edr_pass::SOURCE_FORMAT`]: a dark ground, a grid of orbs (one column a core peak, by default 1x, 2x and 4x
//! UI white; two rows, so [`super::edr_pass::Fit::Split`] puts the clipped row over the rolled one), each a white-hot
//! core inside an orange body and halo, and under each row a neutral ramp from black to the brightest core with a tick
//! at SDR white, where banding and the clip's edge show. The core's centre is exactly its peak, so the 1x column is UI
//! white and the others are the light past it. It draws once and rests.

use super::profile::Profiled;
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};

/// The most columns (core peaks) a scene draws.
pub const MAX_PEAKS: usize = 4;

/// A row's share of its height that is the ramp (the shader's `RAMP`).
const RAMP: f32 = 0.12;

/// The default columns: SDR white, twice it, four times it.
pub const PEAKS: [f32; 3] = [1.0, 2.0, 4.0];

const SHADER: &str = r#"
struct FullOut {
    @builtin(position) pos: vec4f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FullOut;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    return o;
}

struct U {
    peaks: vec4f,
    head: vec4f,   // width, height, columns, the brightest peak
};
@group(0) @binding(0) var<uniform> u: U;

// The body's orange and the core's hot orange, linear sRGB.
const BODY: vec3f = vec3f(0.62, 0.17, 0.035);
const HOT: vec3f = vec3f(1.0, 0.48, 0.16);
const GROUND: vec3f = vec3f(0.006, 0.007, 0.012);
// A row's share of its height that is the ramp.
const RAMP: f32 = 0.12;

@fragment
fn fs_orbs(i: FullOut) -> @location(0) vec4f {
    let p = i.pos.xy;
    let cols = max(u.head.z, 1.0);
    let row_h = u.head.y * 0.5;
    let row_y = p.y - floor(p.y / row_h) * row_h;
    // The ramp along the bottom of each row: black to the brightest core, a tick at SDR white.
    if (row_y > row_h * (1.0 - RAMP)) {
        let x = p.x / u.head.x;
        var v = x * u.head.w;
        let white_x = u.head.x / u.head.w;
        if (abs(p.x - white_x) < 1.0 && row_y < row_h * (1.0 - RAMP * 0.5)) { v = 0.0; }
        return vec4f(vec3f(v), 1.0);
    }
    let cell_w = u.head.x / cols;
    let col = min(floor(p.x / cell_w), cols - 1.0);
    let center = vec2f((col + 0.5) * cell_w, (floor(p.y / row_h) + 0.5 * (1.0 - RAMP)) * row_h);
    let radius = 0.36 * min(cell_w, row_h * (1.0 - RAMP));
    let d = length(p - center) / radius;
    let peak = u.peaks[u32(col)];
    // The core: the hot orange whitening at its centre, exactly `peak` there.
    let g = exp(-(d / 0.5) * (d / 0.5));
    let w = exp(-(d / 0.2) * (d / 0.2));
    let core = peak * g * mix(HOT, vec3f(1.0), w);
    // The body (a lit disc) and the halo past its edge, both fading where the core takes over.
    var body = vec3f(0.0);
    if (d < 1.0) { body = BODY * sqrt(1.0 - d * d); }
    let halo = HOT * 0.22 * sqrt(peak) * exp(-3.0 * max(d - 0.9, 0.0));
    let rgb = core + (1.0 - g) * (body + halo * select(0.35, 1.0, d >= 1.0));
    return vec4f(max(rgb, GROUND), 1.0);
}
"#;

/// The orbs, drawn once and at rest after.
pub struct Orbs {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    peaks: Vec<f32>,
}

impl Orbs {
    /// The orbs for `peaks` (multiples of SDR white, at most [`MAX_PEAKS`]), drawn into `format` (the EDR pass's
    /// source).
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, peaks: &[f32]) -> Orbs {
        let device = &gpu.device;
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("edr orbs"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("edr orbs"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_orbs"),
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
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("edr orbs uniforms"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("edr orbs"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let peaks = peaks.iter().take(MAX_PEAKS).map(|p| p.max(0.0)).collect();
        Orbs {
            pipeline,
            uniforms,
            bind,
            peaks,
        }
    }

    /// The brightest value the scene writes (its brightest core, and the ramp's end).
    pub fn peak(&self) -> f32 {
        self.peaks.iter().copied().fold(1.0, f32::max)
    }

    pub fn peaks(&self) -> &[f32] {
        &self.peaks
    }

    /// The centre of the orb in `row` (0 top) and `col`, pixels, on a drawable of `size`: where its peak is written.
    pub fn center(&self, size: (u32, u32), row: u32, col: u32) -> (u32, u32) {
        let cols = self.peaks.len().max(1) as f32;
        let cell_w = size.0 as f32 / cols;
        let row_h = size.1 as f32 * 0.5;
        let x = (col as f32 + 0.5) * cell_w;
        let y = (row as f32 + 0.5 * (1.0 - RAMP)) * row_h;
        (x.floor() as u32, y.floor() as u32)
    }
}

impl Scene3d for Orbs {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let mut peaks = [0f32; MAX_PEAKS];
        for (slot, p) in peaks.iter_mut().zip(&self.peaks) {
            *slot = *p;
        }
        let head = [
            f.size.0 as f32,
            f.size.1 as f32,
            self.peaks.len().max(1) as f32,
            self.peak(),
        ];
        let bytes: Vec<u8> = peaks
            .iter()
            .chain(&head)
            .flat_map(|v| v.to_le_bytes())
            .collect();
        f.gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
        let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("edr orbs"),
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
        Wake::Idle
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        let peaks = std::mem::take(&mut self.peaks);
        *self = Orbs::new(gpu, format, &peaks);
        true
    }
}

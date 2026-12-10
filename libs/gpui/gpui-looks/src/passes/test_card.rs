//! A color test card: every hue at every lightness over a gray ramp, drawn by one fragment shader, the source a
//! palette, LUT or colormap look is judged on (a hue sweep shows where a palette bands, the gray ramp how a colormap
//! runs). Library-shaped; it answers [`Wake::Idle`] after each frame (it never moves).
//!
//! The top four fifths sweep OkLCh hue 0..360 left to right at chroma 0.13, lightness 0.95 at the top down to 0.10,
//! clipped per channel to sRGB; the bottom fifth is the sRGB-encoded gray ramp, black at the left, white at the
//! right. [`TestCard::color`] is the CPU twin.

use super::profile::Profiled;
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::color::{self, Oklch};

/// The hue sweep's share of the card's height (the gray ramp takes the rest).
pub const SWEEP: f32 = 0.8;
/// The sweep's chroma.
pub const CHROMA: f32 = 0.13;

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

@group(0) @binding(0) var<uniform> size: vec4f;

fn encode(x: f32) -> f32 {
    if (x <= 0.0031308) { return 12.92 * x; }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

// Ottosson's Oklab to linear sRGB (crate::color::oklab_to_linear_srgb).
fn oklab_rgb(l: f32, a: f32, b: f32) -> vec3f {
    let l_ = l + 0.39633778 * a + 0.21580376 * b;
    let m_ = l - 0.105561346 * a - 0.06385417 * b;
    let s_ = l - 0.08948418 * a - 1.2914855 * b;
    let ll = l_ * l_ * l_;
    let mm = m_ * m_ * m_;
    let ss = s_ * s_ * s_;
    return vec3f(
        4.0767417 * ll - 3.3077116 * mm + 0.23096994 * ss,
        -1.268438 * ll + 2.6097574 * mm - 0.34131938 * ss,
        -0.0041960863 * ll - 0.7034186 * mm + 1.7076147 * ss,
    );
}

@fragment
fn fs_card(i: FullOut) -> @location(0) vec4f {
    let uv = i.pos.xy / size.xy;
    if (uv.y >= 0.8) {
        let g = clamp(uv.x, 0.0, 1.0);
        return vec4f(g, g, g, 1.0);
    }
    let h = uv.x * 6.2831855;
    let l = 0.95 - (uv.y / 0.8) * 0.85;
    let lin = clamp(oklab_rgb(l, 0.13 * cos(h), 0.13 * sin(h)), vec3f(0.0), vec3f(1.0));
    return vec4f(encode(lin.r), encode(lin.g), encode(lin.b), 1.0);
}
"#;

/// The test card: one pipeline and its size uniform.
pub struct TestCard {
    pipeline: wgpu::RenderPipeline,
    size: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

impl TestCard {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> TestCard {
        let device = &gpu.device;
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("test card"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("test card"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_card"),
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
        let size = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("test card size"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("test card"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: size.as_entire_binding(),
            }],
        });
        TestCard {
            pipeline,
            size,
            bind,
        }
    }

    /// The card's color at (u, v) (0..1 across and down), sRGB-encoded: the CPU twin of the shader.
    pub fn color(u: f32, v: f32) -> [f32; 3] {
        if v >= SWEEP {
            let g = u.clamp(0.0, 1.0);
            return [g, g, g];
        }
        let lch = Oklch {
            l: 0.95 - (v / SWEEP) * 0.85,
            c: CHROMA,
            h: u * 360.0,
        };
        color::oklab_to_linear_srgb(lch.to_oklab()).map(|x| color::encode(x.clamp(0.0, 1.0)))
    }
}

impl Scene3d for TestCard {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let size = [f.size.0 as f32, f.size.1 as f32, 0.0, 0.0];
        let bytes: Vec<u8> = size.iter().flat_map(|v| v.to_le_bytes()).collect();
        f.gpu.queue.write_buffer(&self.size, 0, &bytes);
        let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("test card"),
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
        *self = TestCard::new(gpu, format);
        true
    }
}

//! One nearest-pixel composite over the text atlas. Only the target and
//! its binding depend on the viewport; keep both pipelines across resizes.
use super::{wgpu, CellGrid, Frame, Gpu, Scene3d, WaterGrade, BUFFER};
use crate::passes::{diorama_pass::full_screen, history, post_pass, shaders::TimedShaders};

pub(super) struct Grade {
    pub size: (u32, u32),
    layers: Layers,
    sky: wgpu::RenderPipeline,
    sky_group: wgpu::BindGroup,
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
}

struct Layers {
    source: wgpu::TextureView,
    light: wgpu::TextureView,
    group: wgpu::BindGroup,
}

fn bind(
    gpu: &Gpu,
    size: (u32, u32),
    pipeline: &wgpu::RenderPipeline,
    uniforms: &wgpu::Buffer,
) -> Layers {
    let view = history::texture(&gpu.device, "pond cells", size, BUFFER);
    let quarter = (size.0.div_ceil(4), size.1.div_ceil(4));
    let light = history::texture(&gpu.device, "pond reflection", quarter, BUFFER);
    let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("pond"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&light),
            },
        ],
    });
    Layers {
        source: view,
        light,
        group,
    }
}

impl Grade {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, size: (u32, u32)) -> Self {
        let module = gpu
            .device
            .timed_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("pond"),
                source: wgpu::ShaderSource::Wgsl(include_str!("grade.wgsl").into()),
            });
        let pipeline = full_screen(&gpu.device, &module, ("vs", "fs_pond"), format);
        let sky = full_screen(&gpu.device, &module, ("vs", "fs_sky"), BUFFER);
        let uniforms = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pond light"),
            size: 6 * 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layers = bind(gpu, size, &pipeline, &uniforms);
        let sky_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pond sky"),
            layout: &sky.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 1,
                resource: uniforms.as_entire_binding(),
            }],
        });
        Self {
            size,
            layers,
            sky,
            sky_group,
            pipeline,
            uniforms,
        }
    }

    pub fn resize(&mut self, gpu: &Gpu, size: (u32, u32)) {
        self.size = size;
        self.layers = bind(gpu, size, &self.pipeline, &self.uniforms);
    }

    pub fn paint(&self, f: &mut Frame<'_>, grid: &mut CellGrid, m: WaterGrade, time: f32) {
        grid.draw(&mut Frame {
            gpu: f.gpu,
            encoder: f.encoder,
            target: &self.layers.source,
            format: BUFFER,
            size: self.size,
            scale: 1.,
            now: f.now,
        });
        let [a, b] = m.sky.map(gpui::Rgba::from);
        let [r, g, bg] = grid.style().ground.map(|x| f32::from(x) / 255.);
        let linear = !matches!(
            f.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
        );
        let block = [
            [
                f.size.0 as f32,
                f.size.1 as f32,
                time,
                f32::from(u8::from(linear)),
            ],
            [a.r, a.g, a.b, m.sky_amt],
            [b.r, b.g, b.b, m.mist],
            [m.glint, m.bloom, m.desat, m.exposure],
            [m.warm[0], m.warm[1], m.warm[2], m.contrast],
            [r, g, bg, m.vignette],
        ];
        let mut data = [0; 96];
        for (dest, v) in data
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(block.as_flattened())
        {
            *dest = v.to_le_bytes();
        }
        f.gpu.queue.write_buffer(&self.uniforms, 0, &data);
        for (target, label, pipeline, group) in [
            (
                &self.layers.light,
                "pond reflection",
                &self.sky,
                &self.sky_group,
            ),
            (f.target, "pond", &self.pipeline, &self.layers.group),
        ] {
            let mut pass = post_pass(f.encoder, target, label);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

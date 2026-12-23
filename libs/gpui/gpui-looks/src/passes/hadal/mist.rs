//! Light scattered by the spray. Sample the actual letter ink, so a
//! breaker passing in front of the lamp also cuts off its halo.
use super::{wgpu, CellGrid, Frame, Gpu, Scene3d, StormTide};
use crate::passes::{diorama_pass::full_screen, history, post_pass, shaders::TimedShaders};

pub(super) const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub(super) struct Mist {
    pipeline: wgpu::RenderPipeline,
    clock: wgpu::Buffer,
    source: Option<Plate>,
}

struct Plate {
    size: (u32, u32),
    cells: wgpu::TextureView,
    group: wgpu::BindGroup,
}

impl Mist {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let m = gpu
            .device
            .timed_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("hadal"),
                source: wgpu::ShaderSource::Wgsl(include_str!("mist.wgsl").into()),
            });
        Self {
            pipeline: full_screen(&gpu.device, &m, ("vs", "fs_hadal"), format),
            clock: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("hadal light"),
                size: 16,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            source: None,
        }
    }

    pub fn draw(&mut self, f: &mut Frame<'_>, grid: &mut CellGrid, tide: StormTide, rise: bool) {
        let device = &f.gpu.device;
        if self.source.as_ref().is_none_or(|p| p.size != f.size) {
            let cells = history::texture(device, "hadal", f.size, FORMAT);
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("hadal"),
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&cells),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.clock.as_entire_binding(),
                    },
                ],
            });
            self.source = Some(Plate {
                size: f.size,
                cells,
                group,
            });
        }
        let plate = self.source.as_ref().expect("allocated above");
        grid.draw(&mut Frame {
            gpu: f.gpu,
            encoder: f.encoder,
            target: &plate.cells,
            format: FORMAT,
            size: f.size,
            scale: 1.,
            now: f.now,
        });
        let linear = !matches!(
            f.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
        );
        let data = [
            tide.t,
            tide.flash,
            if rise { tide.eye } else { 0. },
            f32::from(u8::from(linear)),
        ];
        f.gpu
            .queue
            .write_buffer(&self.clock, 0, data.map(f32::to_le_bytes).as_flattened());
        let mut pass = post_pass(f.encoder, f.target, "hadal mist");
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &plate.group, &[]);
        pass.draw(0..3, 0..1);
    }
}

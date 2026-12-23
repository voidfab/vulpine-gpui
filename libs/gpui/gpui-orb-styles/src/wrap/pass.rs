//! A reusable intermediate color target. The optics always run at the
//! destination resolution even when the voice shader runs a rung lower.
use super::OpticsSettings;

pub struct OpticsPass {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    sampler: wgpu::Sampler,
    stage: Option<Stage>,
    format: wgpu::TextureFormat,
}

struct Stage {
    size: (u32, u32),
    image: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

impl OpticsPass {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let label = Some("orb optics");
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label,
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label,
            source: wgpu::ShaderSource::Wgsl(include_str!("../wrap.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label,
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
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            uniforms,
            sampler,
            stage: None,
            format,
        }
    }

    /// The host draws the unadorned face here, then calls `composite`.
    pub fn target(&mut self, device: &wgpu::Device, size: (u32, u32)) -> &wgpu::TextureView {
        if self.stage.as_ref().is_some_and(|s| s.size != size) {
            self.stage = None;
        }
        let stage = self.stage.get_or_insert_with(|| {
            let label = Some("orb behind glass");
            let image = device
                .create_texture(&wgpu::TextureDescriptor {
                    label,
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default());
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label,
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&image),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            Stage { size, image, bind }
        });
        &stage.image
    }

    pub fn composite(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        paint: OpticsPaint,
    ) {
        let stage = self
            .stage
            .as_ref()
            .expect("draw the source before its optics");
        let [ink, deep] = paint.palette.map(|rgb| rgb.map(|v| f32::from(v) / 255.));
        let (w, h) = paint.size;
        let pixel = (2. * paint.scale.max(1.)) / w.min(h).max(1) as f32;
        let block = [
            w as f32,
            h as f32,
            paint.settings.wrapper as u8 as f32,
            paint.seconds,
            ink[0],
            ink[1],
            ink[2],
            if paint.settings.theme_tint { 0.46 } else { 0. },
            deep[0],
            deep[1],
            deep[2],
            pixel,
        ];
        queue.write_buffer(
            &self.uniforms,
            0,
            block.map(f32::to_le_bytes).as_flattened(),
        );
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("orb optics"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &stage.bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// A host supplies its theme pair in sRGB, never PCM.
pub struct OpticsPaint {
    pub settings: OpticsSettings,
    pub size: (u32, u32),
    pub scale: f32,
    pub palette: [[u8; 3]; 2],
    pub seconds: f32,
}

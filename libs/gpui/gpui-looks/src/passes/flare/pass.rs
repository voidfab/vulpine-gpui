//! A baked flare on the GPU: [`FlarePass`] holds the two newest sprites as half-float textures and adds them over a
//! frame, cross-faded, with the light's own glare where its source is (`wgsl/flare.wgsl`).
//!
//! - **Two sprites.** [`FlarePass::set_sprite`] uploads a bake into the older of two textures; [`FlareDraw::fade`] is
//!   the share of the newest. A host that fades from 0 to 1 over a few frames turns a bake arriving into a ghost
//!   sliding to its new place instead of a jump, which is what makes a coarse bake a frame or two behind the hand
//!   read as the lens's own lag.
//! - **The light.** The bake holds the ghosts, not the source: [`FlareDraw::source`] draws its core, halo and streaks
//!   at the same exposure, so the ghosts and their light move as one.
//! - **Over a frame or alone.** With no [`FlareDraw::ground`] the pass loads the target and adds light to it (One/One);
//!   with one it clears and draws a dark vertical ground under the light, for a host with nothing else on the surface.
//! - **Rest.** The pass keeps no clock and asks for nothing: a host draws it when its light, its fade or its frame
//!   changes. An upload is one texture write (`px² × 8` bytes), at the bake's rate, never per frame.

use super::super::profile::Profiled;
use super::super::shaders::TimedShaders;
use super::super::wgpu;
use super::FlareSprite;

const SHADER: &str = crate::wgsl::FLARE;
/// The sprites' format: the bake's own half floats, filtered.
pub const SPRITE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// How one frame of a flare is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlareDraw {
    /// The middle of the sprite's square (the optical axis), target pixels.
    pub center: [f32; 2],
    /// The square's side, target pixels (the sensor square the bake covers).
    pub side: f32,
    /// The newest sprite's share, 0..1 (0: the one before it).
    pub fade: f32,
    /// The ghosts' exposure (a sprite's 99th percentile times this near 1.5 reads well: `1.5 / p99`).
    pub exposure: f32,
    /// Where the light is, target pixels (`None`: the ghosts alone).
    pub source: Option<[f32; 2]>,
    /// The glare's strength (1 is a bright point light).
    pub glare: f32,
    /// How many streaks the iris throws.
    pub streaks: f32,
    /// The ghosts' black point: this much of the exposed level is taken off, so the wide, even veil a lens throws
    /// beside its ghosts is cut and the ghosts stand on the dark (0: nothing cut).
    pub black: f32,
    /// The ghosts' saturation (1: as baked; above 1 widens the coatings' hues, which a bake holds only faintly).
    pub saturation: f32,
    /// The light's color.
    pub tint: [f32; 3],
    /// Pixels a point: the glare is sized in points.
    pub scale: f32,
    /// A dark ground under the light, its color at the top and at the bottom (display values); `None` adds the light
    /// to what the target holds.
    pub ground: Option<([f32; 3], [f32; 3])>,
}

impl Default for FlareDraw {
    fn default() -> Self {
        FlareDraw {
            center: [0.0, 0.0],
            side: 1.0,
            fade: 1.0,
            exposure: 1.0,
            source: None,
            glare: 1.0,
            streaks: 6.0,
            black: 0.0,
            saturation: 1.0,
            tint: [1.0, 1.0, 1.0],
            scale: 1.0,
            ground: None,
        }
    }
}

impl FlareDraw {
    /// The uniform block, as the shader reads it (`U` in `wgsl/flare.wgsl`).
    pub fn floats(&self, size: (u32, u32)) -> [f32; 24] {
        let source = self.source.unwrap_or([0.0, 0.0]);
        let glare = if self.source.is_some() {
            self.glare.max(0.0)
        } else {
            0.0
        };
        let (top, bottom) = self.ground.unwrap_or(([0.0; 3], [0.0; 3]));
        [
            self.center[0],
            self.center[1],
            self.side * 0.5,
            self.fade.clamp(0.0, 1.0),
            source[0],
            source[1],
            glare,
            self.exposure.max(0.0),
            self.tint[0],
            self.tint[1],
            self.tint[2],
            self.streaks,
            size.0 as f32,
            size.1 as f32,
            self.scale,
            if self.ground.is_some() { 1.0 } else { 0.0 },
            top[0],
            top[1],
            top[2],
            self.saturation.max(0.0),
            bottom[0],
            bottom[1],
            bottom[2],
            self.black.max(0.0),
        ]
    }
}

struct Slot {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: u32,
}

fn slot(device: &wgpu::Device, size: u32) -> Slot {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("flare sprite"),
        size: wgpu::Extent3d {
            width: size.max(1),
            height: size.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SPRITE_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Slot {
        texture,
        view,
        size: size.max(1),
    }
}

fn write(queue: &wgpu::Queue, slot: &Slot, rgba: &[u16]) {
    let bytes: Vec<u8> = rgba.iter().flat_map(|v| v.to_le_bytes()).collect();
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &slot.texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(slot.size * 8),
            rows_per_image: Some(slot.size),
        },
        wgpu::Extent3d {
            width: slot.size,
            height: slot.size,
            depth_or_array_layers: 1,
        },
    );
}

/// The two newest sprites of a flare and the pipeline that adds them over a frame.
pub struct FlarePass {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    sampler: wgpu::Sampler,
    slots: [Slot; 2],
    /// Which slot holds the newest sprite.
    newest: usize,
    bind: wgpu::BindGroup,
    uploads: usize,
}

impl FlarePass {
    /// A pass for targets of `format`, holding two dark sprites until a bake is set.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
    ) -> FlarePass {
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("flare"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("flare"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_flare"),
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
            label: Some("flare uniforms"),
            size: 96,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("flare sprite"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let slots = [slot(device, 1), slot(device, 1)];
        for dark in &slots {
            write(queue, dark, &[0; 4]);
        }
        let bind = Self::bind(device, &pipeline, &uniforms, &sampler, &slots, 0);
        FlarePass {
            pipeline,
            uniforms,
            sampler,
            slots,
            newest: 0,
            bind,
            uploads: 0,
        }
    }

    fn bind(
        device: &wgpu::Device,
        pipeline: &wgpu::RenderPipeline,
        uniforms: &wgpu::Buffer,
        sampler: &wgpu::Sampler,
        slots: &[Slot; 2],
        newest: usize,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("flare"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&slots[1 - newest].view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&slots[newest].view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    /// A new bake: it becomes the newest sprite and the one that was newest becomes the older ([`FlareDraw::fade`]
    /// goes from one to the other). A sprite whose rows do not fill its square is ignored.
    pub fn set_sprite(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, sprite: &FlareSprite) {
        let side = sprite.size.max(1);
        if sprite.rgba.len() != (side * side * 4) as usize {
            return;
        }
        let into = 1 - self.newest;
        if self.slots[into].size != side {
            self.slots[into] = slot(device, side);
        }
        write(queue, &self.slots[into], &sprite.rgba);
        self.newest = into;
        self.uploads += 1;
        self.bind = Self::bind(
            device,
            &self.pipeline,
            &self.uniforms,
            &self.sampler,
            &self.slots,
            self.newest,
        );
    }

    /// How many sprites have been uploaded.
    pub fn uploads(&self) -> usize {
        self.uploads
    }

    /// Adds the flare to `target` (`size` pixels): over what it holds, or over the draw's own ground on a cleared target.
    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        size: (u32, u32),
        draw: &FlareDraw,
    ) {
        let bytes: Vec<u8> = draw
            .floats(size)
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        queue.write_buffer(&self.uniforms, 0, &bytes);
        let mut pass = encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("flare"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if draw.ground.is_some() {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    } else {
                        wgpu::LoadOp::Load
                    },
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
}

#[cfg(test)]
#[path = "pass_tests.rs"]
mod tests;

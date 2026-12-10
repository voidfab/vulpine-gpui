//! Live marks on a host's own surface: [`MarkSlots`] draws any number of marks into one frame, each at its own size and
//! place, and redraws a mark only when its picture would change.
//!
//! A mark's shader fills a square target of its own size ([`super::mark`]), so several marks in one frame need a
//! picture each. `MarkSlots` keeps one per slot id (a small premultiplied texture and the style's renderer with its own
//! uniform block), asks [`super::Marks`] whether the slot's picture changes this frame, draws only those, and copies
//! every slot's picture to its place in the target in one pass. A resting mark costs its copy and nothing else: no
//! shader run, which is the point of a status mark that is still most of the time.
//!
//! The host owns the clock and the frame: it steps each [`super::MarkDriver`], hands the states in, and asks for the
//! next frame while any driver [`super::MarkDriver::needs_frame`] (0 frames at rest).

use std::collections::HashMap;

use super::{Mark, MarkState, Marks, MARK_STYLE};
use crate::render::{StyleRenderer, PICTURE_FORMAT};

/// One mark in a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkSlot<'a> {
    /// The slot's name: what its held picture is kept under.
    pub id: &'a str,
    pub which: Mark,
    /// The mark's side, points.
    pub size: f32,
    /// What this frame of it reads ([`super::MarkDriver::state`]).
    pub state: &'a MarkState,
    /// Its driver's [`super::MarkDriver::needs_frame`].
    pub live: bool,
    /// Its top left corner in the target, pixels.
    pub at: [f32; 2],
}

struct Held {
    renderer: StyleRenderer,
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
    px: u32,
}

const COPY: &str = r"
struct Out {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> Out {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: Out;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2f(p.x, 1.0 - p.y);
    return o;
}

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

@fragment
fn fs(i: Out) -> @location(0) vec4f {
    return textureSampleLevel(picture, samp, i.uv, 0.0);
}
";

/// Marks drawn into a host's frame, each slot's picture held until it changes.
pub struct MarkSlots {
    marks: Marks,
    held: HashMap<String, Held>,
    copy: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    redraws: u64,
}

impl MarkSlots {
    /// Slots for a target of `format`.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> MarkSlots {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mark slots"),
            source: wgpu::ShaderSource::Wgsl(COPY.into()),
        });
        // premultiplied over: a mark's picture is premultiplied, as every style's is
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let copy = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mark slots"),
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
                    blend: Some(wgpu::BlendState {
                        color: over,
                        alpha: over,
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
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mark slots"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        MarkSlots {
            marks: Marks::default(),
            held: HashMap::new(),
            copy,
            sampler,
            redraws: 0,
        }
    }

    fn hold(&self, device: &wgpu::Device, queue: &wgpu::Queue, px: u32) -> Held {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mark slot"),
            size: wgpu::Extent3d {
                width: px,
                height: px,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: PICTURE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mark slot"),
            layout: &self.copy.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        Held {
            renderer: StyleRenderer::new(device, queue, PICTURE_FORMAT, &MARK_STYLE),
            view,
            bind,
            px,
        }
    }

    /// Draws `slots` into `target` (`size` pixels) at `scale` pixels a point: each slot whose picture changes is drawn
    /// into its own picture first, then every slot's picture is laid over the target at its place. `clear` clears the
    /// target first (a host with nothing else on the surface); `None` lays the marks over what it holds. A form not
    /// drawn yet and a slot that does not lie inside the target are skipped. Answers how many pictures were redrawn.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        scale: f32,
        clear: Option<wgpu::Color>,
        slots: &[MarkSlot<'_>],
    ) -> usize {
        let mut redrawn = 0;
        let mut placed: Vec<(&str, [f32; 2], u32)> = Vec::with_capacity(slots.len());
        for slot in slots {
            if !slot.which.drawn() {
                continue;
            }
            let px = (slot.size * scale).round().max(1.0) as u32;
            if self.held.get(slot.id).is_none_or(|held| held.px != px) {
                // a new slot, or one whose size changed: a fresh picture, drawn whatever the last one was
                self.marks.forget(slot.id);
                let held = self.hold(device, queue, px);
                self.held.insert(slot.id.to_string(), held);
            }
            let Some(draw) = self
                .marks
                .mark(slot.id, slot.which, slot.size, scale, slot.state, slot.live)
            else {
                continue;
            };
            let held = &self.held[slot.id];
            if draw.redraw {
                held.renderer
                    .draw(encoder, queue, &held.view, &draw.uniforms);
                redrawn += 1;
            }
            let (x, y) = (slot.at[0].round(), slot.at[1].round());
            let inside = x >= 0.0
                && y >= 0.0
                && x + px as f32 <= size.0 as f32
                && y + px as f32 <= size.1 as f32;
            if inside {
                placed.push((slot.id, [x, y], px));
            }
        }
        self.redraws += redrawn as u64;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mark slots"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.copy);
        for (id, at, px) in placed {
            pass.set_viewport(at[0], at[1], px as f32, px as f32, 0.0, 1.0);
            pass.set_bind_group(0, &self.held[id].bind, &[]);
            pass.draw(0..3, 0..1);
        }
        redrawn
    }

    /// Lets go of a slot that is no longer shown (its picture and its renderer).
    pub fn forget(&mut self, id: &str) {
        self.marks.forget(id);
        self.held.remove(id);
    }

    /// How many slots are held.
    pub fn len(&self) -> usize {
        self.held.len()
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// How many pictures have been redrawn since the slots were made (a resting mark adds none).
    pub fn redraws(&self) -> u64 {
        self.redraws
    }
}

#[cfg(test)]
#[path = "slots_tests.rs"]
mod tests;

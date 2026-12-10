//! Diorama's printed-sticker post inside a surface3d view: any [`Scene3d`] with a cut-out subject drawn through
//! [`crate::diorama`]'s rules (coverage disc, grade, ink contour, edge-gated Bayer 8, a 64-color snap, a dissolving
//! rim), ported from diorama's `post.js` (MIT; the WGSL carries its license).
//!
//! - **How.** With a [`Diorama`] on, the scene draws into a texture of the drawable's size, then one full-screen pass
//!   draws the drawable, one post pixel (one device pixel, or a block of [`Diorama::pixel_pt`]) at a time. With the
//!   look off the scene draws straight to the drawable and the texture is let go.
//! - **Coverage.** From the scene's alpha; a scene that clears to an opaque ground names it as [`Diorama::key`].
//!   [`Diorama::reach`] widens its disc and [`Diorama::cut`] draws the die-cut rim from it.
//! - **Moved as paper**: [`DioramaControl::set_pose`] lifts, sways or squashes the sticker about its foot ([`PIVOT`]);
//!   its scene is drawn as it is and only where the post reads it moves. On a clear ground
//!   ([`crate::diorama::Backdrop::Clear`]) its shadow stays where it rests.
//! - **At rest it draws nothing.** The pass answers what its scene answers; a change of look draws one frame.
//! - **Timed.** One profiled render pass named `diorama`.
//! - **A distance field for the border and the shadow**: with the die-cut on a clear ground, the subject's covered
//!   pixels seed a jump flood (`diorama-flood`: a seed pass, then strides from the reach the border and the shadow need
//!   down to 1, and 1 again) into an `Rg16Uint` field of the nearest covered pixel; the post reads the border's edge
//!   (antialiased, [`crate::diorama::BORDER_REACH`]) and the shadow's fade ([`crate::diorama::SHADOW_BLUR_PT`]) from
//!   it.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::profile::{self, Profiled};
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::diorama::{
    Backdrop, Diorama, Pose, COLORS, CUT_FLOOR, CUT_INSIDE, CUT_SOLID, INK, INK_STRENGTH,
    SHADOW_BLUR_PT,
};

/// The uniform block's vec4s: the head, the key, the post pixel, the cut's thresholds, the ink, the sheet, the pose,
/// the pivot, the 64 colors.
pub const UNIFORM_VEC4S: usize = 8 + COLORS;

/// The sticker's foot, the pose's pivot: a share of the view's width and height (the fox stands on it).
pub const PIVOT: [f32; 2] = [0.5, 0.84];

/// Where the shadow falls from the sticker on a clear ground, points (right and down; more down than right, so it reads
/// under the sticker's foot).
pub const SHADOW_OFFSET: [f32; 2] = [1.0, 5.0];

/// The distance field's texels: the nearest covered pixel's coordinates (65535 when none is near).
const FIELD: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Uint;

/// The flood's strides are powers of two up to this one's (2^15 px, past any drawable).
const STRIDES: usize = 16;

/// The jump flood's strides for a field read out to `reach` device pixels, as powers of two (the stride is `1 << k`):
/// the one at or over half of it (strides from s down to 1 carry a seed up to 2s - 1 away), halved down to 1, then 1
/// again (the flood's usual last fix).
pub fn flood_strides(reach: f32) -> Vec<usize> {
    let top = ((reach * 0.5).max(1.0).ceil() as u32)
        .next_power_of_two()
        .trailing_zeros() as usize;
    let mut strides: Vec<usize> = (0..=top.min(STRIDES - 1)).rev().collect();
    strides.push(0);
    strides
}

/// A uniform block's offset between the flood's strides (wgpu's alignment).
const STRIDE_SLOT: u64 = 256;

#[derive(Debug, Default)]
struct Shared {
    look: Mutex<Option<Diorama>>,
    pose: Mutex<Pose>,
    passes: AtomicU64,
    plain: AtomicU64,
}

/// One view's diorama look, shared between the window (main thread) and the scene (the producer thread).
#[derive(Clone, Debug, Default)]
pub struct DioramaControl(Arc<Shared>);

/// What a [`DioramaPass`] drew.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DioramaCounts {
    pub passes: u64,
    pub plain: u64,
}

impl DioramaControl {
    pub fn new(look: Option<Diorama>) -> DioramaControl {
        let control = DioramaControl::default();
        control.set(look);
        control
    }

    /// Sets the look (`None`: off); `true` when it changed, so the window asks the view for a frame.
    pub fn set(&self, look: Option<Diorama>) -> bool {
        let mut held = self.0.look.lock().expect("diorama look lock poisoned");
        if *held == look {
            return false;
        }
        *held = look;
        true
    }

    pub fn look(&self) -> Option<Diorama> {
        *self.0.look.lock().expect("diorama look lock poisoned")
    }

    /// Moves the sticker as paper moves ([`Pose`], clamped); `true` when it changed, so the caller asks for a frame.
    /// The scene under it is drawn as it is.
    pub fn set_pose(&self, pose: Pose) -> bool {
        let pose = pose.clamped();
        let mut held = self.0.pose.lock().expect("diorama pose lock poisoned");
        if *held == pose {
            return false;
        }
        *held = pose;
        true
    }

    pub fn pose(&self) -> Pose {
        *self.0.pose.lock().expect("diorama pose lock poisoned")
    }

    pub fn counts(&self) -> DioramaCounts {
        DioramaCounts {
            passes: self.0.passes.load(Relaxed),
            plain: self.0.plain.load(Relaxed),
        }
    }
}

/// The uniform block for `look` posed at `pose` on a drawable of `size` pixels at `scale`. The cut's thresholds and the
/// ink are [`crate::diorama`]'s constants (the shader holds no copy of them).
pub fn uniforms(
    look: &Diorama,
    pose: Pose,
    size: (u32, u32),
    scale: f32,
) -> [[f32; 4]; UNIFORM_VEC4S] {
    let mut u = [[0f32; 4]; UNIFORM_VEC4S];
    let colors = look.palette.colors();
    let n = colors.len().min(COLORS);
    u[0] = [size.0 as f32, size.1 as f32, look.dither, n as f32];
    u[1] = match look.key {
        Some(k) => [k[0], k[1], k[2], 1.0],
        None => [0.0; 4],
    };
    u[2] = [
        look.pixel_px(scale),
        look.reach_scale(),
        f32::from(u8::from(look.cut)),
        look.border_px(scale),
    ];
    u[3] = [CUT_INSIDE, CUT_SOLID, CUT_FLOOR, INK_STRENGTH];
    u[4] = [INK[0], INK[1], INK[2], 0.0];
    let scale = if scale.is_finite() {
        scale.max(0.5)
    } else {
        1.0
    };
    u[5] = [
        f32::from(u8::from(look.backdrop == Backdrop::Clear)),
        look.grain_scale(),
        look.shadow_scale(),
        scale,
    ];
    let pose = pose.clamped();
    u[6] = [
        pose.lift * scale,
        pose.sway,
        pose.squash,
        SHADOW_BLUR_PT * scale,
    ];
    u[7] = [
        size.0 as f32 * PIVOT[0],
        size.1 as f32 * PIVOT[1],
        SHADOW_OFFSET[0] * scale,
        SHADOW_OFFSET[1] * scale,
    ];
    for (i, c) in colors.iter().take(n).enumerate() {
        u[8 + i] = [c[0], c[1], c[2], 1.0];
    }
    u
}

const SHADER: &str = crate::wgsl::DIORAMA;

struct Gpus {
    pipeline: wgpu::RenderPipeline,
    /// The distance field's seed pass and its flood step.
    seed: wgpu::RenderPipeline,
    flood: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    /// The flood's strides, one a slot: `1 << k` at slot k.
    strides: wgpu::Buffer,
}

/// One full-screen pipeline of the module: `vs` then `fs` into `format`.
fn full_screen(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    (vs, fs): (&str, &str),
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fs),
        layout: None,
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vs),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fs),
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
    })
}

fn resources(gpu: &Gpu, format: wgpu::TextureFormat) -> Gpus {
    let device = &gpu.device;
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("diorama"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline = full_screen(device, &module, ("vs_full", "fs_diorama"), format);
    let seed = full_screen(device, &module, ("vs_full", "fs_seed"), FIELD);
    let flood = full_screen(device, &module, ("vs_full", "fs_jfa"), FIELD);
    let strides = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("diorama flood strides"),
        size: STRIDE_SLOT * STRIDES as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut slots = vec![0u8; (STRIDE_SLOT as usize) * STRIDES];
    for k in 0..STRIDES {
        let at = k * STRIDE_SLOT as usize;
        slots[at..at + 4].copy_from_slice(&(1u32 << k).to_le_bytes());
    }
    gpu.queue.write_buffer(&strides, 0, &slots);
    let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("diorama uniforms"),
        size: (UNIFORM_VEC4S * 16) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    Gpus {
        pipeline,
        seed,
        flood,
        uniforms,
        strides,
    }
}

/// The scene's texture and the distance field's two (a flood step reads one and writes the other), with their bind
/// groups: the post's reading field 0 or 1, the seed pass's, a flood step's reading field 0 or 1.
struct Source {
    size: (u32, u32),
    view: wgpu::TextureView,
    fields: [wgpu::TextureView; 2],
    binds: [wgpu::BindGroup; 2],
    seed: wgpu::BindGroup,
    /// A flood step's, by the field it reads, then by its stride's slot.
    floods: [Vec<wgpu::BindGroup>; 2],
}

fn tex(view: &wgpu::TextureView) -> wgpu::BindingResource<'_> {
    wgpu::BindingResource::TextureView(view)
}

fn texture(
    device: &wgpu::Device,
    label: &str,
    size: (u32, u32),
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    entries: Vec<(u32, wgpu::BindingResource<'_>)>,
) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry<'_>> = entries
        .into_iter()
        .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("diorama"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

/// One full-screen draw of `pipeline` into `target` (cleared).
fn full_pass(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    group: &wgpu::BindGroup,
    target: &wgpu::TextureView,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("diorama-flood"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

/// A scene drawn through the diorama post while its [`DioramaControl`] has a look, and as itself while it has none.
pub struct DioramaPass<S> {
    inner: S,
    control: DioramaControl,
    format: wgpu::TextureFormat,
    gpus: Gpus,
    source: Option<Source>,
}

impl<S: Scene3d> DioramaPass<S> {
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        inner: S,
        control: DioramaControl,
    ) -> DioramaPass<S> {
        DioramaPass {
            inner,
            control,
            format,
            gpus: resources(gpu, format),
            source: None,
        }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    pub fn control(&self) -> &DioramaControl {
        &self.control
    }

    fn source(&mut self, device: &wgpu::Device, size: (u32, u32)) -> &Source {
        if self.source.as_ref().is_none_or(|s| s.size != size) {
            let view = texture(device, "diorama source", size, self.format);
            let fields = [
                texture(device, "diorama field", size, FIELD),
                texture(device, "diorama field", size, FIELD),
            ];
            let g = &self.gpus;
            let uniforms = || g.uniforms.as_entire_binding();
            let post = |field: &wgpu::TextureView| {
                bind(
                    device,
                    &g.pipeline,
                    vec![(0, uniforms()), (1, tex(&view)), (2, tex(field))],
                )
            };
            let flood = |field: &wgpu::TextureView| -> Vec<wgpu::BindGroup> {
                (0..STRIDES as u64)
                    .map(|k| {
                        let stride = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &g.strides,
                            offset: k * STRIDE_SLOT,
                            size: wgpu::BufferSize::new(16),
                        });
                        bind(device, &g.flood, vec![(3, tex(field)), (4, stride)])
                    })
                    .collect()
            };
            let source = Source {
                size,
                binds: [post(&fields[0]), post(&fields[1])],
                seed: bind(device, &g.seed, vec![(0, uniforms()), (1, tex(&view))]),
                floods: [flood(&fields[0]), flood(&fields[1])],
                view: view.clone(),
                fields,
            };
            self.source = Some(source);
        }
        self.source.as_ref().expect("made above")
    }
}

impl<S: Scene3d> Scene3d for DioramaPass<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let Some(look) = self.control.look() else {
            self.source = None;
            self.control.0.plain.fetch_add(1, Relaxed);
            return self.inner.draw(f);
        };
        let device = f.gpu.device.clone();
        let view = self.source(&device, f.size).view.clone();
        let wake = profile::group(f.encoder, "scene", |encoder| {
            let mut inner = Frame {
                gpu: f.gpu,
                encoder,
                target: &view,
                format: f.format,
                size: f.size,
                scale: f.scale,
                now: f.now,
            };
            self.inner.draw(&mut inner)
        });
        let block = uniforms(&look, self.control.pose(), f.size, f.scale);
        let bytes: Vec<u8> = block
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        f.gpu.queue.write_buffer(&self.gpus.uniforms, 0, &bytes);
        // The distance field, for the die-cut's border and its shadow on a clear ground
        let source = self.source.as_ref().expect("made above");
        let mut last = 0;
        // 1: on a clear ground the shadow reads the field too, die-cut or not
        if look.backdrop == Backdrop::Clear && (look.cut || look.shadow_scale() > 0.0) {
            // the border and the shadow's blur past it (the shadow's offset moves where it reads, not how far)
            let reach = block[2][3] + block[6][3];
            let gpus = &self.gpus;
            profile::group(f.encoder, "diorama-flood", |encoder| {
                full_pass(encoder, &gpus.seed, &source.seed, &source.fields[0]);
                for k in flood_strides(reach) {
                    let next = 1 - last;
                    full_pass(
                        encoder,
                        &gpus.flood,
                        &source.floods[last][k],
                        &source.fields[next],
                    );
                    last = next;
                }
            });
        }
        let bind = source.binds[last].clone();
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("diorama"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.gpus.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.control.0.passes.fetch_add(1, Relaxed);
        wake
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        if !self.inner.rebuild(gpu, format) {
            return false;
        }
        self.format = format;
        self.gpus = resources(gpu, format);
        self.source = None;
        true
    }
}

#[cfg(test)]
#[path = "diorama_pass_tests.rs"]
mod tests;

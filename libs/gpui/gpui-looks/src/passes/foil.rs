//! A holographic foil sticker: a card-shaped plane whose foil shifts hue with the angle it is seen at, its hues an
//! Oklch ramp at the edge of Display P3 (past sRGB), its glints written at up to [`GLINT`]x SDR white, as linear light
//! for [`super::edr_pass::EdrPass`].
//!
//! - **The card** is a rounded rectangle on a plane tilted about its two axes ([`FoilControl::set_tilt`]: the
//!   pointer's place, or a slow sweep), ray-traced per pixel in one full-screen pass (no mesh).
//! - **The foil**: the hue is a function of where on the card and of the view direction, so it slides as the card
//!   tilts; fine grating lines modulate it; the hues come from a 64-step ramp of `oklch(0.80 0.30 h)` mapped into P3
//!   by CSS Color 4's chroma reduction ([`crate::color::map_to_p3`]), or into sRGB to compare ([`Gamut`]).
//! - **The glints**: a key light's specular on the plane plus a sparkle grain (cells with their own facet normals
//!   that catch the light at a few angles), up to [`GLINT`]x white; the EDR pass fits them to the screen.
//! - **At rest it draws nothing**: a sweep plays [`SWEEP_S`] seconds then rests; a tilt from the pointer draws one
//!   frame.
//!
//! The foil's look follows holocloth's foil material (holoMaterial.ts) as a technique reference only, re-derived
//! here; the rounded box is the common signed-distance form.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::profile::Profiled;
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::color::{map_to_p3, map_to_srgb, oklab_to_linear_srgb, Oklch};

/// The brightest a glint is written, multiples of SDR white.
pub const GLINT: f32 = 5.0;
/// One sweep's length, seconds.
pub const SWEEP_S: f64 = 6.0;
/// The hue ramp's steps.
pub const RAMP: u32 = 64;
/// The ramp's Oklch lightness and chroma (the chroma is past sRGB at every hue and past P3 at most).
pub const RAMP_L: f32 = 0.80;
pub const RAMP_C: f32 = 0.30;

/// Which gamut the hue ramp is mapped into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Gamut {
    #[default]
    P3,
    Srgb,
}

impl Gamut {
    pub fn id(self) -> &'static str {
        match self {
            Gamut::P3 => "p3",
            Gamut::Srgb => "srgb",
        }
    }
}

/// The ramp's colors, linear (extended) sRGB: `oklch(RAMP_L RAMP_C h)` for `RAMP` hues mapped into `gamut`.
pub fn ramp(gamut: Gamut) -> Vec<[f32; 3]> {
    (0..RAMP)
        .map(|i| {
            let lab = Oklch {
                l: RAMP_L,
                c: RAMP_C,
                h: i as f32 * 360.0 / RAMP as f32,
            }
            .to_oklab();
            let mapped = match gamut {
                Gamut::P3 => map_to_p3(lab),
                Gamut::Srgb => map_to_srgb(lab),
            };
            oklab_to_linear_srgb(mapped)
        })
        .collect()
}

/// The window's handle on the card: its tilt, the sweep and the ramp's gamut (the caller wakes the view).
#[derive(Debug, Default)]
pub struct FoilControl {
    tilt: Mutex<(f32, f32)>,
    sweep: AtomicBool,
    gamut: AtomicU8,
    pub at_rest: AtomicBool,
}

impl FoilControl {
    pub fn new() -> Arc<FoilControl> {
        let c = FoilControl::default();
        c.sweep.store(true, Relaxed);
        Arc::new(c)
    }

    /// Tilts the card: `x` and `y` in -1..1 (the pointer across the stage), about 25 degrees at the edge.
    pub fn set_tilt(&self, x: f32, y: f32) {
        *self.tilt.lock().expect("foil tilt lock poisoned") =
            (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));
    }

    pub fn tilt(&self) -> (f32, f32) {
        *self.tilt.lock().expect("foil tilt lock poisoned")
    }

    /// Plays one slow sweep from the next frame.
    pub fn sweep(&self) {
        self.sweep.store(true, Relaxed);
    }

    pub fn set_gamut(&self, gamut: Gamut) -> bool {
        let code = u8::from(gamut == Gamut::Srgb);
        self.gamut.swap(code, Relaxed) != code
    }

    pub fn gamut(&self) -> Gamut {
        if self.gamut.load(Relaxed) == 1 {
            Gamut::Srgb
        } else {
            Gamut::P3
        }
    }
}

/// The sweep's tilt `t` seconds in: a slow figure eight that ends level.
pub fn sweep_tilt(t: f64) -> (f32, f32) {
    let k = (t / SWEEP_S).clamp(0.0, 1.0);
    let ease = (std::f64::consts::PI * k).sin();
    let a = std::f64::consts::TAU * k;
    (
        (a.sin() * ease) as f32,
        ((2.0 * a).sin() * 0.6 * ease) as f32,
    )
}

const SHADER: &str = crate::wgsl::FOIL;

/// The foil card as a linear-light scene.
pub struct Foil {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    control: Arc<FoilControl>,
    started: Option<f64>,
}

impl Foil {
    /// The card drawing linear light into `format` (the EDR pass's source), steered by `control`.
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, control: Arc<FoilControl>) -> Foil {
        let device = &gpu.device;
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("foil"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("foil"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_foil"),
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
            label: Some("foil uniforms"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let size = wgpu::Extent3d {
            width: RAMP,
            height: 2,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("foil ramp"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let texels: Vec<u8> = ramp(Gamut::P3)
            .into_iter()
            .chain(ramp(Gamut::Srgb))
            .flat_map(|[r, g, b]| [r, g, b, 1.0])
            .flat_map(f32::to_le_bytes)
            .collect();
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &texels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(RAMP * 16),
                rows_per_image: Some(2),
            },
            size,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("foil"),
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
            ],
        });
        Foil {
            pipeline,
            uniforms,
            bind,
            control,
            started: None,
        }
    }

    pub fn control(&self) -> &Arc<FoilControl> {
        &self.control
    }
}

impl Scene3d for Foil {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        if self.control.sweep.swap(false, Relaxed) {
            self.started = Some(f.now);
        }
        let swept = self.started.map(|s| f.now - s);
        let (tx, ty) = match swept {
            Some(t) if t < SWEEP_S => sweep_tilt(t),
            _ => self.control.tilt(),
        };
        let row = if self.control.gamut() == Gamut::Srgb {
            1.0
        } else {
            0.0
        };
        let block = [
            f.size.0 as f32,
            f.size.1 as f32,
            tx,
            ty,
            GLINT,
            RAMP as f32,
            row,
            0.0,
        ];
        let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
        f.gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("foil"),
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
        match swept {
            Some(t) if t < SWEEP_S => {
                self.control.at_rest.store(false, Relaxed);
                Wake::Frame
            }
            _ => {
                self.started = None;
                self.control.at_rest.store(true, Relaxed);
                Wake::Idle
            }
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        *self = Foil::new(gpu, format, self.control.clone());
        true
    }
}

#[cfg(test)]
#[path = "foil_tests.rs"]
mod tests;

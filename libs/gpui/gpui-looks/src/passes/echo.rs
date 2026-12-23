//! Echo over a surface3d scene: one-tap video feedback drawn behind the scene's own frame, the previous frame zoomed,
//! turned and shifted under the new one, through `crate::echo`'s soft rail. A window opts in by wrapping its scene in
//! an [`EchoPass`] with an [`EchoSource`] (what drives the loop each frame: the host's own, [`crate::echo::EchoDrive`]
//! for a voice).
//!
//! - **How.** While the loop runs, the scene draws into a seed texture of the drawable's format; one full-screen pass
//!   reads the seed and the previous loop frame and writes the next loop frame (half floats, [`LOOP_FORMAT`]) and the
//!   drawable at once (two targets). The two loop frames swap each frame.
//! - **At rest it costs nothing.** Once the source is at zero gain the pass lets go of its textures on that frame and
//!   the scene draws straight onto the drawable, as if unwrapped, and the pass answers the scene's wake: 0 frames at
//!   rest. While the gain is above zero it asks for frames until the loop settles ([`Echo::settled`]).
//! - **Later** (review, not this slice): resize buckets, so a window being resized does not make its textures again
//!   each frame; premultiplied colour past SDR white on an EDR drawable (the alpha rails at 1 while the colour rails
//!   at the headroom).
//! - **Timed** as `echo` (vulpine-gpui-surface's profile mode).
//!
//! Cost while running: the seed (the drawable's format) and two half-float loop frames at the drawable's size, and one
//! full-screen pass of three taps a pixel.

use super::profile::{self, Profiled};
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};

pub use crate::echo::{
    inside, rail, Affine2, Echo, EchoDrive, EchoIn, EchoLook, Twin, EPSILON, UNIFORM_FLOATS,
};

/// The loop's own frames: half floats, so a fading echo keeps its low bits.
pub const LOOP_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// What drives the loop: this frame's settings at `now` (seconds). [`Echo::OFF`] lets the loop unwind and rest.
pub trait EchoSource: 'static {
    fn echo(&mut self, now: f64) -> Echo;

    /// Fade the displayed trail to an inscribed circle. The scene itself and
    /// the signal in the feedback loop keep their full rectangular extent.
    fn round_aperture(&self) -> bool {
        false
    }
}

impl<F: FnMut(f64) -> Echo + 'static> EchoSource for F {
    fn echo(&mut self, now: f64) -> Echo {
        self(now)
    }
}

const SHADER: &str = crate::wgsl::ECHO;

struct Pipes {
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    sampler: wgpu::Sampler,
}

fn pipes(gpu: &Gpu, format: wgpu::TextureFormat) -> Pipes {
    let device = &gpu.device;
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("echo"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let target = |format| {
        Some(wgpu::ColorTargetState {
            format,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })
    };
    let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("echo"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_echo"),
            targets: &[target(LOOP_FORMAT), target(format)],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    });
    Pipes {
        format,
        pipeline,
        uniforms: device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("echo uniforms"),
            size: (UNIFORM_FLOATS * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }),
        sampler: device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("echo"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        }),
    }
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
                width: size.0.max(1),
                height: size.1.max(1),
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

/// The seed, the two loop frames and the pass's bind group for each (`binds[i]` reads `loops[i]` as the previous
/// frame and is drawn into `loops[1 - i]`).
struct Targets {
    size: (u32, u32),
    format: wgpu::TextureFormat,
    seed: wgpu::TextureView,
    loops: [wgpu::TextureView; 2],
    binds: [wgpu::BindGroup; 2],
    /// The loop frame that holds the last frame drawn.
    last: usize,
}

impl Targets {
    fn new(device: &wgpu::Device, pipes: &Pipes, size: (u32, u32)) -> Targets {
        let seed = texture(device, "echo seed", size, pipes.format);
        let loops = [
            texture(device, "echo loop", size, LOOP_FORMAT),
            texture(device, "echo loop", size, LOOP_FORMAT),
        ];
        let bind = |prev: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("echo"),
                layout: &pipes.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: pipes.uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&seed),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(prev),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&pipes.sampler),
                    },
                ],
            })
        };
        let binds = [bind(&loops[0]), bind(&loops[1])];
        Targets {
            size,
            format: pipes.format,
            seed,
            loops,
            binds,
            last: 0,
        }
    }
}

/// A scene with its echo behind it, as its [`EchoSource`] says.
pub struct EchoPass<S, E> {
    inner: S,
    source: E,
    pipes: Pipes,
    targets: Option<Targets>,
    /// The last frame's settings and the bound on its change.
    state: Echo,
    /// The scene asked for another frame last time (so this frame's seed may differ).
    inner_moving: bool,
}

impl<S: Scene3d, E: EchoSource> EchoPass<S, E> {
    /// Wraps `inner` (built on `gpu` for the drawable's `format`, as it would be unwrapped).
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, inner: S, source: E) -> EchoPass<S, E> {
        EchoPass {
            inner,
            source,
            pipes: pipes(gpu, format),
            targets: None,
            state: Echo::OFF,
            inner_moving: true,
        }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    pub fn source_mut(&mut self) -> &mut E {
        &mut self.source
    }

    /// The last frame's settings and the bound on its change.
    pub fn state(&self) -> Echo {
        self.state
    }

    /// The loop holds its textures (it is running or unwinding).
    pub fn running(&self) -> bool {
        self.targets.is_some()
    }
}

impl<S: Scene3d, E: EchoSource> Scene3d for EchoPass<S, E> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let next = self.source.echo(f.now);
        // No echo this frame: at zero gain the loop's frame is the seed alone, so the scene draws straight onto the
        // drawable and the textures are let go on this very frame (whether the scene still moves or not).
        if next.gain <= 0.0 {
            self.targets = None;
            self.state = Echo {
                residue: 0.0,
                ..next
            };
            let wake = self.inner.draw(f);
            self.inner_moving = wake == Wake::Frame;
            return wake;
        }
        if self.pipes.format != f.format {
            self.pipes = pipes(f.gpu, f.format);
            self.targets = None;
        }
        let fresh = self
            .targets
            .as_ref()
            .is_none_or(|t| t.size != f.size || t.format != f.format);
        if fresh {
            self.targets = Some(Targets::new(&f.gpu.device, &self.pipes, f.size));
        }
        let t = self.targets.as_mut().expect("made above");
        let wake = profile::group(f.encoder, "scene", |encoder| {
            let mut inner = Frame {
                gpu: f.gpu,
                encoder,
                target: &t.seed,
                format: f.format,
                size: f.size,
                scale: f.scale,
                now: f.now,
            };
            self.inner.draw(&mut inner)
        });
        let moved = fresh || self.inner_moving || wake == Wake::Frame;
        self.inner_moving = wake == Wake::Frame;
        self.state = self.state.advance(next, moved);
        let mut bytes = [0u8; UNIFORM_FLOATS * 4];
        let mut uniforms = self.state.uniforms(f.size);
        if self.source.round_aperture() {
            uniforms[11] = 1.; // hue0.w
        }
        for (out, v) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(uniforms) {
            *out = v.to_le_bytes();
        }
        f.gpu.queue.write_buffer(&self.pipes.uniforms, 0, &bytes);
        let into = 1 - t.last;
        let clear = wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            store: wgpu::StoreOp::Store,
        };
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("echo"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &t.loops[into],
                        depth_slice: None,
                        resolve_target: None,
                        ops: clear,
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: f.target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: clear,
                    }),
                ],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipes.pipeline);
            pass.set_bind_group(0, &t.binds[t.last], &[]);
            pass.draw(0..3, 0..1);
        }
        t.last = into;
        if wake == Wake::Frame || !self.state.settled() {
            Wake::Frame
        } else {
            Wake::Idle
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        if !self.inner.rebuild(gpu, format) {
            return false;
        }
        self.pipes = pipes(gpu, format);
        self.targets = None;
        self.state = Echo::OFF;
        self.inner_moving = true;
        true
    }

    fn deadline(&self) -> Option<std::time::Duration> {
        self.inner.deadline()
    }
}

#[cfg(test)]
#[path = "echo_tests.rs"]
mod tests;

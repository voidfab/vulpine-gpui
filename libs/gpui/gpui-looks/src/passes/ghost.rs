//! Phosphor ghosting over a surface3d scene: the CRT family's persistence, a moving picture leaving a trail that fades
//! over a few frames. A window opts in by wrapping its scene in a [`GhostPass`] with a [`GhostControl`] (the
//! persistence; [`crate::ghost::Ghost::OFF`] steps aside). The rule is [`crate::ghost`]'s, run in WGSL
//! (`wgsl/ghost.wgsl`), over the previous-frame buffer ([`super::history`]).
//!
//! - **How.** While a trail can show, the scene draws into a seed texture of the drawable's format; one full-screen
//!   pass reads the seed and the last shown frame and writes the next shown frame into the history (half floats) and
//!   the drawable at once (two targets).
//! - **At rest it costs nothing.** With the ghost off, under Reduce Motion, or once a trail has faded under
//!   [`crate::ghost::SETTLED`] since the scene last moved (the share left, counted from the fades the shader applied,
//!   so a long frame gap or a persistence raised mid-trail is counted as drawn), the pass lets go of
//!   its textures and the scene draws straight onto the drawable: 0 frames at rest. A frame the pass asked for only to
//!   fade a trail is not read as motion, so a still scene settles.
//! - **Timed** as `ghost` (vulpine-gpui-surface's profile mode).
//!
//! Cost while a trail shows: the seed (the drawable's format) and two half-float frames at the drawable's size, and one
//! full-screen pass of two loads a pixel.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::history::{self, History};
use super::profile::{self, Profiled};
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::ghost::Ghost;

/// The history's format: half floats, so a fading trail keeps its low bits.
pub const HISTORY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

const SHADER: &str = crate::wgsl::GHOST;

#[derive(Debug)]
struct Shared {
    ghost: Mutex<Ghost>,
    reduce_motion: AtomicBool,
    trails: AtomicU64,
    released: AtomicU64,
}

/// One view's phosphor, shared between the window (main thread) and the scene (the producer thread).
#[derive(Clone, Debug)]
pub struct GhostControl(Arc<Shared>);

/// What a [`GhostPass`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GhostCounts {
    /// Frames drawn through the trail pass.
    pub trails: u64,
    /// Times the pass let go of its textures (a trail settled, the ghost went off).
    pub released: u64,
}

impl GhostControl {
    pub fn new(ghost: Ghost) -> GhostControl {
        GhostControl(Arc::new(Shared {
            ghost: Mutex::new(ghost),
            reduce_motion: AtomicBool::new(false),
            trails: AtomicU64::new(0),
            released: AtomicU64::new(0),
        }))
    }

    /// The phosphor from the next frame on.
    pub fn set(&self, ghost: Ghost) {
        *self.0.ghost.lock().expect("ghost lock poisoned") = ghost;
    }

    pub fn ghost(&self) -> Ghost {
        *self.0.ghost.lock().expect("ghost lock poisoned")
    }

    /// Under Reduce Motion a trail is motion: the pass steps aside.
    pub fn set_reduce_motion(&self, on: bool) {
        self.0.reduce_motion.store(on, Relaxed);
    }

    pub fn reduce_motion(&self) -> bool {
        self.0.reduce_motion.load(Relaxed)
    }

    pub fn counts(&self) -> GhostCounts {
        GhostCounts {
            trails: self.0.trails.load(Relaxed),
            released: self.0.released.load(Relaxed),
        }
    }
}

impl Default for GhostControl {
    fn default() -> Self {
        GhostControl::new(Ghost::OFF)
    }
}

struct Pipes {
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
}

fn pipes(gpu: &Gpu, format: wgpu::TextureFormat) -> Pipes {
    let device = &gpu.device;
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("ghost"),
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
        label: Some("ghost"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_ghost"),
            targets: &[target(HISTORY_FORMAT), target(format)],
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
            label: Some("ghost uniforms"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }),
    }
}

/// The seed, the history and a bind group for each of its frames (`binds[i]` reads `frames[i]` as the last frame).
struct Targets {
    seed: wgpu::TextureView,
    history: History,
    binds: [wgpu::BindGroup; 2],
}

impl Targets {
    fn new(device: &wgpu::Device, pipes: &Pipes, size: (u32, u32)) -> Targets {
        let seed = history::texture(device, "ghost seed", size, pipes.format);
        let history = History::new(device, "ghost history", size, HISTORY_FORMAT);
        let bind = |prev: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ghost"),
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
                ],
            })
        };
        let binds = [bind(&history.frames()[0]), bind(&history.frames()[1])];
        Targets {
            seed,
            history,
            binds,
        }
    }
}

/// A scene shown on a phosphor that remembers.
pub struct GhostPass<S> {
    inner: S,
    control: GhostControl,
    pipes: Pipes,
    targets: Option<Targets>,
    /// The scene asked for another frame last time (so this frame's picture may differ from the last shown).
    inner_moving: bool,
    /// The last frame was asked only to fade a trail (the scene was still).
    settling: bool,
    /// What is left of the brightest trail since the scene last moved: 1 on a moved frame, times each frame's fade
    /// after (the fade the shader applied, so a long gap or a persistence changed mid-trail is counted as drawn).
    left: f32,
    /// The last frame's clock.
    last_now: Option<f64>,
}

impl<S: Scene3d> GhostPass<S> {
    /// Wraps `inner` (built on `gpu` for the drawable's `format`, as it would be unwrapped).
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        inner: S,
        control: GhostControl,
    ) -> GhostPass<S> {
        GhostPass {
            inner,
            control,
            pipes: pipes(gpu, format),
            targets: None,
            inner_moving: true,
            settling: false,
            left: 0.0,
            last_now: None,
        }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    pub fn control(&self) -> &GhostControl {
        &self.control
    }

    /// The pass holds its textures (a trail can show).
    pub fn running(&self) -> bool {
        self.targets.is_some()
    }

    fn release(&mut self) {
        if self.targets.take().is_some() {
            self.control.0.released.fetch_add(1, Relaxed);
        }
        self.settling = false;
        self.left = 0.0;
    }
}

impl<S: Scene3d> Scene3d for GhostPass<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let ghost = self.control.ghost();
        let dt = self.last_now.map_or(1.0 / 60.0, |t| f.now - t);
        self.last_now = Some(f.now);
        if !ghost.on() || self.control.reduce_motion() {
            self.release();
            let wake = self.inner.draw(f);
            self.inner_moving = wake == Wake::Frame;
            return wake;
        }
        // A still scene redrawn with no trail held (a slider's tick, a chip's press): the scene alone, no textures made.
        // The history is made on the frame after the scene asks for one.
        if self.targets.is_none() && !self.inner_moving {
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
            .is_none_or(|t| !t.history.fits(f.size, HISTORY_FORMAT));
        if fresh {
            self.targets = Some(Targets::new(&f.gpu.device, &self.pipes, f.size));
            self.settling = false;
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
        // The picture may differ from the last shown one unless this frame was asked only to fade a trail of a still
        // scene; a fresh history has no last frame, so no trail.
        let moved = !fresh && (self.inner_moving || wake == Wake::Frame || !self.settling);
        self.inner_moving = wake == Wake::Frame;
        let fade = if fresh { 0.0 } else { ghost.fade(dt) };
        self.left = if moved { fade } else { self.left * fade };
        let mut bytes = [0u8; 16];
        bytes[..4].copy_from_slice(&fade.to_le_bytes());
        f.gpu.queue.write_buffer(&self.pipes.uniforms, 0, &bytes);
        let clear = wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            store: wgpu::StoreOp::Store,
        };
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ghost"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: t.history.next(),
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
            pass.set_bind_group(0, &t.binds[t.history.last()], &[]);
            pass.draw(0..3, 0..1);
        }
        t.history.advance();
        self.control.0.trails.fetch_add(1, Relaxed);
        if wake == Wake::Frame {
            self.settling = false;
            Wake::Frame
        } else if self.left >= crate::ghost::SETTLED {
            self.settling = true;
            Wake::Frame
        } else {
            self.release();
            Wake::Idle
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        if !self.inner.rebuild(gpu, format) {
            return false;
        }
        self.pipes = pipes(gpu, format);
        self.release();
        self.inner_moving = true;
        self.last_now = None;
        true
    }

    fn deadline(&self) -> Option<std::time::Duration> {
        self.inner.deadline()
    }
}

#[cfg(test)]
#[path = "ghost_tests.rs"]
mod tests;

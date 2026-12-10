//! The datamosh hand-over over a surface3d scene: when the host hands the view a new scene (a new look over the same
//! picture), the outgoing frame is held still and the incoming one is decoded onto it as a block codec would: the old
//! texture dragged along the new frame's shapes, healing block by block back to the clean incoming look. The rules are
//! [`crate::mosh`]'s, run in WGSL (`wgsl/mosh.wgsl`), over the previous-frame buffer ([`super::history`], the held
//! accumulator).
//!
//! - **How.** [`MoshPass::hand_over`] queues the next scene. On the next frame the outgoing scene draws once into the
//!   reference texture, the incoming one takes its place, and for [`MoshControl`]'s duration each frame: the incoming
//!   scene draws into a texture of the drawable's format, one pass matches its blocks against the reference (one
//!   fragment a block, into a small half-float motion target, two swapped each frame so a block's heal is latched in the
//!   fourth channel) and one full-screen pass decodes the accumulator's next
//!   frame and the drawable at once (two targets). At the end every block has healed, the frame is the incoming
//!   scene's own, and the textures are let go.
//! - **At rest it costs nothing.** With no hand-over running the scene draws straight onto the drawable and the pass
//!   answers what the scene answers: 0 frames at rest. With no mosh picked, or under Reduce Motion, a hand-over is a
//!   swap (the new look at once).
//! - **Timed** as `mosh me` and `mosh decode` (vulpine-gpui-surface's profile mode).
//!
//! Cost while a hand-over runs (about a second, a window event, never the turn path): two textures of the drawable's
//! format, two half-float frames and two motion targets (a texel a block), the outgoing scene drawn once, the incoming
//! one each frame, and per block (2 search + 1)² candidates of nine taps.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::history::{self, History};
use super::profile::{self, Profiled};
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::mosh::{Mosh, HEAL_ALL, LENGTH_BIAS};

pub use crate::mosh::DURATION;

/// The accumulator's format: half floats.
pub const ACC_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The motion target's format: a block's motion (px, whole), its match error and its heal latch.
pub const MOTION_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

const SHADER: &str = crate::wgsl::MOSH;
const UNIFORM_BYTES: u64 = 48;

#[derive(Debug)]
struct Shared {
    mosh: Mutex<Option<(Mosh, f64)>>,
    reduce_motion: AtomicBool,
    runs: AtomicU64,
    frames: AtomicU64,
}

/// One view's hand-over, shared between the window (main thread) and the scene (the producer thread).
#[derive(Clone, Debug)]
pub struct MoshControl(Arc<Shared>);

/// What a [`MoshPass`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MoshCounts {
    /// Hand-overs moshed.
    pub runs: u64,
    /// Frames drawn through the mosh.
    pub frames: u64,
}

impl MoshControl {
    /// `mosh` over `duration` seconds on every hand-over, or none (a hand-over is a swap).
    pub fn new(mosh: Option<(Mosh, f64)>) -> MoshControl {
        MoshControl(Arc::new(Shared {
            mosh: Mutex::new(mosh),
            reduce_motion: AtomicBool::new(false),
            runs: AtomicU64::new(0),
            frames: AtomicU64::new(0),
        }))
    }

    /// The mosh from the next hand-over on (a running one finishes as it began).
    pub fn set(&self, mosh: Option<(Mosh, f64)>) {
        *self.0.mosh.lock().expect("mosh lock poisoned") = mosh;
    }

    pub fn mosh(&self) -> Option<(Mosh, f64)> {
        *self.0.mosh.lock().expect("mosh lock poisoned")
    }

    /// Under Reduce Motion a hand-over is a swap.
    pub fn set_reduce_motion(&self, on: bool) {
        self.0.reduce_motion.store(on, Relaxed);
    }

    pub fn reduce_motion(&self) -> bool {
        self.0.reduce_motion.load(Relaxed)
    }

    pub fn counts(&self) -> MoshCounts {
        MoshCounts {
            runs: self.0.runs.load(Relaxed),
            frames: self.0.frames.load(Relaxed),
        }
    }
}

impl Default for MoshControl {
    fn default() -> Self {
        MoshControl::new(None)
    }
}

struct Pipes {
    format: wgpu::TextureFormat,
    me: wgpu::RenderPipeline,
    decode: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
}

fn pipes(gpu: &Gpu, format: wgpu::TextureFormat) -> Pipes {
    let device = &gpu.device;
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("mosh"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let target = |format| {
        Some(wgpu::ColorTargetState {
            format,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })
    };
    let pipeline = |label, entry, targets: &[Option<wgpu::ColorTargetState>]| {
        device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(entry),
                targets,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
    };
    Pipes {
        format,
        me: pipeline("mosh me", "fs_me", &[target(MOTION_FORMAT)]),
        decode: pipeline(
            "mosh decode",
            "fs_decode",
            &[target(ACC_FORMAT), target(format)],
        ),
        uniforms: device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mosh uniforms"),
            size: UNIFORM_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }),
    }
}

/// The hand-over's textures and bind groups. The motion target is two, swapped each frame: frame `k` matches into
/// `motion[k % 2]` and reads the other's fourth channel, the heal latch. `me[i]` writes `motion[i]`; `decode[i][0]` reads
/// `motion[i]` and the reference as the accumulator (the first frame), `decode[i][1 + j]` the history's frame `j`.
struct Targets {
    size: (u32, u32),
    cur: wgpu::TextureView,
    reference: wgpu::TextureView,
    motion: [wgpu::TextureView; 2],
    history: History,
    me: [wgpu::BindGroup; 2],
    decode: [[wgpu::BindGroup; 3]; 2],
}

impl Targets {
    fn new(device: &wgpu::Device, pipes: &Pipes, size: (u32, u32), mosh: &Mosh) -> Targets {
        let cur = history::texture(device, "mosh current", size, pipes.format);
        let reference = history::texture(device, "mosh reference", size, pipes.format);
        let blocks = mosh.blocks(size);
        let motion = [
            history::texture(device, "mosh motion", blocks, MOTION_FORMAT),
            history::texture(device, "mosh motion", blocks, MOTION_FORMAT),
        ];
        let history = History::new(device, "mosh accumulator", size, ACC_FORMAT);
        let uniforms = wgpu::BindGroupEntry {
            binding: 0,
            resource: pipes.uniforms.as_entire_binding(),
        };
        let me = |last: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mosh me"),
                layout: &pipes.me.get_bind_group_layout(0),
                entries: &[
                    uniforms.clone(),
                    entry(1, &cur),
                    entry(2, &reference),
                    entry(3, last),
                ],
            })
        };
        let me = [me(&motion[1]), me(&motion[0])];
        let decode = |acc: &wgpu::TextureView, now: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mosh decode"),
                layout: &pipes.decode.get_bind_group_layout(0),
                entries: &[
                    uniforms.clone(),
                    entry(1, &cur),
                    entry(2, acc),
                    entry(3, now),
                ],
            })
        };
        let decode = [0, 1].map(|i| {
            [
                decode(&reference, &motion[i]),
                decode(&history.frames()[0], &motion[i]),
                decode(&history.frames()[1], &motion[i]),
            ]
        });
        Targets {
            size,
            cur,
            reference,
            motion,
            history,
            me,
            decode,
        }
    }
}

fn entry(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: wgpu::BindingResource::TextureView(view),
    }
}

/// A hand-over in flight.
#[derive(Clone, Copy, Debug)]
struct Run {
    mosh: Mosh,
    duration: f64,
    start: f64,
    /// Frames decoded so far (the first reads the reference).
    frame: u64,
}

/// A scene that moshes into the next one it is handed.
pub struct MoshPass<S> {
    inner: S,
    next: Option<S>,
    control: MoshControl,
    pipes: Pipes,
    targets: Option<Targets>,
    run: Option<Run>,
}

impl<S: Scene3d> MoshPass<S> {
    /// Wraps `inner` (built on `gpu` for the drawable's `format`, as it would be unwrapped).
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        inner: S,
        control: MoshControl,
    ) -> MoshPass<S> {
        MoshPass {
            inner,
            next: None,
            control,
            pipes: pipes(gpu, format),
            targets: None,
            run: None,
        }
    }

    /// Hands the view `next` from the next frame on: the scene shown now is held as the outgoing picture and `next`
    /// moshes in over it (or is drawn at once when no mosh is picked, under Reduce Motion). A hand-over while one runs
    /// starts again from the incoming scene's clean picture.
    pub fn hand_over(&mut self, next: S) {
        self.next = Some(next);
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    pub fn control(&self) -> &MoshControl {
        &self.control
    }

    /// A hand-over is running (the pass holds its textures).
    pub fn running(&self) -> bool {
        self.targets.is_some()
    }

    /// How far the running hand-over is (none at rest).
    pub fn progress(&self, now: f64) -> Option<f32> {
        self.run
            .map(|r| ((now - r.start) / r.duration.max(1e-3)).clamp(0.0, 1.0) as f32)
    }

    /// Takes a queued hand-over: holds the outgoing picture when a mosh runs, then swaps the scenes.
    fn begin(&mut self, f: &mut Frame<'_>) {
        let Some(next) = self.next.take() else {
            return;
        };
        let picked = self
            .control
            .mosh()
            .filter(|_| !self.control.reduce_motion());
        let Some((mosh, duration)) = picked else {
            self.inner = next;
            self.run = None;
            self.targets = None;
            return;
        };
        if self.pipes.format != f.format {
            self.pipes = pipes(f.gpu, f.format);
            self.targets = None;
        }
        // Fresh textures for every hand-over: the heal latch and the accumulator start clear (wgpu clears a new
        // texture), also for a hand-over that starts while one runs.
        self.targets = Some(Targets::new(&f.gpu.device, &self.pipes, f.size, &mosh));
        let t = self.targets.as_ref().expect("made above");
        profile::group(f.encoder, "outgoing", |encoder| {
            let mut out = Frame {
                gpu: f.gpu,
                encoder,
                target: &t.reference,
                format: f.format,
                size: f.size,
                scale: f.scale,
                now: f.now,
            };
            self.inner.draw(&mut out);
        });
        self.inner = next;
        self.run = Some(Run {
            mosh,
            duration: duration.max(1e-3),
            start: f.now,
            frame: 0,
        });
        self.control.0.runs.fetch_add(1, Relaxed);
    }
}

fn uniforms(run: &Run, size: (u32, u32), progress: f32) -> [u8; UNIFORM_BYTES as usize] {
    let m = run.mosh;
    let all = if progress >= HEAL_ALL { 1.0 } else { 0.0 };
    let values = [
        size.0 as f32,
        size.1 as f32,
        m.block.max(1) as f32,
        m.search as f32,
        m.step.max(1) as f32,
        m.heal_at(progress),
        m.heal_threshold,
        progress,
        all,
        LENGTH_BIAS,
        m.drift_step(progress) as f32,
        0.0,
    ];
    let mut bytes = [0u8; UNIFORM_BYTES as usize];
    for (out, v) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(values) {
        *out = v.to_le_bytes();
    }
    bytes
}

impl<S: Scene3d> Scene3d for MoshPass<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        self.begin(f);
        // At rest, or the drawable was resized or changed format mid-hand-over (the held textures no longer fit it):
        // the incoming scene at once.
        let fits = self
            .targets
            .as_ref()
            .is_some_and(|t| t.size == f.size && self.pipes.format == f.format);
        let Some(mut run) = self.run.filter(|_| fits) else {
            self.run = None;
            self.targets = None;
            return self.inner.draw(f);
        };
        let progress = ((f.now - run.start) / run.duration).clamp(0.0, 1.0) as f32;
        // This frame's motion target (the other holds last frame's heal latch).
        let slot = (run.frame % 2) as usize;
        let t = self
            .targets
            .as_mut()
            .expect("a running hand-over holds its textures");
        let wake = profile::group(f.encoder, "incoming", |encoder| {
            let mut inner = Frame {
                gpu: f.gpu,
                encoder,
                target: &t.cur,
                format: f.format,
                size: f.size,
                scale: f.scale,
                now: f.now,
            };
            self.inner.draw(&mut inner)
        });
        f.gpu
            .queue
            .write_buffer(&self.pipes.uniforms, 0, &uniforms(&run, t.size, progress));
        let clear = wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            store: wgpu::StoreOp::Store,
        };
        let attach = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: clear,
            })
        };
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mosh me"),
                color_attachments: &[attach(&t.motion[slot])],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipes.me);
            pass.set_bind_group(0, &t.me[slot], &[]);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mosh decode"),
                color_attachments: &[attach(t.history.next()), attach(f.target)],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let read = if run.frame == 0 {
                0
            } else {
                1 + t.history.last()
            };
            pass.set_pipeline(&self.pipes.decode);
            pass.set_bind_group(0, &t.decode[slot][read], &[]);
            pass.draw(0..3, 0..1);
        }
        t.history.advance();
        run.frame += 1;
        self.control.0.frames.fetch_add(1, Relaxed);
        if progress >= 1.0 {
            self.run = None;
            self.targets = None;
            wake
        } else {
            self.run = Some(run);
            Wake::Frame
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        if !self.inner.rebuild(gpu, format) {
            return false;
        }
        if let Some(next) = self.next.as_mut()
            && !next.rebuild(gpu, format)
        {
            return false;
        }
        self.pipes = pipes(gpu, format);
        self.targets = None;
        self.run = None;
        true
    }

    fn deadline(&self) -> Option<std::time::Duration> {
        self.inner.deadline()
    }
}

#[cfg(test)]
#[path = "mosh_tests.rs"]
mod tests;

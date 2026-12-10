//! Auto exposure over a surface3d scene: the scene's picture measured each frame it moves, an exposure chosen and
//! adapted to as the eye does, the picture shown exposed. A window opts in by wrapping its scene in an [`ExposurePass`]
//! with an [`ExposureControl`] ([`crate::exposure::Exposure::OFF`] steps aside). The rules are [`crate::exposure`]'s;
//! the measure is [`super::spd`]'s pyramid and a histogram of one of its levels (`wgsl/exposure.wgsl`, after kajiya,
//! Copyright (c) 2019 Embark Studios, MIT OR Apache-2.0 taken under MIT; notices
//! `libs/gpui/gpui-looks/LICENSE-kajiya`).
//!
//! - **How.** The scene draws into a seed texture of the drawable's format, and that frame's measure (the pyramid's one
//!   dispatch, the histogram, a copy of the bins into a small read-back buffer) goes in the same command buffer, which
//!   the pass submits itself; one full-screen pass then puts the seed on the drawable through the exposure. A measure
//!   is read a frame or two later without waiting, and the eye adapts toward it.
//! - **0 frames at rest.** The pass asks for frames while the eye has not settled; when the scene rests and the eye
//!   would settle, the pass waits for that frame's own measure (one frame's GPU time, once a rest) so it never rests on
//!   a picture it has not measured: an hour changed in the scene's last frame is seen and adapted to. Settled, the pass
//!   answers the scene's wake. The first frame waits for its measure too and goes straight to its exposure (no flash).
//! - **A GPU that does not answer** (a wait for a measure timed out): the pass waits no more and rests on the exposure it
//!   has until a measure comes back ([`crate::exposure::Patience`]), so no frame blocks again.
//! - **Reduce Motion** goes straight to each new exposure: no adaptation is seen. The window forwards a change of it
//!   ([`ExposureControl::set_reduce_motion`]) as it happens.
//! - **Linear light:** the pass reads the seed as encoded sRGB unless told the scene writes linear light
//!   ([`ExposureControl::set_linear`]: a scene on vulpine-gpui-surface's `EdrLinear` output must set it).
//! - **Off** (or a drawable over [`crate::exposure::MAX_SIDE`] a side): the scene draws straight to the drawable and
//!   the pass lets go of its textures.
//! - **Timed** as `spd`, `histogram` and `exposure` (vulpine-gpui-surface's profile mode).
//!
//! Cost while on: a seed the drawable's size and format, the pyramid's buffer (about a third of the pixel count in
//! floats), and per frame one dispatch over the picture, one small dispatch, and one full-screen pass of one load a pixel.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::history;
use super::profile::{self, Profiled};
use super::shaders::TimedShaders;
use super::spd::{Pyramid, Spd};
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::exposure::{self, Exposure, Eye, Patience, BINS};

const SHADER: &str = crate::wgsl::EXPOSURE;
/// What one measure reads back: the bins, then the pyramid's top (the picture's mean log2 luminance).
const READ_BYTES: u64 = (BINS as u64 + 1) * 4;
/// Measures in flight at most (a slow GPU skips a measure rather than stall).
const SLOTS: usize = 3;
/// The longest a frame waits for its own measure.
const WAIT: Duration = Duration::from_secs(1);

#[derive(Debug)]
struct Shared {
    exposure: Mutex<Exposure>,
    reduce_motion: AtomicBool,
    linear: AtomicBool,
    frames: AtomicU64,
    measured: AtomicU64,
    waits: AtomicU64,
    released: AtomicU64,
    ev: AtomicU32,
    mean: AtomicU32,
    top: AtomicU32,
    settled: AtomicBool,
}

/// One view's exposure, shared between the window (main thread) and the scene (the producer thread).
#[derive(Clone, Debug)]
pub struct ExposureControl(Arc<Shared>);

/// What an [`ExposurePass`] did and where it stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ExposureCounts {
    /// Frames shown through the exposure.
    pub frames: u64,
    /// Measures read back.
    pub measured: u64,
    /// Frames that waited for their own measure (the first, and each rest).
    pub waits: u64,
    /// Times the pass let go of its textures (turned off, a drawable it cannot measure).
    pub released: u64,
    /// The exposure shown last, EV.
    pub ev: f32,
    /// The newest measure: the clipped histogram's mean log2 luminance.
    pub mean: Option<f32>,
    /// The newest pyramid top: the whole picture's mean log2 luminance.
    pub top: Option<f32>,
    /// The eye had settled at the last frame (the pass answered the scene's wake).
    pub settled: bool,
}

fn bits(v: Option<f32>) -> u32 {
    v.unwrap_or(f32::NAN).to_bits()
}

fn unbits(b: u32) -> Option<f32> {
    Some(f32::from_bits(b)).filter(|v| !v.is_nan())
}

impl ExposureControl {
    pub fn new(exposure: Exposure) -> ExposureControl {
        ExposureControl(Arc::new(Shared {
            exposure: Mutex::new(exposure),
            reduce_motion: AtomicBool::new(false),
            linear: AtomicBool::new(false),
            frames: AtomicU64::new(0),
            measured: AtomicU64::new(0),
            waits: AtomicU64::new(0),
            released: AtomicU64::new(0),
            ev: AtomicU32::new(0f32.to_bits()),
            mean: AtomicU32::new(bits(None)),
            top: AtomicU32::new(bits(None)),
            settled: AtomicBool::new(false),
        }))
    }

    /// The exposure from the next frame on.
    pub fn set(&self, exposure: Exposure) {
        *self.0.exposure.lock().expect("exposure lock poisoned") = exposure;
    }

    pub fn exposure(&self) -> Exposure {
        *self.0.exposure.lock().expect("exposure lock poisoned")
    }

    /// Under Reduce Motion the exposure changes at once, never seen adapting.
    pub fn set_reduce_motion(&self, on: bool) {
        self.0.reduce_motion.store(on, Relaxed);
    }

    pub fn reduce_motion(&self) -> bool {
        self.0.reduce_motion.load(Relaxed)
    }

    /// The scene writes linear light (vulpine-gpui-surface's `EdrLinear`); else encoded sRGB (the default).
    pub fn set_linear(&self, on: bool) {
        self.0.linear.store(on, Relaxed);
    }

    pub fn linear(&self) -> bool {
        self.0.linear.load(Relaxed)
    }

    pub fn counts(&self) -> ExposureCounts {
        let s = &self.0;
        ExposureCounts {
            frames: s.frames.load(Relaxed),
            measured: s.measured.load(Relaxed),
            waits: s.waits.load(Relaxed),
            released: s.released.load(Relaxed),
            ev: f32::from_bits(s.ev.load(Relaxed)),
            mean: unbits(s.mean.load(Relaxed)),
            top: unbits(s.top.load(Relaxed)),
            settled: s.settled.load(Relaxed),
        }
    }
}

impl Default for ExposureControl {
    fn default() -> Self {
        ExposureControl::new(Exposure::OFF)
    }
}

struct Pipes {
    format: wgpu::TextureFormat,
    expose: wgpu::RenderPipeline,
    histogram: wgpu::ComputePipeline,
    spd: Spd,
    expo: wgpu::Buffer,
}

fn pipes(gpu: &Gpu, format: wgpu::TextureFormat) -> Pipes {
    let device = &gpu.device;
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("exposure"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let expose = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("exposure"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_expose"),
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
    let histogram = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("histogram"),
        layout: None,
        module: &module,
        entry_point: Some("cs_histogram"),
        compilation_options: Default::default(),
        cache: None,
    });
    Pipes {
        format,
        expose,
        histogram,
        spd: Spd::new(gpu),
        expo: device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("exposure uniforms"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }),
    }
}

/// A read-back buffer and its map's answer.
struct Slot {
    buffer: wgpu::Buffer,
    ready: Arc<AtomicBool>,
}

/// The seed, the pyramid, the histogram and the read-backs, for one drawable size.
struct Targets {
    size: (u32, u32),
    linear: bool,
    seed: wgpu::TextureView,
    pyramid: Pyramid,
    hist: wgpu::Buffer,
    bins: wgpu::Buffer,
    hist_bind: wgpu::BindGroup,
    expose_bind: wgpu::BindGroup,
    slots: Vec<Slot>,
    free: Vec<usize>,
    flight: VecDeque<usize>,
}

impl Targets {
    fn new(gpu: &Gpu, pipes: &Pipes, size: (u32, u32), linear: bool) -> Option<Targets> {
        let device = &gpu.device;
        let seed = history::texture(device, "exposure seed", size, pipes.format);
        let pyramid = Pyramid::new(gpu, &pipes.spd, &seed, size, linear)?;
        let hist = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("histogram uniforms"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bins = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("histogram bins"),
            size: (BINS * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let hist_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("histogram"),
            layout: &pipes.histogram.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: hist.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: pyramid.levels().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: bins.as_entire_binding(),
                },
            ],
        });
        let expose_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("exposure"),
            layout: &pipes.expose.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&seed),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: pipes.expo.as_entire_binding(),
                },
            ],
        });
        let slots = (0..SLOTS)
            .map(|_| Slot {
                buffer: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("exposure read"),
                    size: READ_BYTES,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                ready: Arc::new(AtomicBool::new(false)),
            })
            .collect();
        Some(Targets {
            size,
            linear,
            seed,
            pyramid,
            hist,
            bins,
            hist_bind,
            expose_bind,
            slots,
            free: (0..SLOTS).rev().collect(),
            flight: VecDeque::new(),
        })
    }

    /// This frame's measure into `slot`, after the scene in `encoder`.
    fn encode_measure(
        &self,
        gpu: &Gpu,
        pipes: &Pipes,
        encoder: &mut wgpu::CommandEncoder,
        slot: usize,
        centre: bool,
    ) {
        let layout = self.pyramid.layout();
        let (off, w, h) = layout.mip(layout.hist_level);
        let words = [off, w, h, u32::from(centre)];
        let mut bytes = [0u8; 16];
        for (chunk, v) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *chunk = v.to_le_bytes();
        }
        gpu.queue.write_buffer(&self.hist, 0, &bytes);
        encoder.clear_buffer(&self.bins, 0, None);
        self.pyramid.encode(&pipes.spd, encoder);
        {
            let mut pass = encoder.profiled_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("histogram"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipes.histogram);
            pass.set_bind_group(0, &self.hist_bind, &[]);
            pass.dispatch_workgroups(w.div_ceil(8), h.div_ceil(8), 1);
        }
        let out = &self.slots[slot].buffer;
        encoder.copy_buffer_to_buffer(&self.bins, 0, out, 0, (BINS * 4) as u64);
        let top = u64::from(layout.mip(layout.levels).0) * 4;
        encoder.copy_buffer_to_buffer(self.pyramid.levels(), top, out, (BINS * 4) as u64, 4);
    }

    /// After the submit: the slot's map asked for.
    fn map(&mut self, slot: usize) {
        let ready = self.slots[slot].ready.clone();
        ready.store(false, Relaxed);
        self.slots[slot]
            .buffer
            .map_async(wgpu::MapMode::Read, .., move |r| {
                ready.store(r.is_ok(), Relaxed)
            });
        self.flight.push_back(slot);
    }

    /// The measures that have come back, oldest first: bins and top.
    fn collect(&mut self) -> Vec<(Vec<u32>, f32)> {
        let mut out = Vec::new();
        while let Some(&slot) = self.flight.front() {
            if !self.slots[slot].ready.load(Relaxed) {
                break;
            }
            self.flight.pop_front();
            let buffer = &self.slots[slot].buffer;
            if let Ok(mapped) = buffer.get_mapped_range(..) {
                let words: Vec<u32> = mapped
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| u32::from_le_bytes(*b))
                    .collect();
                out.push((words[..BINS].to_vec(), f32::from_bits(words[BINS])));
            }
            buffer.unmap();
            self.slots[slot].ready.store(false, Relaxed);
            self.free.push(slot);
        }
        out
    }
}

/// Where the measures come from: the GPU, or (a test's) a reader that never answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reader {
    Gpu,
    #[cfg(test)]
    Silent,
}

/// A scene shown through auto exposure.
pub struct ExposurePass<S> {
    inner: S,
    control: ExposureControl,
    pipes: Pipes,
    targets: Option<Targets>,
    eye: Eye,
    patience: Patience,
    reader: Reader,
    last_now: Option<f64>,
}

impl<S: Scene3d> ExposurePass<S> {
    /// Wraps `inner` (built on `gpu` for the drawable's `format`, as it would be unwrapped).
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        inner: S,
        control: ExposureControl,
    ) -> ExposurePass<S> {
        ExposurePass {
            inner,
            control,
            pipes: pipes(gpu, format),
            targets: None,
            eye: Eye::new(),
            patience: Patience::default(),
            reader: Reader::Gpu,
            last_now: None,
        }
    }

    /// A test's pass whose measures never come back (a GPU that does not finish).
    #[cfg(test)]
    fn silent(mut self) -> Self {
        self.reader = Reader::Silent;
        self
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    pub fn control(&self) -> &ExposureControl {
        &self.control
    }

    /// The pass holds its textures (it is on).
    pub fn running(&self) -> bool {
        self.targets.is_some()
    }

    fn release(&mut self) {
        if self.targets.take().is_some() {
            self.control.0.released.fetch_add(1, Relaxed);
        }
        self.eye.reset();
        self.patience = Patience::default();
        self.control.0.ev.store(0f32.to_bits(), Relaxed);
        self.control.0.settled.store(true, Relaxed);
    }

    /// Reads back what came, into the eye; true when anything came.
    fn collect(&mut self, x: &Exposure) -> bool {
        let Some(t) = self.targets.as_mut() else {
            return false;
        };
        if self.reader != Reader::Gpu {
            return false;
        }
        let came = t.collect();
        if !came.is_empty() {
            self.patience.answered();
        }
        let any = !came.is_empty();
        for (bins, top) in came {
            self.control.0.measured.fetch_add(1, Relaxed);
            self.control.0.top.store(bits(Some(top)), Relaxed);
            if let Some(mean) = exposure::clipped_mean_log2(&bins, x.clip_low, x.clip_high) {
                self.eye.measured(mean);
                self.control.0.mean.store(bits(Some(mean)), Relaxed);
            }
        }
        any
    }
}

impl<S: Scene3d> Scene3d for ExposurePass<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let x = self.control.exposure();
        let dt = self.last_now.map_or(1.0 / 60.0, |t| (f.now - t) as f32);
        self.last_now = Some(f.now);
        if !x.on || exposure::Layout::new(f.size).is_none() {
            self.release();
            return self.inner.draw(f);
        }
        if self.pipes.format != f.format {
            self.pipes = pipes(f.gpu, f.format);
            self.targets = None;
        }
        let linear = self.control.linear();
        if self
            .targets
            .as_ref()
            .is_none_or(|t| t.size != f.size || t.linear != linear)
        {
            self.targets = Targets::new(f.gpu, &self.pipes, f.size, linear);
        }
        let fresh = self.eye.mean().is_none();
        let _ = f.gpu.device.poll(wgpu::PollType::Poll);
        self.collect(&x);
        let Some(t) = self.targets.as_mut() else {
            return self.inner.draw(f);
        };
        // the scene and its measure in a submission of the pass's own, so a rest can wait for its own measure
        let mut encoder = f
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("exposure measure"),
            });
        let wake = profile::group(&mut encoder, "scene", |encoder| {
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
        let slot = t.free.pop();
        if let Some(s) = slot {
            t.encode_measure(f.gpu, &self.pipes, &mut encoder, s, x.centre);
        }
        let index = {
            let _submit = f.gpu.submitting();
            f.gpu.queue.submit([encoder.finish()])
        };
        if let Some(s) = slot {
            t.map(s);
        }
        let moving = wake == Wake::Frame;
        let snap = fresh || self.control.reduce_motion();
        let would_rest = !moving && {
            let mut trial = self.eye;
            trial.step(&x, dt, snap);
            trial.settled(&x)
        };
        if self.patience.should_wait(fresh, would_rest, slot.is_some()) {
            if self.reader == Reader::Gpu {
                let _ = f.gpu.device.poll(wgpu::PollType::Wait {
                    submission_index: Some(index),
                    timeout: Some(WAIT),
                });
            }
            self.control.0.waits.fetch_add(1, Relaxed);
            self.collect(&x);
            // answered: this frame's own measure came back (nothing is left in flight)
            let answered = self.reader == Reader::Gpu
                && self.targets.as_ref().is_some_and(|t| t.flight.is_empty());
            self.patience.waited(answered);
        }
        let ev = self.eye.step(&x, dt, snap);
        let mut bytes = [0u8; 16];
        bytes[..4].copy_from_slice(&ev.exp2().to_le_bytes());
        bytes[4..8].copy_from_slice(&x.knee.to_le_bytes());
        bytes[8..12].copy_from_slice(&u32::from(linear).to_le_bytes());
        f.gpu.queue.write_buffer(&self.pipes.expo, 0, &bytes);
        let t = self.targets.as_ref().expect("made above");
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("exposure"),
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
            pass.set_pipeline(&self.pipes.expose);
            pass.set_bind_group(0, &t.expose_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        let settled = self
            .patience
            .may_rest(self.eye.settled(&x), !t.flight.is_empty());
        let s = &self.control.0;
        s.frames.fetch_add(1, Relaxed);
        s.ev.store(ev.to_bits(), Relaxed);
        s.settled.store(settled, Relaxed);
        if !moving && settled {
            wake
        } else {
            Wake::Frame
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        if !self.inner.rebuild(gpu, format) {
            return false;
        }
        self.pipes = pipes(gpu, format);
        self.release();
        self.last_now = None;
        true
    }

    fn deadline(&self) -> Option<std::time::Duration> {
        self.inner.deadline()
    }
}

#[cfg(test)]
#[path = "exposure_tests.rs"]
mod tests;

//! The render-scale gate's measures, shared by the kit's tests (`upscale_tests.rs`) and the three-rs tile's driver. Not
//! for windows: everything here draws off screen.
//!
//! - **The picture's distance** ([`ssim`], [`psnr`]): SSIM on Rec. 709 luma (8x8 windows every 4 px, the usual
//!   constants) between an upscaled frame and the native one, with the plain filter ([`bilinear`]) as the control and
//!   a picture known to be wrong ([`nearest`] from a quarter-size frame) as the canary.
//! - **The GPU's time** ([`Bench`]): each frame is bracketed by two small timed passes, one submitted before the
//!   scene and one after it (a scene such as three-rs's submits command buffers of its own, so no pass of the frame's
//!   encoder covers it), resolved by the next frame ([`vulpine_gpui_surface::gpu_timer::GpuTimer`]). Frames go back to back with a
//!   bounded number in flight so the queue does not drain between them; legs run in A B B A blocks so linear drift
//!   cancels, and the two A legs of a block give the noise floor (upscaler's `timerOverhead.ts`). The same blocks
//!   with timing on and off measure the timer's own cost from outside, by wall time.

use std::collections::VecDeque;
use std::time::Instant;

use super::upscale::RenderScale;
use vulpine_gpui_surface::gpu_timer::GpuTimer;
use vulpine_gpui_surface::offscreen::Offscreen;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, FORMAT};

/// The [`edge_ssim`] an upscaled frame keeps against the native one at 1.5 and 2.0 per axis, set from the first runs
/// (M3) with room under FSR1 and over the canary (a quarter-size frame blown up by repeating pixels), which must fail
/// both: the kit's pattern FSR1 0.992 / 0.980 (the plain filter 0.978 / 0.941, the canary 0.674), a shader's fine
/// stripes on battery 0.954, the three-rs tile FSR1 0.945 / 0.934 (the plain filter 0.923 / 0.882, the canary 0.591).
/// The receipt holds the three-rs tile to the same two.
pub const BOUND_1_5: f64 = 0.93;
pub const BOUND_2_0: f64 = 0.90;

/// Rec. 709 luma of RGBA bytes, 0..255.
fn luma(rgba: &[u8]) -> Vec<f64> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]))
        .collect()
}

/// Mean SSIM of two RGBA pictures of `size` on their luma: 8x8 windows every 4 px; 1.0 is the same picture.
pub fn ssim(a: &[u8], b: &[u8], size: (u32, u32)) -> f64 {
    windows(a, b, size, -1.0)
}

/// The luma variance (0..255 levels squared) a window of the reference must have to count in [`edge_ssim`]: a
/// standard deviation of 6 levels, an edge or a texture, not flat ground.
pub const EDGE_VARIANCE: f64 = 36.0;

/// SSIM over the windows where the reference `b` has structure ([`EDGE_VARIANCE`]): where an upscaler can be wrong.
/// A scene of flat ground with a few edges (the three-rs box) scores near 1.0 on [`ssim`] whatever is drawn on its
/// edges; this is the bound's measure.
pub fn edge_ssim(a: &[u8], b: &[u8], size: (u32, u32)) -> f64 {
    windows(a, b, size, EDGE_VARIANCE)
}

fn windows(a: &[u8], b: &[u8], size: (u32, u32), min_variance: f64) -> f64 {
    const C1: f64 = (0.01 * 255.0) * (0.01 * 255.0);
    const C2: f64 = (0.03 * 255.0) * (0.03 * 255.0);
    let (w, h) = (size.0 as usize, size.1 as usize);
    let (la, lb) = (luma(a), luma(b));
    let (mut total, mut windows) = (0.0, 0usize);
    let mut y = 0;
    while y + 8 <= h {
        let mut x = 0;
        while x + 8 <= w {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for dy in 0..8 {
                for dx in 0..8 {
                    let at = (y + dy) * w + x + dx;
                    let (p, q) = (la[at], lb[at]);
                    sa += p;
                    sb += q;
                    saa += p * p;
                    sbb += q * q;
                    sab += p * q;
                }
            }
            let n = 64.0;
            let (ma, mb) = (sa / n, sb / n);
            let va = saa / n - ma * ma;
            let vb = sbb / n - mb * mb;
            let cov = sab / n - ma * mb;
            if vb <= min_variance {
                x += 4;
                continue;
            }
            total += ((2.0 * ma * mb + C1) * (2.0 * cov + C2))
                / ((ma * ma + mb * mb + C1) * (va + vb + C2));
            windows += 1;
            x += 4;
        }
        y += 4;
    }
    if windows == 0 {
        return 1.0;
    }
    total / windows as f64
}

/// PSNR of two RGBA pictures over their RGB, dB (infinite for the same picture).
pub fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let (mut sum, mut n) = (0.0, 0usize);
    for (p, q) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        for c in 0..3 {
            let d = f64::from(p[c]) - f64::from(q[c]);
            sum += d * d;
            n += 1;
        }
    }
    if sum == 0.0 {
        return f64::INFINITY;
    }
    10.0 * (255.0 * 255.0 / (sum / n as f64)).log10()
}

/// `rgba` of `from` pixels resampled to `to` by the plain filter (bilinear, pixel centres aligned): the control.
pub fn bilinear(rgba: &[u8], from: (u32, u32), to: (u32, u32)) -> Vec<u8> {
    let (fw, fh) = (from.0 as usize, from.1 as usize);
    let mut out = Vec::with_capacity(to.0 as usize * to.1 as usize * 4);
    let at = |x: usize, y: usize, c: usize| f64::from(rgba[(y * fw + x) * 4 + c]);
    for y in 0..to.1 {
        let sy =
            ((f64::from(y) + 0.5) * fh as f64 / f64::from(to.1) - 0.5).clamp(0.0, (fh - 1) as f64);
        let (y0, ty) = (sy.floor() as usize, sy - sy.floor());
        let y1 = (y0 + 1).min(fh - 1);
        for x in 0..to.0 {
            let sx = ((f64::from(x) + 0.5) * fw as f64 / f64::from(to.0) - 0.5)
                .clamp(0.0, (fw - 1) as f64);
            let (x0, tx) = (sx.floor() as usize, sx - sx.floor());
            let x1 = (x0 + 1).min(fw - 1);
            for c in 0..4 {
                let top = at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx;
                let bottom = at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx;
                out.push((top * (1.0 - ty) + bottom * ty).round() as u8);
            }
        }
    }
    out
}

/// `rgba` of `from` pixels blown up to `to` by repeating pixels: the canary a bound must refuse.
pub fn nearest(rgba: &[u8], from: (u32, u32), to: (u32, u32)) -> Vec<u8> {
    let mut out = Vec::with_capacity(to.0 as usize * to.1 as usize * 4);
    for y in 0..to.1 {
        let sy = ((u64::from(y) * u64::from(from.1)) / u64::from(to.1)) as usize;
        for x in 0..to.0 {
            let sx = ((u64::from(x) * u64::from(from.0)) / u64::from(to.0)) as usize;
            let at = (sy * from.0 as usize + sx) * 4;
            out.extend_from_slice(&rgba[at..at + 4]);
        }
    }
    out
}

/// One frame of `scene` drawn at `size` after `frames` frames at `scale` (so a [`super::upscale::Scaled`] scene has
/// settled on it), read back as RGBA.
pub fn settled_picture(
    gpu: &Gpu,
    scene: &mut dyn Scene3d,
    handle: &RenderScale,
    scale: f32,
    size: (u32, u32),
    frames: usize,
) -> Vec<u8> {
    handle.set(scale);
    let target = Offscreen::new(gpu, size);
    for i in 0..frames.max(1) {
        let _ = target.draw(gpu, scene, i as f64 / 60.0, 2.0);
    }
    target.read_rgba(gpu)
}

/// One leg's result.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Leg {
    pub scale: f32,
    pub timing: bool,
    /// The GPU's time a frame, ms (median and p90 of the frames read back; `None` with timing off).
    pub gpu_ms: Option<f64>,
    pub gpu_p90_ms: Option<f64>,
    /// Frames whose time was read back.
    pub timed: usize,
    /// Wall time over the leg's frames, ms a frame (frames back to back, bounded in flight).
    pub wall_ms: f64,
    /// CPU time in the scene's draw and the submits, ms a frame.
    pub cpu_ms: f64,
}

/// How a run of legs is drawn.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub size: (u32, u32),
    pub frames: usize,
    /// Untimed frames before each leg (a new scale settles in [`super::upscale::SETTLE_FRAMES`]).
    pub warmup: usize,
    pub inflight: usize,
}

/// The timed passes' small target and pipeline (Apple's GPU writes no stamp for a pass that draws nothing).
struct Mark {
    view: wgpu::TextureView,
    pipeline: wgpu::RenderPipeline,
}

const MARK: &str = "@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = array(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    return vec4f(p[i], 0.0, 1.0);
}
@fragment fn fs() -> @location(0) vec4f { return vec4f(0.0, 0.0, 0.0, 1.0); }";

impl Mark {
    fn new(gpu: &Gpu) -> Mark {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("render scale mark"),
            source: wgpu::ShaderSource::Wgsl(MARK.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("render scale mark"),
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
                targets: &[Some(FORMAT.into())],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("render scale mark"),
                size: wgpu::Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        Mark { view, pipeline }
    }

    fn pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("render scale mark"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: writes,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.draw(0..3, 0..1);
    }
}

/// Frames of a scene drawn back to back into one off-screen target, each bracketed by timed passes.
pub struct Bench {
    target: Offscreen,
    mark: Mark,
    timer: GpuTimer,
    size: (u32, u32),
    now: f64,
    flying: VecDeque<wgpu::SubmissionIndex>,
}

const WARMUP_LEG: usize = usize::MAX;

impl Bench {
    /// `None` without GPU timestamps on the device (open it with `DeviceWish::renderer()`).
    pub fn new(gpu: &Gpu, size: (u32, u32)) -> Option<Bench> {
        Some(Bench {
            target: Offscreen::new(gpu, size),
            mark: Mark::new(gpu),
            timer: GpuTimer::new(gpu)?,
            size,
            now: 0.0,
            flying: VecDeque::new(),
        })
    }

    /// One frame; its stamps (timing on) are labeled `leg`; the times read back this frame go to `out` by label.
    fn frame(
        &mut self,
        gpu: &Gpu,
        scene: &mut dyn Scene3d,
        timing: bool,
        leg: usize,
        inflight: usize,
        out: &mut [Vec<f64>],
    ) -> f64 {
        let device = &gpu.device;
        let mut before = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("render scale before"),
        });
        for (label, ms) in self.timer.collect(device, &mut before) {
            if let Some(times) = out.get_mut(label) {
                times.push(f64::from(ms));
            }
        }
        let stamp = if timing { self.timer.begin(1) } else { None };
        if let Some(s) = stamp {
            self.mark.pass(
                &mut before,
                Some(wgpu::RenderPassTimestampWrites {
                    query_set: self.timer.query_set(),
                    beginning_of_pass_write_index: Some(s.begin(0)),
                    end_of_pass_write_index: None,
                }),
            );
        }
        let cpu = Instant::now();
        gpu.queue.submit([before.finish()]);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("render scale frame"),
        });
        {
            let mut frame = Frame {
                gpu,
                encoder: &mut encoder,
                target: self.target.view(),
                format: FORMAT,
                size: self.size,
                scale: 2.0,
                now: self.now,
            };
            let _ = scene.draw(&mut frame);
        }
        if let Some(s) = stamp {
            self.mark.pass(
                &mut encoder,
                Some(wgpu::RenderPassTimestampWrites {
                    query_set: self.timer.query_set(),
                    beginning_of_pass_write_index: None,
                    end_of_pass_write_index: Some(s.end(0)),
                }),
            );
            self.timer.finish(s, leg);
        }
        let index = gpu.queue.submit([encoder.finish()]);
        let cpu_ms = cpu.elapsed().as_secs_f64() * 1000.0;
        self.now += 1.0 / 60.0;
        self.flying.push_back(index);
        while self.flying.len() > inflight.max(1) {
            if let Some(oldest) = self.flying.pop_front() {
                let _ = device.poll(wgpu::PollType::Wait {
                    submission_index: Some(oldest),
                    timeout: None,
                });
            }
        }
        cpu_ms
    }

    fn drain(&mut self, gpu: &Gpu, out: &mut [Vec<f64>]) {
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        self.flying.clear();
        // the last frames' stamps: resolved by one submission, mapped and read by the next ones
        for _ in 0..4 {
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("render scale drain"),
                });
            for (label, ms) in self.timer.collect(&gpu.device, &mut encoder) {
                if let Some(times) = out.get_mut(label) {
                    times.push(f64::from(ms));
                }
            }
            gpu.queue.submit([encoder.finish()]);
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        }
    }

    /// The legs of `legs` (a scale and timing on or off each), in order, through `handle`.
    pub fn run(
        &mut self,
        gpu: &Gpu,
        scene: &mut dyn Scene3d,
        handle: &RenderScale,
        legs: &[(f32, bool)],
        plan: Plan,
    ) -> Vec<Leg> {
        let mut times: Vec<Vec<f64>> = vec![Vec::new(); legs.len()];
        let mut out = Vec::new();
        for (at, &(scale, timing)) in legs.iter().enumerate() {
            handle.set(scale);
            for _ in 0..plan.warmup {
                self.frame(gpu, scene, timing, WARMUP_LEG, plan.inflight, &mut times);
            }
            self.drain(gpu, &mut times);
            let mut cpu = 0.0;
            let started = Instant::now();
            for _ in 0..plan.frames {
                cpu += self.frame(gpu, scene, timing, at, plan.inflight, &mut times);
            }
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            let wall = started.elapsed().as_secs_f64() * 1000.0;
            self.drain(gpu, &mut times);
            let (median, p90) = median_p90(&mut times[at]);
            out.push(Leg {
                scale,
                timing,
                gpu_ms: timing.then_some(median).flatten(),
                gpu_p90_ms: timing.then_some(p90).flatten(),
                timed: times[at].len(),
                wall_ms: wall / plan.frames.max(1) as f64,
                cpu_ms: cpu / plan.frames.max(1) as f64,
            });
        }
        out
    }

    /// The last frame's picture (RGBA).
    pub fn picture(&self, gpu: &Gpu) -> Vec<u8> {
        self.target.read_rgba(gpu)
    }

    /// Frames read back whose stamps made no time (the timer's own count, by pass).
    pub fn unreadable(&self) -> u64 {
        self.timer.unreadable.iter().sum()
    }
}

/// A scene whose every pixel costs `iterations` turns of a small loop: the heavy, pixel-bound case render scale is
/// for (a model's shader near its budget), drawn from the frame's UVs so a smaller frame draws the same picture.
pub struct Heavy {
    pipeline: wgpu::RenderPipeline,
}

impl Heavy {
    pub fn new(gpu: &Gpu, iterations: u32) -> Heavy {
        let code = format!(
            "struct VsOut {{ @builtin(position) pos: vec4f, @location(0) uv: vec2f }};
@vertex fn vs(@builtin(vertex_index) i: u32) -> VsOut {{
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var out: VsOut;
    out.pos = vec4f(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2f(x, y);
    return out;
}}
@fragment fn fs(v: VsOut) -> @location(0) vec4f {{
    var p = v.uv * 3.0;
    var c = vec3f(0.0);
    for (var i = 0u; i < {iterations}u; i++) {{
        p = vec2f(sin(p.y * 1.3 + f32(i) * 0.01), cos(p.x * 1.7)) + v.uv;
        c += vec3f(abs(p), 0.5) * (1.0 / f32({iterations}u));
    }}
    return vec4f(clamp(c * 0.6, vec3f(0.0), vec3f(1.0)), 1.0);
}}"
        );
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("render scale heavy"),
            source: wgpu::ShaderSource::Wgsl(code.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("render scale heavy"),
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
                targets: &[Some(FORMAT.into())],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Heavy { pipeline }
    }
}

impl Scene3d for Heavy {
    fn draw(&mut self, frame: &mut Frame<'_>) -> vulpine_gpui_surface::Wake {
        let mut pass = frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("render scale heavy"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame.target,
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
        pass.draw(0..3, 0..1);
        vulpine_gpui_surface::Wake::Frame
    }
}

fn median_p90(v: &mut [f64]) -> (Option<f64>, Option<f64>) {
    if v.is_empty() {
        return (None, None);
    }
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    (Some(at(0.5)), Some(at(0.9)))
}

/// `blocks` A B B A blocks of `a` and `b` (a scale and timing each).
pub fn abba(a: (f32, bool), b: (f32, bool), blocks: usize) -> Vec<(f32, bool)> {
    (0..blocks).flat_map(|_| [a, b, b, a]).collect()
}

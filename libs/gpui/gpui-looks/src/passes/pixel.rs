//! The pixel look inside a surface3d view (the pixel and sampling family): any [`Scene3d`] drawn at a
//! TRUE low resolution and brought up to the drawable as pixel art, the way [`super::dither_pass`] draws one dithered.
//! The mosaic of `effect.rs` averages a full-resolution picture into blocks; this draws the scene itself into a small
//! canvas, so an edge is a staircase of whole pixels, never averaged mush.
//!
//! - **A small canvas** ([`Canvas`]): a height in pixel-art pixels (the width follows the drawable's aspect, rounded to
//!   whole eighths so the canvas's middle sits on a texel edge at every divisor), or a fixed size (a board of cards).
//!   The scene draws into it at scale 1: one texel is one pixel of the art.
//! - **Snapped to a ramp** ([`Ramp`], up to [`MAX_COLORS`]): each texel goes to OKLab and takes the ramp's nearest
//!   color (the scene's antialiased edges and blends become ramp colors), so the picture holds no color the ramp
//!   lacks. [`Ramp::ember`] is the default: the 2D fox's own colors on a near-black ground.
//! - **Presented three ways** ([`Scaling`]): `Nearest` places the canvas at a WHOLE-number scale on whole device
//!   pixels ([`place`]), so every texel is a k x k square and nothing crawls as the window resizes; `Sharp` fills
//!   the short side at any scale and blends only across a one-device-pixel band at each texel edge (sharp-bilinear,
//!   re-derived from the technique, no code copied); `Linear` is plain bilinear, the blur to compare against.
//! - **Rigid**: the canvas's origin is rounded to a whole device pixel and the art moves only in whole texels (the
//!   scene rasterizes into the texel grid), so a turning head steps by pixels and never shimmers between them.
//! - **A resolution pulse** ([`PixelControl::pulse`]): the canvas coarsens by 2, 4, 8 and resolves back over
//!   [`PULSE_S`] ([`divisor`]), a transition the window plays when the subject changes state.
//! - **On a transparent view** ([`Ground::Clear`]): a texel under half coverage stays clear and the rest snap opaque,
//!   so the art sits on whatever is behind the view (the fox window's card) with hard, whole-texel edges.
//! - **Off** (`None`): the scene draws straight to the drawable and the canvases are let go, as the dither pass does.
//! - **At rest it draws nothing**: the pass answers its scene's wake, `Frame` only while a pulse plays; a change of
//!   look draws one frame. Two passes a frame (`pixel snap` on the canvas, `pixel present` on the drawable), both
//!   profiled ([`super::profile`]).
//!
//! Library-shaped: plain colors, plain sizes and the kit's [`Scene3d`]; [`sprite`] holds the CPU half (sprites, the
//! 9-slice frame, a 3x5 font, a board of them and a scene that shows one).

pub mod sprite;
#[cfg(test)]
mod tests;
// The profile cases are vulpine-gpui-gate's `pixel_bench` (the kit's 2D fox).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::profile::Profiled;
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::dither;

/// The most colors a ramp holds in the uniform block.
pub const MAX_COLORS: usize = 16;
/// How long a resolution pulse plays, seconds.
pub const PULSE_S: f64 = 0.48;
/// The pulse's divisors, one per step (each step is `PULSE_S / len`): out to 8 and back.
pub const PULSE_STEPS: [u32; 8] = [2, 4, 8, 8, 8, 4, 2, 2];

/// How the canvas is brought up to the drawable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scaling {
    /// Whole-number scale, whole-pixel origin, nearest texel: every texel a crisp square.
    #[default]
    Nearest,
    /// Any scale, the short side filled; flat texels blended only across one device pixel at their edges.
    Sharp,
    /// Plain bilinear at any scale (the soft comparison).
    Linear,
}

impl Scaling {
    pub const ALL: [Scaling; 3] = [Scaling::Nearest, Scaling::Sharp, Scaling::Linear];

    pub fn id(self) -> &'static str {
        match self {
            Scaling::Nearest => "nearest",
            Scaling::Sharp => "sharp",
            Scaling::Linear => "linear",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Scaling::Nearest => "Nearest",
            Scaling::Sharp => "Sharp bilinear",
            Scaling::Linear => "Linear",
        }
    }

    pub fn parse(word: &str) -> Option<Scaling> {
        Scaling::ALL.into_iter().find(|p| p.id() == word)
    }

    fn code(self) -> f32 {
        match self {
            Scaling::Nearest => 0.0,
            Scaling::Sharp => 1.0,
            Scaling::Linear => 2.0,
        }
    }
}

/// The canvas the scene draws into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Canvas {
    /// This many rows (a multiple of 8 reads best); the width follows the drawable's aspect in whole eighths.
    Rows(u32),
    /// Exactly this size (a board drawn texel for texel).
    Fixed(u32, u32),
}

/// The canvas for a drawable of `size` pixels.
pub fn canvas_for(size: (u32, u32), canvas: Canvas) -> (u32, u32) {
    match canvas {
        Canvas::Fixed(w, h) => (w.max(1), h.max(1)),
        Canvas::Rows(rows) => {
            let rows = rows.max(8);
            let (w, h) = (size.0.max(1) as f64, size.1.max(1) as f64);
            let cols = (f64::from(rows) * w / h / 8.0).round().max(1.0) as u32 * 8;
            (cols, rows)
        }
    }
}

/// Where the canvas lands on the drawable: device pixels per texel and the picture's top-left corner (whole pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fitting {
    pub scale: f32,
    pub offset: [f32; 2],
}

impl Fitting {
    /// The picture's size in device pixels for a canvas of `canvas` texels.
    pub fn picture(&self, canvas: (u32, u32)) -> [f32; 2] {
        [canvas.0 as f32 * self.scale, canvas.1 as f32 * self.scale]
    }
}

/// The canvas of `canvas` texels on a drawable of `size` pixels: `Nearest` at the largest whole scale that fits (at
/// least 1: a drawable smaller than the canvas crops it, centered), the others at the scale that fills the short side;
/// the origin centered and rounded to a whole device pixel either way.
pub fn place(size: (u32, u32), canvas: (u32, u32), present: Scaling) -> Fitting {
    let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let (cw, ch) = (canvas.0.max(1) as f32, canvas.1.max(1) as f32);
    let fit = (w / cw).min(h / ch);
    let scale = match present {
        Scaling::Nearest => fit.floor().max(1.0),
        Scaling::Sharp | Scaling::Linear => fit,
    };
    Fitting {
        scale,
        offset: [
            ((w - cw * scale) / 2.0).round(),
            ((h - ch * scale) / 2.0).round(),
        ],
    }
}

/// The canvas divisor `t` seconds into a pulse: 1 before it and after [`PULSE_S`], else the step's.
pub fn divisor(t: f64) -> u32 {
    if !(0.0..PULSE_S).contains(&t) {
        return 1;
    }
    let step = (t / PULSE_S * PULSE_STEPS.len() as f64) as usize;
    PULSE_STEPS[step.min(PULSE_STEPS.len() - 1)]
}

/// A small palette, colors as written (display-encoded sRGB, 0..1); the first is the ground a transparent texel
/// lands on.
#[derive(Clone, Debug, PartialEq)]
pub struct Ramp(Vec<[f32; 3]>);

impl Ramp {
    /// At most [`MAX_COLORS`] of `colors` (at least one: an empty list is the near-black ground alone).
    pub fn new(colors: impl IntoIterator<Item = [f32; 3]>) -> Ramp {
        let mut c: Vec<[f32; 3]> = colors.into_iter().take(MAX_COLORS).collect();
        if c.is_empty() {
            c.push(EMBER[0]);
        }
        Ramp(c)
    }

    /// The 2D fox's colors (its orange, cream, dark, inner ear and mouth) with two orange steps, a soft highlight and
    /// a cool shadow on a near-black ground: ten colors.
    pub fn ember() -> Ramp {
        Ramp::new(EMBER)
    }

    pub fn colors(&self) -> &[[f32; 3]] {
        &self.0
    }

    /// The index of the ramp's color nearest `rgb` in OKLab (the snap pass's CPU twin).
    pub fn nearest(&self, rgb: [f32; 3]) -> usize {
        let lab: Vec<crate::color::Oklab> = self.0.iter().map(|c| dither::lab(*c)).collect();
        dither::nearest(dither::lab(rgb), &lab)
    }

    /// Whether `rgba` (8-bit, as stored) is one of the ramp's colors, within one step a channel.
    pub fn holds(&self, rgba: [u8; 4]) -> bool {
        self.0.iter().any(|c| {
            (0..3).all(|i| rgba[i].abs_diff((c[i].clamp(0.0, 1.0) * 255.0).round() as u8) <= 1)
        })
    }
}

impl Default for Ramp {
    fn default() -> Self {
        Ramp::ember()
    }
}

/// [`Ramp::ember`]'s colors.
pub const EMBER: [[f32; 3]; 10] = [
    [0.03, 0.035, 0.05],
    [0.13, 0.09, 0.08],
    [0.19, 0.17, 0.27],
    [0.35, 0.17, 0.10],
    [0.45, 0.10, 0.10],
    [0.68, 0.30, 0.10],
    [0.93, 0.47, 0.16],
    [0.99, 0.66, 0.30],
    [0.98, 0.92, 0.82],
    [1.0, 0.98, 0.94],
];

/// What lies under the art.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ground {
    /// The ramp's first color: an opaque picture, letterbox included.
    #[default]
    Ramp,
    /// Nothing: a texel under half coverage is clear, the rest opaque; the letterbox is clear (a transparent view).
    Clear,
}

/// The look: the canvas, how it is presented, whether texels snap to the ramp, and the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelLook {
    pub canvas: Canvas,
    pub present: Scaling,
    pub snap: bool,
    pub ground: Ground,
}

impl Default for PixelLook {
    fn default() -> Self {
        PixelLook {
            canvas: Canvas::Rows(72),
            present: Scaling::Nearest,
            snap: true,
            ground: Ground::Ramp,
        }
    }
}

impl PixelLook {
    /// The default look `rows` texels tall.
    pub fn rows(rows: u32) -> PixelLook {
        PixelLook {
            canvas: Canvas::Rows(rows),
            ..PixelLook::default()
        }
    }

    pub fn present(self, present: Scaling) -> PixelLook {
        PixelLook { present, ..self }
    }

    pub fn ground(self, ground: Ground) -> PixelLook {
        PixelLook { ground, ..self }
    }
}

/// What a [`PixelPass`] drew.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelCounts {
    /// Frames drawn through the pass (the look on).
    pub frames: u64,
    /// Frames the scene drew straight to the drawable (the look off).
    pub plain: u64,
    /// Frames drawn while a pulse played.
    pub pulsing: u64,
    /// Pulses started.
    pub pulses: u64,
}

#[derive(Debug, Default)]
struct Shared {
    look: Mutex<Option<PixelLook>>,
    ramp: Mutex<Ramp>,
    pulse: AtomicBool,
    frames: AtomicU64,
    plain: AtomicU64,
    pulsing: AtomicU64,
    pulses: AtomicU64,
    /// The canvas the last frame drew (w, h), packed.
    canvas: AtomicU64,
}

/// One view's pixel look, shared between the window (main thread) and the scene (the producer thread). Wake the view
/// after a change that returns `true` (and after [`PixelControl::pulse`]).
#[derive(Clone, Debug, Default)]
pub struct PixelControl(Arc<Shared>);

impl PixelControl {
    /// A control with `look` on (`None`: off) over `ramp`.
    pub fn new(look: Option<PixelLook>, ramp: Ramp) -> PixelControl {
        let control = PixelControl::default();
        control.set_look(look);
        control.set_ramp(ramp);
        control
    }

    /// Sets the look (`None`: off); `true` when it changed, so the window asks the view for a frame.
    pub fn set_look(&self, look: Option<PixelLook>) -> bool {
        let mut held = self.0.look.lock().expect("pixel look lock poisoned");
        let changed = *held != look;
        *held = look;
        changed
    }

    pub fn look(&self) -> Option<PixelLook> {
        *self.0.look.lock().expect("pixel look lock poisoned")
    }

    pub fn set_ramp(&self, ramp: Ramp) -> bool {
        let mut held = self.0.ramp.lock().expect("pixel ramp lock poisoned");
        let changed = *held != ramp;
        *held = ramp;
        changed
    }

    pub fn ramp(&self) -> Ramp {
        self.0
            .ramp
            .lock()
            .expect("pixel ramp lock poisoned")
            .clone()
    }

    /// Plays a resolution pulse from the next frame (one already playing starts again).
    pub fn pulse(&self) {
        self.0.pulse.store(true, Relaxed);
    }

    pub fn counts(&self) -> PixelCounts {
        PixelCounts {
            frames: self.0.frames.load(Relaxed),
            plain: self.0.plain.load(Relaxed),
            pulsing: self.0.pulsing.load(Relaxed),
            pulses: self.0.pulses.load(Relaxed),
        }
    }

    /// The canvas the last frame drew, texels (0, 0 before the first).
    pub fn canvas(&self) -> (u32, u32) {
        let packed = self.0.canvas.load(Relaxed);
        ((packed >> 32) as u32, packed as u32)
    }
}

/// The snap pass's uniform block: the count and the clear ground, then the ramp in OKLab and as written.
fn snap_uniforms(ramp: &Ramp, ground: Ground) -> Vec<u8> {
    let mut u = vec![[0f32; 4]; 1 + 2 * MAX_COLORS];
    let colors = ramp.colors();
    let clear = if ground == Ground::Clear { 1.0 } else { 0.0 };
    u[0] = [colors.len() as f32, clear, 0.0, 0.0];
    for (i, c) in colors.iter().enumerate() {
        let lab = dither::lab(*c);
        u[1 + i] = [lab.l, lab.a, lab.b, 1.0];
        u[1 + MAX_COLORS + i] = [c[0], c[1], c[2], 1.0];
    }
    u.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()
}

/// The present pass's uniform block: the canvas (texels) and texel size, the mode; the picture's place; the ground
/// (premultiplied: alpha 0 is a clear ground).
fn present_uniforms(
    canvas: (u32, u32),
    at: Fitting,
    present: Scaling,
    ground: [f32; 4],
) -> Vec<u8> {
    let picture = at.picture(canvas);
    let u: [[f32; 4]; 3] = [
        [canvas.0 as f32, canvas.1 as f32, at.scale, present.code()],
        [at.offset[0], at.offset[1], picture[0], picture[1]],
        ground,
    ];
    u.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()
}

const SHADER: &str = crate::wgsl::PIXEL;

struct Gpus {
    snap: wgpu::RenderPipeline,
    present: wgpu::RenderPipeline,
    snap_uniforms: wgpu::Buffer,
    present_uniforms: wgpu::Buffer,
    linear: wgpu::Sampler,
}

fn pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    entry: &str,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry),
        layout: None,
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry),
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

fn uniform_buffer(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn resources(gpu: &Gpu, format: wgpu::TextureFormat) -> Gpus {
    let device = &gpu.device;
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("pixel"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    Gpus {
        snap: pipeline(device, &module, "fs_snap", format),
        present: pipeline(device, &module, "fs_present", format),
        snap_uniforms: uniform_buffer(device, "pixel snap", (1 + 2 * MAX_COLORS) * 16),
        present_uniforms: uniform_buffer(device, "pixel present", 3 * 16),
        linear: device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pixel linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        }),
    }
}

/// The canvas textures for one size: the scene's and the snapped copy, with the passes' bind groups.
struct Canvases {
    size: (u32, u32),
    scene: wgpu::TextureView,
    snap_bind: wgpu::BindGroup,
    snapped: wgpu::TextureView,
    /// Present from the snapped canvas, or from the scene's when the snap is off.
    from_snapped: wgpu::BindGroup,
    from_scene: wgpu::BindGroup,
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

/// A scene drawn as pixel art: into a small canvas, snapped to a ramp, brought up crisp.
pub struct PixelPass<S> {
    inner: S,
    control: PixelControl,
    format: wgpu::TextureFormat,
    gpus: Gpus,
    canvases: Option<Canvases>,
    /// When the pulse under way started (the frame clock).
    pulse_from: Option<f64>,
}

impl<S: Scene3d> PixelPass<S> {
    /// Wraps `inner` (built on `gpu` for `format`, as any scene); `control` is the window's handle on its look.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        inner: S,
        control: PixelControl,
    ) -> PixelPass<S> {
        PixelPass {
            inner,
            control,
            format,
            gpus: resources(gpu, format),
            canvases: None,
            pulse_from: None,
        }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    pub fn control(&self) -> &PixelControl {
        &self.control
    }

    fn canvases(&mut self, device: &wgpu::Device, size: (u32, u32)) -> &Canvases {
        if self.canvases.as_ref().is_none_or(|c| c.size != size) {
            let scene = texture(device, "pixel canvas", size, self.format);
            let snapped = texture(device, "pixel snapped", size, self.format);
            let snap_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("pixel snap"),
                layout: &self.gpus.snap.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.gpus.snap_uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&scene),
                    },
                ],
            });
            let present = |from: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("pixel present"),
                    layout: &self.gpus.present.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.gpus.present_uniforms.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(from),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&self.gpus.linear),
                        },
                    ],
                })
            };
            let from_snapped = present(&snapped);
            let from_scene = present(&scene);
            self.canvases = Some(Canvases {
                size,
                scene,
                snap_bind,
                snapped,
                from_snapped,
                from_scene,
            });
        }
        self.canvases.as_ref().expect("made above")
    }

    /// The divisor this frame draws at (a pulse's step, else 1), starting or ending the pulse.
    fn step_pulse(&mut self, now: f64) -> u32 {
        if self.control.0.pulse.swap(false, Relaxed) {
            self.pulse_from = Some(now);
            self.control.0.pulses.fetch_add(1, Relaxed);
        }
        let Some(from) = self.pulse_from else {
            return 1;
        };
        if now - from >= PULSE_S {
            self.pulse_from = None;
            return 1;
        }
        self.control.0.pulsing.fetch_add(1, Relaxed);
        divisor(now - from)
    }
}

impl<S: Scene3d> Scene3d for PixelPass<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let Some(look) = self.control.look() else {
            self.canvases = None;
            self.pulse_from = None;
            self.control.0.pulse.store(false, Relaxed);
            self.control.0.plain.fetch_add(1, Relaxed);
            return self.inner.draw(f);
        };
        let ramp = self.control.ramp();
        let d = self.step_pulse(f.now);
        let full = canvas_for(f.size, look.canvas);
        let size = ((full.0 / d).max(1), (full.1 / d).max(1));
        let mut at = place(f.size, full, look.present);
        at.scale *= full.0 as f32 / size.0 as f32;
        self.control
            .0
            .canvas
            .store((u64::from(size.0) << 32) | u64::from(size.1), Relaxed);
        let device = f.gpu.device.clone();
        let canvases = self.canvases(&device, size);
        let (scene_view, snap_bind, snapped) = (
            canvases.scene.clone(),
            canvases.snap_bind.clone(),
            canvases.snapped.clone(),
        );
        let present_bind = if look.snap {
            canvases.from_snapped.clone()
        } else {
            canvases.from_scene.clone()
        };
        let wake = super::profile::group(f.encoder, "scene", |encoder| {
            let mut inner = Frame {
                gpu: f.gpu,
                encoder,
                target: &scene_view,
                format: f.format,
                size,
                scale: 1.0,
                now: f.now,
            };
            self.inner.draw(&mut inner)
        });
        if look.snap {
            f.gpu.queue.write_buffer(
                &self.gpus.snap_uniforms,
                0,
                &snap_uniforms(&ramp, look.ground),
            );
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pixel snap"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &snapped,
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
            pass.set_pipeline(&self.gpus.snap);
            pass.set_bind_group(0, &snap_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        let ground = match look.ground {
            Ground::Ramp => {
                let c = ramp.colors()[0];
                [c[0], c[1], c[2], 1.0]
            }
            Ground::Clear => [0.0; 4],
        };
        f.gpu.queue.write_buffer(
            &self.gpus.present_uniforms,
            0,
            &present_uniforms(size, at, look.present, ground),
        );
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pixel present"),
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
            pass.set_pipeline(&self.gpus.present);
            pass.set_bind_group(0, &present_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        self.control.0.frames.fetch_add(1, Relaxed);
        if self.pulse_from.is_some() {
            Wake::Frame
        } else {
            wake
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        if !self.inner.rebuild(gpu, format) {
            return false;
        }
        self.format = format;
        self.gpus = resources(gpu, format);
        self.canvases = None;
        true
    }
}

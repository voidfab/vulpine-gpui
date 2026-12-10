//! The CRT and display-emulation family inside a surface3d view: any [`Scene3d`] shown through a tube (the Lottes beam
//! at an emulated line count, the classic flat CRT) under a feed (broadcast sync drops, VHS tape), or through up to
//! eight of them side by side. The rules are [`crate::crt`]'s, run in WGSL (`wgsl/crt_pass.wgsl`, which cites the MIT
//! source line by line); the tests hold the GPU's pixels to those twins.
//!
//! - **How.** With a [`Sheet`] on, the scene draws once into a texture the size of one panel (so its words and its
//!   picture are the size they would be alone, never minified), then one full-screen pass draws every panel from it
//!   through its own [`Screen`]. A sheet of one screen is the whole drawable. With no sheet, or one plain screen,
//!   the scene draws straight to the drawable and the texture is let go.
//! - **At rest it draws nothing.** A still screen answers what its scene answers. A feed that drops sync answers a
//!   frame while a burst plays and a timer for the next burst otherwise ([`crate::crt::Feed::next_burst`]), so the
//!   frame counter stands still between bursts. Under Reduce Motion ([`CrtControl::set_reduce_motion`]) no burst
//!   plays: a still.
//! - **Timed.** The pass is one profiled render pass named `crt` (the kit's `profile` feature times it).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::profile::{self, Profiled};
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::crt::{Burst, Screen, Tube};

/// The most screens a sheet shows.
pub const MAX_SCREENS: usize = 8;
/// A panel's vec4s in the uniform block, and the block's (five heads, then the panels).
const PANEL_VEC4S: usize = 5;
pub const UNIFORM_VEC4S: usize = 5 + MAX_SCREENS * PANEL_VEC4S;

/// The screens a view shows, in reading order, in a grid `columns` wide with `gap` points between panels.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub screens: Vec<Screen>,
    pub columns: u32,
    pub gap_pt: f32,
    /// What shows between panels and under a translucent source.
    pub ground: [f32; 3],
}

impl Sheet {
    /// One screen over the whole drawable.
    pub fn one(screen: Screen) -> Sheet {
        Sheet {
            screens: vec![screen],
            columns: 1,
            gap_pt: 0.0,
            ground: [0.0; 3],
        }
    }

    /// `screens` (at most [`MAX_SCREENS`]) in a grid `columns` wide, eight points apart.
    pub fn grid(columns: u32, screens: impl IntoIterator<Item = Screen>) -> Sheet {
        Sheet {
            screens: screens.into_iter().take(MAX_SCREENS).collect(),
            columns: columns.max(1),
            gap_pt: 8.0,
            ground: [0.0; 3],
        }
    }

    pub fn ground(mut self, ground: [f32; 3]) -> Sheet {
        self.ground = ground;
        self
    }

    fn count(&self) -> u32 {
        self.screens.len().min(MAX_SCREENS) as u32
    }

    fn rows(&self) -> u32 {
        self.count().div_ceil(self.columns.max(1)).max(1)
    }

    /// Whether the sheet is the scene as itself (one plain screen): the pass steps aside.
    fn steps_aside(&self) -> bool {
        self.screens.len() == 1 && self.screens[0].is_plain()
    }

    /// The grid on a drawable of `size` device pixels at `scale`: a panel's size, the pitch from one panel to the
    /// next, and the gap, all whole device pixels (the gap even, so a panel starts on a pixel).
    pub fn layout(&self, size: (u32, u32), scale: f32) -> Layout {
        let columns = self.columns.max(1);
        let rows = self.rows();
        let gap = if columns * rows == 1 {
            0
        } else {
            ((self.gap_pt.max(0.0) * scale / 2.0).round() as u32) * 2
        };
        let pitch = ((size.0 / columns).max(1), (size.1 / rows).max(1));
        let panel = (
            pitch.0.saturating_sub(gap).max(1),
            pitch.1.saturating_sub(gap).max(1),
        );
        Layout {
            panel,
            pitch,
            gap,
            columns,
        }
    }

    /// Panel `index`'s rectangle on that drawable (x, y, width, height, device pixels): where a caption goes.
    pub fn panel_rect(&self, index: usize, size: (u32, u32), scale: f32) -> [f32; 4] {
        let l = self.layout(size, scale);
        let (col, row) = (index as u32 % l.columns, index as u32 / l.columns);
        [
            (col * l.pitch.0 + l.gap / 2) as f32,
            (row * l.pitch.1 + l.gap / 2) as f32,
            l.panel.0 as f32,
            l.panel.1 as f32,
        ]
    }
}

/// A sheet's grid in whole device pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub panel: (u32, u32),
    pub pitch: (u32, u32),
    pub gap: u32,
    pub columns: u32,
}

#[derive(Debug, Default)]
struct Shared {
    sheet: Mutex<Option<Sheet>>,
    reduce_motion: AtomicBool,
    passes: AtomicU64,
    plain: AtomicU64,
    bursts: AtomicU64,
}

/// One view's screens, shared between the window (main thread) and the scene (the producer thread).
#[derive(Clone, Debug, Default)]
pub struct CrtControl(Arc<Shared>);

/// What a [`CrtPass`] drew.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CrtCounts {
    /// Frames drawn through the pass.
    pub passes: u64,
    /// Frames the scene drew straight to the drawable.
    pub plain: u64,
    /// Frames drawn while a sync drop played.
    pub bursts: u64,
}

impl CrtControl {
    pub fn new(sheet: Option<Sheet>) -> CrtControl {
        let control = CrtControl::default();
        control.set(sheet);
        control
    }

    /// Sets the sheet (`None`: the scene as itself); `true` when it changed, so the window asks for a frame.
    pub fn set(&self, sheet: Option<Sheet>) -> bool {
        let mut held = self.0.sheet.lock().expect("crt sheet lock poisoned");
        if *held == sheet {
            return false;
        }
        *held = sheet;
        true
    }

    pub fn sheet(&self) -> Option<Sheet> {
        self.0
            .sheet
            .lock()
            .expect("crt sheet lock poisoned")
            .clone()
    }

    /// The user's Reduce Motion setting: on, no sync drop plays and the pass sets no timer.
    pub fn set_reduce_motion(&self, on: bool) {
        self.0.reduce_motion.store(on, Relaxed);
    }

    pub fn reduce_motion(&self) -> bool {
        self.0.reduce_motion.load(Relaxed)
    }

    pub fn counts(&self) -> CrtCounts {
        CrtCounts {
            passes: self.0.passes.load(Relaxed),
            plain: self.0.plain.load(Relaxed),
            bursts: self.0.bursts.load(Relaxed),
        }
    }
}

/// The burst playing at `now` on any screen of `sheet` (screens with one seed drop together), and when the next
/// one starts.
fn schedule(sheet: &Sheet, now: f64) -> (Option<Burst>, Option<f64>) {
    let feeds = sheet.screens.iter().filter_map(|s| s.feed);
    let mut burst = None;
    let mut next: Option<f64> = None;
    for feed in feeds {
        burst = burst.or(feed.burst_at(now));
        if let Some(at) = feed.next_burst(now) {
            next = Some(next.map_or(at, |n: f64| n.min(at)));
        }
    }
    (burst, next)
}

/// A tube's code in the shader (`Panel.tube.x`).
fn kind(tube: &Tube) -> f32 {
    match tube {
        Tube::Plain => 0.0,
        Tube::Classic(_) => 1.0,
        Tube::Beam(_) => 2.0,
    }
}

/// The uniform block for `sheet` on a drawable of `size` pixels at `scale`, with `burst` playing or none: five
/// heads (the grid, the ground, the burst, the seeds), then each screen's five vec4s (`Panel` in the shader).
pub fn uniforms(
    sheet: &Sheet,
    size: (u32, u32),
    scale: f32,
    burst: Option<Burst>,
) -> [[f32; 4]; UNIFORM_VEC4S] {
    let mut u = [[0f32; 4]; UNIFORM_VEC4S];
    let l = sheet.layout(size, scale);
    u[0] = [
        l.panel.0 as f32,
        l.panel.1 as f32,
        l.pitch.0 as f32,
        l.pitch.1 as f32,
    ];
    u[1] = [l.columns as f32, sheet.count() as f32, l.gap as f32, scale];
    u[2] = [sheet.ground[0], sheet.ground[1], sheet.ground[2], 1.0];
    if let Some(b) = burst {
        u[3] = [b.top, b.height, b.shift, b.envelope];
        u[4][0] = b.seed;
    }
    // The resting seed: the static's still grain.
    u[4][1] = 0.5;
    for (i, screen) in sheet.screens.iter().take(MAX_SCREENS).enumerate() {
        let at = 5 + i * PANEL_VEC4S;
        u[at][0] = kind(&screen.tube);
        match screen.tube {
            Tube::Plain => {}
            Tube::Beam(b) => {
                let lines = b.lines.clamp(crate::crt::LINES_MIN, crate::crt::LINES_MAX);
                u[at] = [kind(&screen.tube), lines, b.hard_scan, b.hard_pix];
                let on = if b.mask { 1.0 } else { 0.0 };
                u[at + 1] = [on, b.mask_dark, b.mask_light, b.gain];
            }
            Tube::Classic(c) => {
                u[at + 2] = [
                    c.scanlines.clamp(0.0, 1.0),
                    c.curvature.clamp(0.0, 1.0),
                    c.aberration.clamp(0.0, 4.0) * scale,
                    c.vignette.clamp(0.0, 1.0),
                ];
                u[at + 3][0] = c.glow.clamp(0.0, 1.0);
            }
        }
        if let Some(f) = screen.feed {
            u[at + 3][1] = f.vhs.clamp(0.0, 1.0);
            u[at + 3][2] = if f.drops() { 1.0 } else { 0.0 };
            u[at + 3][3] = f.noise.clamp(0.0, 1.0);
            u[at + 4] = [
                f.scanlines.clamp(0.0, 1.0),
                f.scanline_count.max(1.0),
                0.0,
                0.0,
            ];
        }
    }
    u
}

const SHADER: &str = crate::wgsl::CRT;

struct Gpus {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    sampler: wgpu::Sampler,
}

fn resources(gpu: &Gpu, format: wgpu::TextureFormat) -> Gpus {
    let device = &gpu.device;
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("crt"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("crt"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_crt"),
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
        label: Some("crt uniforms"),
        size: (UNIFORM_VEC4S * 16) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("crt source"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    Gpus {
        pipeline,
        uniforms,
        sampler,
    }
}

/// The texture the scene draws into under a sheet, and its bind group.
struct Source {
    size: (u32, u32),
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

/// A scene shown through its [`CrtControl`]'s sheet, and as itself while it has none.
pub struct CrtPass<S> {
    inner: S,
    control: CrtControl,
    format: wgpu::TextureFormat,
    gpus: Gpus,
    source: Option<Source>,
}

impl<S: Scene3d> CrtPass<S> {
    /// Wraps `inner` (built on `gpu` for `format`, as any scene); `control` is the window's handle on its sheet.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        inner: S,
        control: CrtControl,
    ) -> CrtPass<S> {
        CrtPass {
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

    pub fn control(&self) -> &CrtControl {
        &self.control
    }

    fn source(
        &mut self,
        device: &wgpu::Device,
        size: (u32, u32),
    ) -> (wgpu::TextureView, wgpu::BindGroup) {
        if self.source.as_ref().is_none_or(|s| s.size != size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("crt source"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("crt"),
                layout: &self.gpus.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.gpus.uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.gpus.sampler),
                    },
                ],
            });
            self.source = Some(Source { size, view, bind });
        }
        let s = self.source.as_ref().expect("made above");
        (s.view.clone(), s.bind.clone())
    }
}

/// What the pass answers: a frame while a burst plays, else the scene's own answer, no later than the next burst.
fn wake_for(scene: Wake, burst: bool, next: Option<f64>) -> Wake {
    if burst {
        return Wake::Frame;
    }
    match (scene, next) {
        (Wake::Frame, _) => Wake::Frame,
        (other, None) => other,
        (Wake::Idle, Some(at)) => Wake::At(at),
        (Wake::At(scene_at), Some(at)) => Wake::At(scene_at.min(at)),
    }
}

impl<S: Scene3d> Scene3d for CrtPass<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let sheet = match self.control.sheet() {
            Some(sheet) if !sheet.steps_aside() && !sheet.screens.is_empty() => sheet,
            _ => {
                self.source = None;
                self.control.0.plain.fetch_add(1, Relaxed);
                return self.inner.draw(f);
            }
        };
        let device = f.gpu.device.clone();
        let layout = sheet.layout(f.size, f.scale);
        let (view, bind) = self.source(&device, layout.panel);
        let scene = profile::group(f.encoder, "scene", |encoder| {
            let mut inner = Frame {
                gpu: f.gpu,
                encoder,
                target: &view,
                format: f.format,
                size: layout.panel,
                scale: f.scale,
                now: f.now,
            };
            self.inner.draw(&mut inner)
        });
        let (burst, next) = if self.control.reduce_motion() {
            (None, None)
        } else {
            schedule(&sheet, f.now)
        };
        let block = uniforms(&sheet, f.size, f.scale, burst);
        let bytes: Vec<u8> = block
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        f.gpu.queue.write_buffer(&self.gpus.uniforms, 0, &bytes);
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("crt"),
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
        if burst.is_some() {
            self.control.0.bursts.fetch_add(1, Relaxed);
        }
        wake_for(scene, burst.is_some(), next)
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
#[path = "crt_pass_tests.rs"]
mod tests;

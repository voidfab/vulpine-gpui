//! The dither family side by side inside a surface3d view: any [`Scene3d`] drawn once, then shown as a sheet of up to
//! [`MAX_PANELS`] panels, each the same picture through one technique of [`crate::dither_family`] (the source, Bayer
//! 2/4/8, blue noise, the 45° halftone, Atkinson) into one palette at one cell size, so the panels differ in the
//! technique alone. The tests hold the GPU's pixels to the CPU twins.
//!
//! - **How.** The scene draws into a texture of one panel's size. With an Atkinson panel on, one compute pass runs
//!   the error diffusion over the panel's cells as a wavefront (one workgroup; step `x + 2y`, a barrier between
//!   steps) into a buffer of palette picks. Then one full-screen pass finds the panel under each pixel: the source
//!   as drawn, an ordered pick ([`crate::dither::pick`] at the technique's threshold), or the Atkinson pick. Between
//!   and under the panels is the palette's ground (room for a scene's own captions, [`Layout::rects`]).
//! - **At rest it draws nothing.** The pass answers what its scene answers; a new sheet draws one frame.
//! - **Timed.** Two profiled passes, `atkinson` (compute, only with that panel on) and `dither sheet`.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::profile::{self, Profiled};
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::dither::{self, InkSet, CELL_MAX_PT, CELL_MIN_PT, MAX_COLORS};
use crate::dither_family::Technique;

/// The most panels a sheet shows.
pub const MAX_PANELS: usize = 8;

/// The uniform block's vec4s: the head, the grid, each panel's rectangle and code, the palette in OKLab and as written.
pub const UNIFORM_VEC4S: usize = 2 + 2 * MAX_PANELS + 2 * MAX_COLORS;

/// The most Atkinson cells a panel diffuses (a larger panel's cells grow to fit).
pub const MAX_CELLS: u32 = 512 * 512;

/// The panels, their palette and cells, and how they are laid out.
#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    /// At most [`MAX_PANELS`] (the rest are not drawn).
    pub panels: Vec<Technique>,
    pub palette: InkSet,
    /// A cell's side, points ([`CELL_MIN_PT`]..=[`CELL_MAX_PT`]).
    pub cell_pt: f32,
    /// Panels a row (at least one).
    pub cols: u32,
    /// The space around and between the panels, points.
    pub gutter_pt: f32,
    /// The space under each panel (a caption's), points.
    pub caption_pt: f32,
}

impl Family {
    /// Every technique four to a row, two colors, 2 pt cells, 8 pt gutters and 20 pt captions.
    pub fn new() -> Family {
        Family {
            panels: Technique::ALL.to_vec(),
            palette: InkSet::Two,
            cell_pt: 2.0,
            cols: 4,
            gutter_pt: 8.0,
            caption_pt: 20.0,
        }
    }

    pub fn panels(self, panels: Vec<Technique>) -> Family {
        Family { panels, ..self }
    }

    pub fn palette(self, palette: InkSet) -> Family {
        Family { palette, ..self }
    }

    pub fn cell(self, cell_pt: f32) -> Family {
        Family { cell_pt, ..self }
    }

    pub fn cols(self, cols: u32) -> Family {
        Family { cols, ..self }
    }

    fn count(&self) -> usize {
        self.panels.len().min(MAX_PANELS)
    }

    /// The cell's side in device pixels at `scale` (the dither look's rule: clamped, never under one pixel).
    pub fn cell_px(&self, scale: f32) -> f32 {
        dither::Dither::new()
            .cell(self.cell_pt.clamp(CELL_MIN_PT, CELL_MAX_PT))
            .cell_px(scale)
    }

    /// Where the panels go in a drawable of `size` pixels at `scale`.
    pub fn layout(&self, size: (u32, u32), scale: f32) -> Layout {
        let n = self.count().max(1) as u32;
        let cols = self.cols.clamp(1, n);
        let rows = n.div_ceil(cols);
        let scale = if scale.is_finite() {
            scale.max(0.5)
        } else {
            1.0
        };
        let px = |pt: f32| (pt.max(0.0) * scale).round() as u32;
        let (gutter, caption) = (px(self.gutter_pt), px(self.caption_pt));
        let w = (size.0.saturating_sub(gutter * (cols + 1)) / cols).max(1);
        let h = (size.1.saturating_sub(gutter * (rows + 1) + caption * rows) / rows).max(1);
        let rects = (0..self.count() as u32)
            .map(|i| {
                let (col, row) = (i % cols, i / cols);
                [
                    gutter + col * (w + gutter),
                    gutter + row * (h + caption + gutter),
                    w,
                    h,
                ]
            })
            .collect();
        Layout {
            panel: (w, h),
            rects,
        }
    }

    /// The Atkinson grid for a panel of `panel` pixels at cell `cell_px`: cells across and down.
    pub fn grid(panel: (u32, u32), cell_px: f32) -> (u32, u32) {
        let c = cell_px.max(1.0);
        let gw = (panel.0 as f32 / c).ceil().max(1.0) as u32;
        let gh = (panel.1 as f32 / c).ceil().max(1.0) as u32;
        (gw, gh)
    }
}

impl Default for Family {
    fn default() -> Self {
        Family::new()
    }
}

/// A sheet's panels in a drawable: every panel's size and where each sits (x, y, width, height, device pixels).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub panel: (u32, u32),
    pub rects: Vec<[u32; 4]>,
}

#[derive(Debug, Default)]
struct Shared {
    family: Mutex<Option<Family>>,
    passes: AtomicU64,
    plain: AtomicU64,
    diffusions: AtomicU64,
}

/// One view's sheet, shared between the window (main thread) and the scene (the producer thread).
#[derive(Clone, Debug, Default)]
pub struct SheetControl(Arc<Shared>);

/// What a [`DitherSheet`] drew.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SheetCounts {
    /// Frames drawn as a sheet.
    pub passes: u64,
    /// Frames the scene drew straight to the drawable (the sheet off).
    pub plain: u64,
    /// Frames that ran the Atkinson wavefront.
    pub diffusions: u64,
}

impl SheetControl {
    pub fn new(family: Option<Family>) -> SheetControl {
        let control = SheetControl::default();
        control.set(family);
        control
    }

    /// Sets the sheet (`None`: off); `true` when it changed, so the window asks the view for a frame.
    pub fn set(&self, family: Option<Family>) -> bool {
        let mut held = self.0.family.lock().expect("dither sheet lock poisoned");
        if *held == family {
            return false;
        }
        *held = family;
        true
    }

    pub fn current(&self) -> Option<Family> {
        self.0
            .family
            .lock()
            .expect("dither sheet lock poisoned")
            .clone()
    }

    /// Where the panels of the sheet on go in a drawable of `size` at `scale` (a scene's captions), or none.
    pub fn layout(&self, size: (u32, u32), scale: f32) -> Option<Layout> {
        self.current().map(|f| f.layout(size, scale))
    }

    pub fn counts(&self) -> SheetCounts {
        SheetCounts {
            passes: self.0.passes.load(Relaxed),
            plain: self.0.plain.load(Relaxed),
            diffusions: self.0.diffusions.load(Relaxed),
        }
    }
}

/// The uniform block for `family` laid out as `layout` at `scale`.
pub fn uniforms(family: &Family, layout: &Layout, scale: f32) -> [[f32; 4]; UNIFORM_VEC4S] {
    let mut u = [[0f32; 4]; UNIFORM_VEC4S];
    let colors = family.palette.colors();
    let n = colors.len().min(MAX_COLORS);
    let count = family.count();
    let cell = family.cell_px(scale);
    let (gw, gh) = Family::grid(layout.panel, cell);
    u[0] = [count as f32, cell, n as f32, 0.0];
    u[1] = [
        layout.panel.0 as f32,
        layout.panel.1 as f32,
        gw as f32,
        gh as f32,
    ];
    for (i, (t, rect)) in family
        .panels
        .iter()
        .zip(&layout.rects)
        .enumerate()
        .take(count)
    {
        u[2 + i] = rect.map(|v| v as f32);
        u[2 + MAX_PANELS + i] = [t.code() as f32, 0.0, 0.0, 0.0];
    }
    for (i, rgb) in colors.iter().take(n).enumerate() {
        let lab = dither::lab(*rgb);
        u[2 + 2 * MAX_PANELS + i] = [lab.l, lab.a, lab.b, 1.0];
        u[2 + 2 * MAX_PANELS + MAX_COLORS + i] = [rgb[0], rgb[1], rgb[2], 1.0];
    }
    u
}

const SHADER: &str = crate::wgsl::DITHER_SHEET;

struct Gpus {
    pipeline: wgpu::RenderPipeline,
    atkinson: wgpu::ComputePipeline,
    uniforms: wgpu::Buffer,
    sampler: wgpu::Sampler,
    noise: wgpu::TextureView,
}

fn resources(gpu: &Gpu, format: wgpu::TextureFormat) -> Gpus {
    let device = &gpu.device;
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("dither sheet"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("dither sheet"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_sheet"),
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
    let atkinson = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("atkinson"),
        layout: None,
        module: &module,
        entry_point: Some("cs_atkinson"),
        compilation_options: Default::default(),
        cache: None,
    });
    let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("dither sheet uniforms"),
        size: (UNIFORM_VEC4S * 16) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("dither sheet source"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    Gpus {
        pipeline,
        atkinson,
        uniforms,
        sampler,
        noise: super::dither_pass::noise_texture(gpu),
    }
}

/// The texture the scene draws into (one panel's size), the Atkinson buffers for its grid, and the bind groups.
struct Drawn {
    panel: (u32, u32),
    cells: u32,
    source: wgpu::TextureView,
    sheet: wgpu::BindGroup,
    diffuse: wgpu::BindGroup,
}

/// A scene drawn as a sheet of dither techniques while its [`SheetControl`] has a [`Family`], and as itself while
/// it has none.
pub struct DitherSheet<S> {
    inner: S,
    control: SheetControl,
    format: wgpu::TextureFormat,
    gpus: Gpus,
    drawn: Option<Drawn>,
}

impl<S: Scene3d> DitherSheet<S> {
    /// Wraps `inner` (built on `gpu` for `format`, as any scene); `control` is the window's handle on its sheet.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        inner: S,
        control: SheetControl,
    ) -> DitherSheet<S> {
        DitherSheet {
            inner,
            control,
            format,
            gpus: resources(gpu, format),
            drawn: None,
        }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    pub fn control(&self) -> &SheetControl {
        &self.control
    }

    /// The source texture at `panel` size and buffers for `cells`, made again only when either changed.
    fn prepare(&mut self, gpu: &Gpu, panel: (u32, u32), cells: u32) {
        if self
            .drawn
            .as_ref()
            .is_some_and(|d| d.panel == panel && d.cells >= cells)
        {
            return;
        }
        let device = &gpu.device;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("dither sheet source"),
            size: wgpu::Extent3d {
                width: panel.0,
                height: panel.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let source = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let cells = cells.max(1);
        let picks = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("atkinson picks"),
            size: u64::from(cells) * 4,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let errs = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("atkinson errors"),
            size: u64::from(cells) * 16,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let sheet = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("dither sheet"),
            layout: &self.gpus.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.gpus.uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&source),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.gpus.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.gpus.noise),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: picks.as_entire_binding(),
                },
            ],
        });
        let diffuse = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("atkinson"),
            layout: &self.gpus.atkinson.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.gpus.uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&source),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.gpus.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: picks.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: errs.as_entire_binding(),
                },
            ],
        });
        self.drawn = Some(Drawn {
            panel,
            cells,
            source,
            sheet,
            diffuse,
        });
    }
}

impl<S: Scene3d> Scene3d for DitherSheet<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let Some(family) = self.control.current() else {
            self.drawn = None;
            self.control.0.plain.fetch_add(1, Relaxed);
            return self.inner.draw(f);
        };
        let mut layout = family.layout(f.size, f.scale);
        // A panel past MAX_CELLS at this cell size draws at larger cells (the Atkinson buffers' bound).
        let mut family = family;
        let mut cell = family.cell_px(f.scale);
        let (mut gw, mut gh) = Family::grid(layout.panel, cell);
        while gw * gh > MAX_CELLS && family.cell_pt < CELL_MAX_PT {
            family.cell_pt += 1.0;
            cell = family.cell_px(f.scale);
            (gw, gh) = Family::grid(layout.panel, cell);
            layout = family.layout(f.size, f.scale);
        }
        self.prepare(f.gpu, layout.panel, gw * gh);
        let drawn = self.drawn.as_ref().expect("prepared above");
        let (source, sheet, diffuse) = (
            drawn.source.clone(),
            drawn.sheet.clone(),
            drawn.diffuse.clone(),
        );
        let wake = profile::group(f.encoder, "scene", |encoder| {
            let mut inner = Frame {
                gpu: f.gpu,
                encoder,
                target: &source,
                format: f.format,
                size: layout.panel,
                scale: f.scale,
                now: f.now,
            };
            self.inner.draw(&mut inner)
        });
        let block = uniforms(&family, &layout, f.scale);
        let bytes: Vec<u8> = block
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        f.gpu.queue.write_buffer(&self.gpus.uniforms, 0, &bytes);
        if family
            .panels
            .iter()
            .take(MAX_PANELS)
            .any(|t| *t == Technique::Atkinson)
        {
            let mut pass = f
                .encoder
                .profiled_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("atkinson"),
                    timestamp_writes: None,
                });
            pass.set_pipeline(&self.gpus.atkinson);
            pass.set_bind_group(0, &diffuse, &[]);
            pass.dispatch_workgroups(1, 1, 1);
            drop(pass);
            self.control.0.diffusions.fetch_add(1, Relaxed);
        }
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("dither sheet"),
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
            pass.set_bind_group(0, &sheet, &[]);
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
        self.drawn = None;
        true
    }
}

#[cfg(test)]
#[path = "dither_sheet_tests.rs"]
mod tests;

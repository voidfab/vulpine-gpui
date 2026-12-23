//! Palette looks side by side inside a surface3d view: any [`Scene3d`] drawn once, then shown as a sheet of up to
//! [`MAX_PANELS`] panels, each the same picture through its own lookup table ([`crate::lut`]: a palette snap, a
//! posterize, a colormap, a duotone ink or a `.cube` grade, baked by [`crate::palette::Grade::bake`] or read from a
//! file). The rules are [`crate::lut::Lut::sample`]'s, run in WGSL; the tests hold the GPU's pixels to
//! [`Sheet::shade`], the CPU twin.
//!
//! - **How.** With a [`Sheet`] on, the scene draws into a texture of one panel's size on the view's own device; then
//!   one full-screen pass finds the panel under each pixel, composites the scene's pixel over the sheet's ground,
//!   moves it by the panel's ordered pre-dither (Bayer by the closed form or the blue-noise tile, [`crate::dither`]),
//!   and samples a cube from a shared 3D texture or an OKLab lightness row from a 2D texture.
//!   The latter costs 256 texels per map, independent of the export side. Between and under the panels is the ground (room for a scene's own captions,
//!   [`Layout::rects`]). With the sheet off the scene draws straight to the drawable and the textures are let go.
//! - **Wide color.** A table's colors may lie outside 0..1 (a P3 ink, [`crate::palette::p3_edge`]); an extended
//!   surface shows them as they are, an 8-bit one clips them per channel.
//! - **At rest it draws nothing.** The pass answers what its scene answers; a new sheet draws one frame and uploads
//!   its tables once.
//! - **Timed.** The pass is one profiled render pass named `palette` (the kit's `profile` feature times it).

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::profile::{self, Profiled};
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};
use crate::dither::{self, Pattern};
use crate::lut::{Lut, Sampling};
use crate::palette::Grade;

/// The most panels a sheet shows.
pub const MAX_PANELS: usize = 8;

/// The uniform block's vec4s: the head, the ground, each panel's rectangle, each panel's table.
pub const UNIFORM_VEC4S: usize = 2 + 2 * MAX_PANELS;

/// One panel: a table, how the panel samples it, and its pre-dither step.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub lut: Lut,
    pub sampling: Sampling,
    /// How far (sRGB-encoded units) the sheet's pre-dither moves a source in this panel; 0 for none.
    pub step: f32,
}

impl Panel {
    /// A look baked into a table of `side`, with the look's own sampling and step.
    pub fn of(look: &Grade, side: usize) -> Panel {
        Panel {
            lut: look.bake(side),
            sampling: look.sampling(),
            step: look.dither_step(),
        }
    }

    /// A table (a `.cube` file's) sampled `sampling`, with no pre-dither.
    pub fn table(lut: Lut, sampling: Sampling) -> Panel {
        Panel {
            lut,
            sampling,
            step: 0.0,
        }
    }
}

/// The panels and how they are laid out.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    /// At most [`MAX_PANELS`] (the rest are not drawn).
    pub panels: Vec<Panel>,
    /// Panels a row (at least one).
    pub cols: u32,
    /// The ordered pre-dither, or none (each panel moves its sources by its own step).
    pub dither: Option<Pattern>,
    /// The color under a transparent scene and between the panels, sRGB-encoded.
    pub ground: [f32; 3],
    /// The space around and between the panels, points.
    pub gutter_pt: f32,
    /// The space under each panel (a caption's), points.
    pub caption_pt: f32,
}

impl Sheet {
    /// `panels` four to a row, no dither, on the kit's terminal ground, 8 pt gutters and 20 pt captions.
    pub fn new(panels: Vec<Panel>) -> Sheet {
        Sheet {
            panels,
            cols: 4,
            dither: None,
            ground: dither::InkSet::Two.colors()[0],
            gutter_pt: 8.0,
            caption_pt: 20.0,
        }
    }

    pub fn cols(self, cols: u32) -> Sheet {
        Sheet { cols, ..self }
    }

    pub fn dither(self, dither: Option<Pattern>) -> Sheet {
        Sheet { dither, ..self }
    }

    pub fn ground(self, ground: [f32; 3]) -> Sheet {
        Sheet { ground, ..self }
    }

    fn count(&self) -> usize {
        self.panels.len().min(MAX_PANELS)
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

    /// The color panel `i` shows for a scene pixel `rgb` (already over the ground, sRGB-encoded) at (x, y) inside
    /// the panel: the CPU twin of the pass.
    ///
    /// # Panics
    /// When `i` is not a panel.
    pub fn shade(&self, i: usize, rgb: [f32; 3], x: u32, y: u32) -> [f32; 3] {
        let panel = &self.panels[i];
        let moved = match self.dither {
            Some(pattern) if panel.step > 0.0 => {
                let t = pattern.threshold(x, y) - 0.5;
                rgb.map(|v| v + t * panel.step)
            }
            _ => rgb,
        };
        panel.lut.sample(moved, panel.sampling)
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
    sheet: Mutex<Option<Arc<Sheet>>>,
    generation: AtomicU64,
    passes: AtomicU64,
    plain: AtomicU64,
    uploads: AtomicU64,
}

/// One view's sheet, shared between the window (main thread) and the scene (the producer thread).
#[derive(Clone, Debug, Default)]
pub struct PaletteControl(Arc<Shared>);

/// What a [`PalettePass`] drew.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PaletteCounts {
    /// Frames drawn through the pass (a sheet on).
    pub passes: u64,
    /// Frames the scene drew straight to the drawable (the sheet off).
    pub plain: u64,
    /// Times the tables were uploaded (once a sheet).
    pub uploads: u64,
}

impl PaletteControl {
    pub fn new(sheet: Option<Sheet>) -> PaletteControl {
        let control = PaletteControl::default();
        control.set(sheet);
        control
    }

    /// Sets the sheet (`None`: off); the next frame draws it (and uploads its tables once).
    pub fn set(&self, sheet: Option<Sheet>) {
        *self.0.sheet.lock().expect("palette sheet lock poisoned") = sheet.map(Arc::new);
        self.0.generation.fetch_add(1, Relaxed);
    }

    /// Whether a sheet is on.
    pub fn is_on(&self) -> bool {
        self.current().is_some()
    }

    /// Where the panels of the sheet on go in a drawable of `size` at `scale` (a scene's captions), or none.
    pub fn layout(&self, size: (u32, u32), scale: f32) -> Option<Layout> {
        self.current().map(|s| s.layout(size, scale))
    }

    fn current(&self) -> Option<Arc<Sheet>> {
        self.0
            .sheet
            .lock()
            .expect("palette sheet lock poisoned")
            .clone()
    }

    pub fn counts(&self) -> PaletteCounts {
        PaletteCounts {
            passes: self.0.passes.load(Relaxed),
            plain: self.0.plain.load(Relaxed),
            uploads: self.0.uploads.load(Relaxed),
        }
    }
}

/// The uniform block for `sheet` laid out as `layout`, its tables at `z0` along the 3D texture's depth.
fn uniforms(sheet: &Sheet, layout: &Layout, z0: &[u32]) -> [[f32; 4]; UNIFORM_VEC4S] {
    let mut u = [[0f32; 4]; UNIFORM_VEC4S];
    let count = sheet.count();
    let pattern = sheet.dither.unwrap_or_default();
    u[0] = [count as f32, pattern.code() as f32, 0.0, 0.0];
    u[1] = [sheet.ground[0], sheet.ground[1], sheet.ground[2], 1.0];
    for (i, (panel, rect)) in sheet
        .panels
        .iter()
        .zip(&layout.rects)
        .enumerate()
        .take(count)
    {
        u[2 + i] = rect.map(|v| v as f32);
        let step = if sheet.dither.is_some() {
            panel.step
        } else {
            0.0
        };
        if let Some(row) = panel.lut.lightness() {
            u[2 + MAX_PANELS + i] = [0.0, i as f32, f32::from(row.steps()), step];
            continue;
        }
        let trilinear = match panel.sampling {
            Sampling::Nearest => 0.0,
            Sampling::Trilinear => 1.0,
        };
        u[2 + MAX_PANELS + i] = [panel.lut.side() as f32, z0[i] as f32, trilinear, step];
    }
    u
}

const SHADER: &str = crate::wgsl::PALETTE;

struct Gpus {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    noise: wgpu::TextureView,
}

fn resources(gpu: &Gpu, format: wgpu::TextureFormat) -> Gpus {
    let device = &gpu.device;
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("palette"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("palette"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_palette"),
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
        label: Some("palette uniforms"),
        size: (UNIFORM_VEC4S * 16) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    Gpus {
        pipeline,
        uniforms,
        noise: super::dither_pass::noise_texture(gpu),
    }
}

/// RGB cubes stacked in depth, lightness rows indexed by panel, and the cube depth offsets.
/// Empty bindings get a minimal texture so all combinations use a single pipeline.
fn lut_texture(gpu: &Gpu, sheet: &Sheet) -> (wgpu::TextureView, wgpu::TextureView, Vec<u32>) {
    let panels = &sheet.panels[..sheet.count()];
    let side_max = panels
        .iter()
        .filter(|p| p.lut.lightness().is_none())
        .map(|p| p.lut.side())
        .max()
        .unwrap_or(2) as u32;
    let mut z0 = Vec::with_capacity(panels.len());
    let mut depth = 0u32;
    for p in panels {
        z0.push(depth);
        if p.lut.lightness().is_none() {
            depth += p.lut.side() as u32;
        }
    }
    let depth = depth.max(1);
    let w = side_max as usize;
    let mut texels = vec![0f32; w * w * depth as usize * 4];
    let height = panels
        .iter()
        .rposition(|p| p.lut.lightness().is_some())
        .map_or(1, |i| i + 1);
    let mut rows = vec![0.0_f32; height * 256 * 4];
    for (index, (p, z)) in panels.iter().zip(&z0).enumerate() {
        if let Some(row) = p.lut.lightness() {
            for (i, rgb) in row.entries().iter().enumerate() {
                let at = (index * 256 + i) * 4;
                rows[at..at + 3].copy_from_slice(rgb);
            }
            continue;
        }
        let n = p.lut.side();
        for (i, rgb) in p.lut.table().iter().enumerate() {
            let (r, g, b) = (i % n, (i / n) % n, i / (n * n));
            let at = ((*z as usize + b) * w * w + g * w + r) * 4;
            texels[at..at + 3].copy_from_slice(rgb);
            texels[at + 3] = 1.0;
        }
    }
    let size = wgpu::Extent3d {
        width: side_max,
        height: side_max,
        depth_or_array_layers: depth,
    };
    let cubes = upload(gpu, size, wgpu::TextureDimension::D3, &texels);
    let rows = upload(
        gpu,
        wgpu::Extent3d {
            width: 256,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        wgpu::TextureDimension::D2,
        &rows,
    );
    (cubes, rows, z0)
}

fn upload(
    gpu: &Gpu,
    size: wgpu::Extent3d,
    dimension: wgpu::TextureDimension,
    texels: &[f32],
) -> wgpu::TextureView {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("palette tables"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let bytes: Vec<u8> = texels.iter().flat_map(|v| v.to_le_bytes()).collect();
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.width * 16),
            rows_per_image: Some(size.height),
        },
        size,
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// The texture the scene draws into (one panel's size) and the tables of the sheet it was made for.
struct Drawn {
    generation: u64,
    panel: (u32, u32),
    source: wgpu::TextureView,
    luts: wgpu::TextureView,
    rows: wgpu::TextureView,
    z0: Vec<u32>,
    bind: wgpu::BindGroup,
}

/// A scene drawn as a sheet of palette looks while its [`PaletteControl`] has a sheet, and as itself while it has
/// none.
pub struct PalettePass<S> {
    inner: S,
    control: PaletteControl,
    format: wgpu::TextureFormat,
    gpus: Gpus,
    drawn: Option<Drawn>,
}

impl<S: Scene3d> PalettePass<S> {
    /// Wraps `inner` (built on `gpu` for `format`, as any scene); `control` is the window's handle on its sheet.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        inner: S,
        control: PaletteControl,
    ) -> PalettePass<S> {
        PalettePass {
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

    pub fn control(&self) -> &PaletteControl {
        &self.control
    }

    /// The source texture and tables for `sheet` at `panel` size, made again only when either changed.
    fn prepare(&mut self, gpu: &Gpu, sheet: &Sheet, generation: u64, panel: (u32, u32)) {
        let stale_tables = self
            .drawn
            .as_ref()
            .is_none_or(|d| d.generation != generation);
        let stale_source = self.drawn.as_ref().is_none_or(|d| d.panel != panel);
        if !stale_tables && !stale_source {
            return;
        }
        let (luts, rows, z0) = match self.drawn.take() {
            Some(d) if !stale_tables => (d.luts, d.rows, d.z0),
            _ => {
                self.control.0.uploads.fetch_add(1, Relaxed);
                lut_texture(gpu, sheet)
            }
        };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("palette source"),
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
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("palette"),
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
                    resource: wgpu::BindingResource::TextureView(&self.gpus.noise),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&luts),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&rows),
                },
            ],
        });
        self.drawn = Some(Drawn {
            generation,
            panel,
            source,
            luts,
            rows,
            z0,
            bind,
        });
    }
}

impl<S: Scene3d> Scene3d for PalettePass<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let Some(sheet) = self.control.current() else {
            self.drawn = None;
            self.control.0.plain.fetch_add(1, Relaxed);
            return self.inner.draw(f);
        };
        let generation = self.control.0.generation.load(Relaxed);
        let layout = sheet.layout(f.size, f.scale);
        self.prepare(f.gpu, &sheet, generation, layout.panel);
        let drawn = self.drawn.as_ref().expect("prepared above");
        let (source, bind) = (drawn.source.clone(), drawn.bind.clone());
        let block = uniforms(&sheet, &layout, &drawn.z0);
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
        let bytes: Vec<u8> = block
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        f.gpu.queue.write_buffer(&self.gpus.uniforms, 0, &bytes);
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("palette"),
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
        self.drawn = None;
        true
    }
}

#[cfg(test)]
#[path = "palette_pass_tests.rs"]
mod tests;

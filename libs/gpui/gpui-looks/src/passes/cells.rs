//! Real text in a GPU cell grid (after beamterm, MIT, Copyright (c) 2025 Adrian Papari): any character in any monospace
//! font file, one instanced quad a cell, drawn in one pass on the view's own device beside the other passes, each cell
//! lit by its own light so every vulpine-gpui-motion cellfx shape (a spiral, rings, diamonds, a sweep, a shuffle)
//! reveals real text.
//!
//! - **8 bytes a cell** ([`instance`]): the glyph's atlas slot, its lines, its ink, its light and its fill, packed into
//!   two words; the vertex stage places the quad from the instance's index (no position buffer).
//! - **An atlas drawn once** ([`slots`], [`raster`], `atlas`): a 2D array texture of glyph cells, 32 a layer.
//!   Printable ASCII is drawn when the atlas is made; any other character the first time a cell shows it, into a
//!   least-recently-used region (2,048 slots by default) that never gives up a slot the frame being packed uses (a
//!   frame with more new characters than it holds draws the rest as `?`, [`Counts::overflowed`]); a new backing
//!   scale draws the atlas again, and a face too big for the device or for 64 MiB of atlas is drawn smaller.
//! - **Only what changed is uploaded** ([`dirty`]): each drawn frame packs every cell and compares it with what the
//!   GPU holds; only the 256-cell chunks holding a changed cell are written, neighbours merged into one write.
//! - **A reveal is a cellfx effect** ([`CellGrid::reveal`]): each frame while it runs, vulpine-gpui-motion's
//!   [`cellfx::Fx::apply`] sets every cell's light (the cells' row weight is their own height over width, so a
//!   spiral or a ring reads round); a cell part-way lit glows behind its glyph in the front's colour, and a glint's
//!   front past 1 brightens the ink. With Reduce Motion on ([`CellGrid::set_reduce_motion`]) the effect is drawn at
//!   its end at once.
//! - **At rest it draws nothing.** Once the reveal has settled ([`cellfx::Fx::settles_at`], a closed form) the scene
//!   answers [`Wake::Idle`]; a frame the host asks for after a change uploads only the changed chunks, and a frame
//!   with no change uploads nothing, no instance bytes and no uniform write ([`CellGrid::counts`]).
//!
//! Library-shaped: characters, colours and a font file in, pixels out; no window, protocol or service type. The
//! bundled face is IBM Plex Mono Regular (OFL-1.1, `fonts/IBMPlexMono-OFL.txt` beside it), `PLEX_MONO` with the
//! `plex-mono` feature.

use vulpine_gpui_motion::cellfx;

use super::profile::Profiled;
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};

mod atlas;
pub mod dirty;
pub mod instance;
pub mod raster;
pub mod slots;
pub mod text;

pub use dirty::{DirtyChunks, CHUNK};
pub use instance::{Fields, Instance};
pub use raster::{Face, Metrics};
pub use text::{wrap, Cell, Cells};

use atlas::Atlas;
use instance::{fill565, light_byte};

/// IBM Plex Mono Regular (Copyright 2017 IBM Corp., SIL Open Font License 1.1): the face the grid's tests, stills and
/// the showcase draw in. Compiled in only with the `plex-mono` feature (and in this crate's tests), so the library's
/// default build ships MIT code alone.
#[cfg(any(test, feature = "plex-mono"))]
pub const PLEX_MONO: &[u8] = include_bytes!("../../fonts/IBMPlexMono-Regular.ttf");

/// The atlas's slots unless a host asks for another number.
pub const SLOTS: u16 = 2048;

const UNIFORM_BYTES: u64 = 6 * 16;

/// How a grid looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridStyle {
    /// The face's size, points.
    pub font_pt: f32,
    /// The view's ground behind the cells (sRGB).
    pub ground: [u8; 3],
    /// The colour a reveal's front glows in (sRGB) and how strongly (0 for none).
    pub front: [u8; 3],
    pub front_strength: f32,
    /// How much a front's light past 1 brightens a glyph's ink, a unit of light.
    pub boost: f32,
}

impl Default for GridStyle {
    fn default() -> Self {
        GridStyle {
            font_pt: 13.0,
            ground: [0x07, 0x0a, 0x10],
            front: [0x46, 0xd9, 0xff],
            front_strength: 0.35,
            boost: 0.8,
        }
    }
}

/// What the grid did, counted from its start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Frames drawn.
    pub frames: u64,
    /// Instance bytes written to the GPU, and in how many writes.
    pub uploaded_bytes: u64,
    pub uploads: u64,
    /// Glyph bitmaps drawn into the atlas (printable ASCII's at every atlas made included).
    pub drawn_glyphs: u64,
    /// Slots given up to a newer character.
    pub evicted: u64,
    /// Cells drawn as the fallback glyph because the atlas had no slot it could give up in that frame.
    pub overflowed: u64,
    /// Uniform block writes (only when the view's size, the cell or the look changed).
    pub uniform_writes: u64,
    /// Atlases made (one, then one at each new backing scale).
    pub atlases: u64,
}

struct Reveal {
    fx: cellfx::Fx,
    start: Option<f64>,
}

/// A grid of text cells as a scene.
pub struct CellGrid {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    instances: Option<wgpu::Buffer>,
    bind: Option<wgpu::BindGroup>,
    atlas: Option<Atlas>,
    face: Face,
    capacity: u16,
    style: GridStyle,
    cells: Cells,
    packed: Vec<Instance>,
    dirty: DirtyChunks,
    levels: Vec<f32>,
    reveal: Option<Reveal>,
    reduce_motion: bool,
    encode: bool,
    counts: Counts,
    drawn_before: u64,
    /// The uniform block as the GPU holds it (none written yet).
    last_uniforms: Vec<u8>,
}

/// Whether a scene drawing into `format` writes display (sRGB-encoded) values (an 8-bit target that does not encode
/// them itself).
fn encodes(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
    )
}

fn linear(byte: u8) -> f32 {
    let c = f32::from(byte) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

impl CellGrid {
    /// A grid showing `cells` in `face`, drawing into `format`.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        face: Face,
        cells: Cells,
        style: GridStyle,
    ) -> CellGrid {
        let device = &gpu.device;
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cells"),
            source: wgpu::ShaderSource::Wgsl(crate::wgsl::CELLS.into()),
        });
        let attributes = wgpu::vertex_attr_array![0 => Uint32x2];
        let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cells"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_cell"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: Instance::BYTES as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attributes,
                })],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_cell"),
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
            label: Some("cells uniforms"),
            size: UNIFORM_BYTES,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let n = cells.as_slice().len();
        CellGrid {
            pipeline,
            uniforms,
            instances: None,
            bind: None,
            atlas: None,
            face,
            capacity: SLOTS,
            style,
            cells,
            packed: Vec::new(),
            dirty: DirtyChunks::new(n),
            levels: Vec::new(),
            reveal: None,
            reduce_motion: false,
            encode: encodes(format),
            counts: Counts::default(),
            drawn_before: 0,
            last_uniforms: Vec::new(),
        }
    }

    /// The same grid with an atlas of `capacity` slots (printable ASCII's 95 included).
    pub fn with_slots(mut self, capacity: u16) -> CellGrid {
        self.capacity = capacity;
        self.atlas = None;
        self
    }

    /// The cells shown.
    pub fn cells(&self) -> &Cells {
        &self.cells
    }

    /// The cells to change in place: the next frame finds what changed (ask the view for one).
    pub fn cells_mut(&mut self) -> &mut Cells {
        &mut self.cells
    }

    /// Shows `cells` from the next frame on (a new shape uploads every cell once).
    pub fn set_cells(&mut self, cells: Cells) {
        self.cells = cells;
    }

    pub fn style(&self) -> GridStyle {
        self.style
    }

    /// A new look from the next frame on (a new size draws the atlas again).
    pub fn set_style(&mut self, style: GridStyle) {
        self.style = style;
    }

    /// Reveals the cells through `fx` from the next frame on (its clock starts at that frame).
    pub fn reveal(&mut self, fx: cellfx::Fx) {
        self.reveal = Some(Reveal { fx, start: None });
    }

    /// Reveals the cells through `fx` as if it had started at `start` on the frame clock.
    pub fn reveal_from(&mut self, fx: cellfx::Fx, start: f64) {
        self.reveal = Some(Reveal {
            fx,
            start: Some(start),
        });
    }

    /// With Reduce Motion on, a reveal is drawn at its end at once and asks for no frame.
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.reduce_motion = on;
    }

    /// Whether a reveal still runs at `now` on the frame clock.
    pub fn revealing(&self, now: f64) -> bool {
        !self.reduce_motion
            && self
                .reveal
                .as_ref()
                .is_some_and(|r| r.start.is_none_or(|start| now - start < r.fx.settles_at()))
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// A cell's size in device pixels, once a frame has been drawn.
    pub fn cell_px(&self) -> Option<(u32, u32)> {
        self.atlas.as_ref().map(|a| a.metrics().cell)
    }

    fn prepare(&mut self, gpu: &Gpu, scale: f32) {
        let want = self.style.font_pt.max(1.0) * scale.max(0.01);
        let max_dim = gpu.device.limits().max_texture_dimension_2d;
        let px = atlas::fit_px(&self.face, want, max_dim, self.capacity);
        if self.atlas.as_ref().is_none_or(|a| a.px() != px) {
            let raster = raster::Raster::new(self.face.clone(), px);
            if let Some(old) = &self.atlas {
                self.drawn_before += old.drawn();
            }
            self.atlas = Some(Atlas::new(gpu, raster, self.capacity));
            self.counts.atlases += 1;
            self.bind = None;
            self.packed.clear();
        }
        let n = self.cells.as_slice().len();
        let bytes = (n * Instance::BYTES) as u64;
        if self.instances.as_ref().is_none_or(|b| b.size() < bytes) {
            self.instances = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("cells instances"),
                size: bytes.max(Instance::BYTES as u64),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.packed.clear();
        }
        if self.packed.len() != n {
            // a value no cell packs to, so every cell differs once
            self.packed = vec![
                Instance {
                    words: [u32::MAX; 2]
                };
                n
            ];
            self.dirty = DirtyChunks::new(n);
        }
        if self.bind.is_none()
            && let Some(atlas) = &self.atlas
        {
            self.bind = Some(gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cells"),
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniforms.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(atlas.view()),
                    },
                ],
            }));
        }
    }

    /// Every cell's light at `now`; whether the reveal still runs.
    fn light(&mut self, now: f64, cell: (u32, u32)) -> bool {
        let n = self.cells.as_slice().len();
        self.levels.clear();
        self.levels.resize(n, 1.0);
        let Some(r) = &mut self.reveal else {
            return false;
        };
        let start = *r.start.get_or_insert(now);
        let end = r.fx.settles_at();
        let t = if self.reduce_motion {
            end
        } else {
            (now - start).max(0.0)
        };
        let grid = cellfx::Grid {
            cols: self.cells.cols(),
            rows: self.cells.rows(),
            row_weight: cell.1 as f32 / cell.0.max(1) as f32,
        };
        r.fx.apply(t, &mut self.levels, grid);
        t < end
    }

    fn pack(&mut self, gpu: &Gpu) {
        let Some(atlas) = self.atlas.as_mut() else {
            return;
        };
        atlas.begin_frame();
        for (i, cell) in self.cells.as_slice().iter().enumerate() {
            let placed = atlas.place(gpu, cell.ch);
            if placed.evicted.is_some() {
                self.counts.evicted += 1;
            }
            if placed.overflowed {
                self.counts.overflowed += 1;
            }
            let packed = Instance::pack(Fields {
                slot: placed.slot,
                underline: cell.underline,
                strike: cell.strike,
                ink: cell.ink,
                light: light_byte(self.levels.get(i).copied().unwrap_or(1.0)),
                fill: cell.fill.map_or(0, fill565),
            });
            if self.packed[i] != packed {
                self.packed[i] = packed;
                self.dirty.mark(i);
            }
        }
        self.counts.drawn_glyphs = self.drawn_before + atlas.drawn();
    }

    fn upload(&mut self, gpu: &Gpu) {
        let Some(buffer) = &self.instances else {
            return;
        };
        for run in self.dirty.drain() {
            let bytes: Vec<u8> = self.packed[run.clone()]
                .iter()
                .flat_map(|i| i.bytes())
                .collect();
            gpu.queue
                .write_buffer(buffer, (run.start * Instance::BYTES) as u64, &bytes);
            self.counts.uploaded_bytes += bytes.len() as u64;
            self.counts.uploads += 1;
        }
    }

    fn uniforms(&self, size: (u32, u32), cell: (u32, u32), metrics: Metrics) -> Vec<u8> {
        let (cols, rows) = (u32::from(self.cells.cols()), u32::from(self.cells.rows()));
        let grid = (cell.0 * cols, cell.1 * rows);
        let origin = (
            size.0.saturating_sub(grid.0) / 2,
            size.1.saturating_sub(grid.1) / 2,
        );
        let s = self.style;
        let u: [[f32; 4]; 6] = [
            [size.0 as f32, size.1 as f32, cell.0 as f32, cell.1 as f32],
            [
                origin.0 as f32,
                origin.1 as f32,
                cols as f32,
                if self.encode { 1.0 } else { 0.0 },
            ],
            [
                linear(s.ground[0]),
                linear(s.ground[1]),
                linear(s.ground[2]),
                1.0,
            ],
            [
                linear(s.front[0]),
                linear(s.front[1]),
                linear(s.front[2]),
                s.front_strength,
            ],
            [
                metrics.underline.0 as f32,
                metrics.underline.1 as f32,
                metrics.strike.0 as f32,
                metrics.strike.1 as f32,
            ],
            [s.boost, 0.0, 0.0, 0.0],
        ];
        u.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn clear_color(&self) -> wgpu::Color {
        let g = self.style.ground;
        let c = |b: u8| {
            if self.encode {
                f64::from(b) / 255.0
            } else {
                f64::from(linear(b))
            }
        };
        wgpu::Color {
            r: c(g[0]),
            g: c(g[1]),
            b: c(g[2]),
            a: 1.0,
        }
    }
}

impl Scene3d for CellGrid {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        self.prepare(f.gpu, f.scale);
        let Some(metrics) = self.atlas.as_ref().map(Atlas::metrics) else {
            return Wake::Idle;
        };
        let running = self.light(f.now, metrics.cell);
        self.pack(f.gpu);
        self.upload(f.gpu);
        let u = self.uniforms(f.size, metrics.cell, metrics);
        if u != self.last_uniforms {
            f.gpu.queue.write_buffer(&self.uniforms, 0, &u);
            self.counts.uniform_writes += 1;
            self.last_uniforms = u;
        }
        let clear = self.clear_color();
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cells"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let (Some(bind), Some(instances)) = (&self.bind, &self.instances) {
                let n = self.packed.len() as u32;
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, bind, &[]);
                pass.set_vertex_buffer(0, instances.slice(..));
                pass.draw(0..6, 0..n);
            }
        }
        self.counts.frames += 1;
        if running {
            Wake::Frame
        } else {
            Wake::Idle
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        let cells = std::mem::replace(&mut self.cells, Cells::new(1, 1));
        let mut next = CellGrid::new(gpu, format, self.face.clone(), cells, self.style)
            .with_slots(self.capacity);
        next.reveal = self.reveal.take();
        next.reduce_motion = self.reduce_motion;
        next.counts = self.counts;
        next.drawn_before = self.counts.drawn_glyphs;
        *self = next;
        true
    }
}

#[cfg(test)]
#[path = "cells_tests.rs"]
mod tests;

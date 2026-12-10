//! Dot-matrix and LED boards: any number of boards drawn as LED cells by one fragment shader, each
//! cell a round, square or sized dot lit from its board's level, a dark unlit LED behind it, and a soft glow from the
//! lit cells around it (the halo an LED throws on its neighbors).
//!
//! - **Boards** ([`board`]): the cells as plain numbers, and the builders that turn numbers into them: a sparkline,
//!   bars, a quantized heat grid, a scrolling level history, a shuffled gauge that never twinkles, a line of the
//!   5 x 7 dot font ([`font`]) and an identity glyph per id. [`readout`] is a one-bit menu-bar readout (a word and a
//!   24-bar sparkline) as a board and an alpha bitmap.
//! - **Never twinkling** ([`board::Snap::Device`], the default): the pitch, the dot and every board's origin round
//!   to whole device pixels, and each pixel is lit by where it sits in its own cell in whole pixels, so every dot
//!   covers the same pixels and a grid that moves or zooms does not shimmer. [`board::Snap::Loose`] places the
//!   dots at their exact fractional pixels with an anti-aliased edge: the comparison that does.
//! - **LEDs, not blur.** A lit cell eases toward its level (on in about 40 ms, off in about 160 ms: an LED's
//!   persistence), then the scene rests. [`Layout::peak`] lights the cores past UI white for an EDR layer (put the
//!   scene in [`super::bloom::Bloom`] and [`super::edr_pass::EdrPass`]); at 1 they stop at white.
//! - **At rest it draws nothing.** [`DotMatrix::set`] hands it a new layout; once every cell has reached its level
//!   it answers [`Wake::Idle`].
//!
//! Library-shaped: numbers in, dots out; no window, protocol or service type. The technique references (eDEX-UI's
//! shuffled gauge, immersion's whole-pixel snap, the drunken-bishop walk, rau's amber board) are re-derived.

use super::profile::Profiled;
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, Scene3d, Wake};

pub mod board;
#[cfg(test)]
#[path = "dotmatrix_tests.rs"]
mod dotmatrix_tests;
/// The 5 x 7 dot font lives in the CPU half ([`crate::dotfont`]), so a window without the passes can spell in it too.
pub use crate::dotfont as font;
pub mod readout;

pub use board::{Board, Grid, Snap};

/// The most boards one scene draws.
pub const MAX_PANELS: usize = 24;
/// The most cells one scene draws (all boards together).
pub const MAX_CELLS: usize = 16_384;
/// How fast a cell lights and goes dark, seconds (an exponential ease's time constant).
pub const RISE_S: f64 = 0.04;
pub const FALL_S: f64 = 0.16;
/// A cell closer than this to its level has reached it.
const SETTLED: f32 = 0.004;
/// The uniform block: three header vec4s and four a board.
const UNIFORM_VEC4S: usize = 3 + 4 * MAX_PANELS;

/// A dot's shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dot {
    /// A round LED, lit by the cell's level.
    #[default]
    Round,
    /// A square cell, lit by the cell's level.
    Square,
    /// A round dot at full light whose size is the cell's level (a dot radius by count).
    Sized,
}

impl Dot {
    fn code(self) -> f32 {
        match self {
            Dot::Round => 0.0,
            Dot::Square => 1.0,
            Dot::Sized => 2.0,
        }
    }
}

/// A board's colors, linear light (0..1 at UI white).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DotColors {
    /// A cell at full level.
    pub lit: [f32; 3],
    /// A dark LED.
    pub unlit: [f32; 3],
}

/// One sRGB channel byte as linear light.
fn linear(byte: u8) -> f32 {
    let c = f32::from(byte) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// `0xRRGGBB` as linear light.
pub fn srgb(hex: u32) -> [f32; 3] {
    [
        linear((hex >> 16) as u8),
        linear((hex >> 8) as u8),
        linear(hex as u8),
    ]
}

impl DotColors {
    /// An ink from two `0xRRGGBB` sRGB colors.
    pub fn from_srgb(lit: u32, unlit: u32) -> DotColors {
        DotColors {
            lit: srgb(lit),
            unlit: srgb(unlit),
        }
    }

    /// Amber LEDs on a deep blue board (#FFBE00 on #000A28: a game-of-life board's palette).
    pub fn amber() -> DotColors {
        DotColors::from_srgb(0xffbe00, 0x0b1430)
    }

    /// A green phosphor.
    pub fn phosphor() -> DotColors {
        DotColors::from_srgb(0x5dff8a, 0x0a1f14)
    }

    /// A cool cyan signal.
    pub fn signal() -> DotColors {
        DotColors::from_srgb(0x46d9ff, 0x0b1a26)
    }

    /// A warm red, for what is over its budget.
    pub fn red() -> DotColors {
        DotColors::from_srgb(0xff4d3a, 0x2a0d0d)
    }
}

/// One board placed on the view.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub board: Board,
    /// The board's top-left, points from the view's top-left.
    pub at: [f32; 2],
    /// From one cell to the next, points.
    pub pitch_pt: f32,
    /// A dot's width, points.
    pub dot_pt: f32,
    pub dot: Dot,
    pub ink: DotColors,
    pub snap: Snap,
}

impl Panel {
    /// A round-dot board at `at` with `pitch_pt`, its dots 70 % of the pitch, snapped.
    pub fn new(board: Board, at: [f32; 2], pitch_pt: f32, ink: DotColors) -> Panel {
        Panel {
            board,
            at,
            pitch_pt,
            dot_pt: pitch_pt * 0.7,
            dot: Dot::Round,
            ink,
            snap: Snap::Device,
        }
    }

    /// The same board with dots of `dot`'s shape.
    pub fn shaped(mut self, dot: Dot) -> Panel {
        self.dot = dot;
        self
    }

    /// The same board with dots `dot_pt` wide.
    pub fn dot_pt(mut self, dot_pt: f32) -> Panel {
        self.dot_pt = dot_pt;
        self
    }

    /// The same board snapped or loose.
    pub fn snap(mut self, snap: Snap) -> Panel {
        self.snap = snap;
        self
    }

    /// The board's size, points.
    pub fn size_pt(&self) -> [f32; 2] {
        [
            f32::from(self.board.cols()) * self.pitch_pt,
            f32::from(self.board.rows()) * self.pitch_pt,
        ]
    }
}

/// What the scene draws: its boards, how much they glow and how bright a lit core is.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub panels: Vec<Panel>,
    /// The halo's strength, 0 (none) to 1.
    pub glow: f32,
    /// A lit core's light, multiples of UI white (1 for an 8-bit view; more on an EDR layer).
    pub peak: f32,
    /// Every board's pitch and dot multiplied by this (a zoom; 1 unless swept).
    pub zoom: f32,
    /// The view's ground, linear light.
    pub ground: [f32; 3],
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            panels: Vec::new(),
            glow: 0.6,
            peak: 1.0,
            zoom: 1.0,
            ground: srgb(0x05070d),
        }
    }
}

/// The boards' cells, laid end to end, and each board's first cell.
fn cells(layout: &Layout) -> (Vec<f32>, Vec<usize>) {
    let mut levels = Vec::new();
    let mut offsets = Vec::new();
    for panel in layout.panels.iter().take(MAX_PANELS) {
        if levels.len() + panel.board.levels().len() > MAX_CELLS {
            break;
        }
        offsets.push(levels.len());
        levels.extend_from_slice(panel.board.levels());
    }
    (levels, offsets)
}

/// Whether a scene drawing into `format` writes display (sRGB-encoded) values: an 8-bit target that does not encode
/// them itself. A float target (the bloom's or the EDR pass's source) and an `*Srgb` view take linear light.
pub fn encodes(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
    )
}

/// The uniform block for `layout` on a `size` pixel view at `scale` pixels a point, its boards' cells at `offsets`,
/// into a target that wants display values when `encode` ([`encodes`]).
fn uniforms(
    layout: &Layout,
    offsets: &[usize],
    size: (u32, u32),
    scale: f32,
    encode: bool,
) -> Vec<[f32; 4]> {
    let mut u = vec![[0.0f32; 4]; UNIFORM_VEC4S];
    let shown = offsets.len();
    u[0] = [size.0 as f32, size.1 as f32, shown as f32, layout.glow];
    u[1] = [
        layout.peak,
        layout.ground[0],
        layout.ground[1],
        layout.ground[2],
    ];
    u[2] = [if encode { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0];
    for (k, (panel, offset)) in layout.panels.iter().zip(offsets).enumerate() {
        let grid = Grid::new(
            panel.at,
            panel.pitch_pt * layout.zoom,
            panel.dot_pt * layout.zoom,
            scale,
            panel.snap,
        );
        let base = 3 + k * 4;
        u[base] = [
            grid.origin[0],
            grid.origin[1],
            f32::from(panel.board.cols()),
            f32::from(panel.board.rows()),
        ];
        u[base + 1] = [grid.pitch, grid.dot, *offset as f32, panel.dot.code()];
        let snapped = if panel.snap == Snap::Device { 1.0 } else { 0.0 };
        u[base + 2] = [
            panel.ink.lit[0],
            panel.ink.lit[1],
            panel.ink.lit[2],
            snapped,
        ];
        u[base + 3] = [
            panel.ink.unlit[0],
            panel.ink.unlit[1],
            panel.ink.unlit[2],
            0.0,
        ];
    }
    u
}

/// One ease step of `shown` toward `target` over `dt` seconds; `true` while a cell has not reached its level.
pub fn ease(shown: &mut [f32], target: &[f32], dt: f64) -> bool {
    let rise = 1.0 - (-dt / RISE_S).exp() as f32;
    let fall = 1.0 - (-dt / FALL_S).exp() as f32;
    let mut moving = false;
    for (s, t) in shown.iter_mut().zip(target) {
        let d = t - *s;
        if d.abs() <= SETTLED {
            *s = *t;
            continue;
        }
        *s += d * if d > 0.0 { rise } else { fall };
        if (t - *s).abs() <= SETTLED {
            *s = *t;
        } else {
            moving = true;
        }
    }
    moving
}

const SHADER: &str = crate::wgsl::DOT_MATRIX;

/// The boards as a scene: one full-screen pass, the cells in one storage buffer.
pub struct DotMatrix {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    cells: wgpu::Buffer,
    layout: Layout,
    /// The cells as drawn (easing toward the layout's) and their shape (each board's cell count).
    shown: Vec<f32>,
    shape: Vec<usize>,
    last: Option<f64>,
    encode: bool,
}

impl DotMatrix {
    /// The scene drawing into `format` (an 8-bit sRGB drawable, or the bloom's or EDR pass's linear source).
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> DotMatrix {
        let device = &gpu.device;
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("dotmatrix"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("dotmatrix"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_dots"),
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
            label: Some("dotmatrix uniforms"),
            size: (UNIFORM_VEC4S * 16) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let cells = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dotmatrix cells"),
            size: (MAX_CELLS * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("dotmatrix"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: cells.as_entire_binding(),
                },
            ],
        });
        DotMatrix {
            pipeline,
            bind,
            uniforms,
            cells,
            layout: Layout::default(),
            shown: Vec::new(),
            shape: Vec::new(),
            last: None,
            encode: encodes(format),
        }
    }

    /// The boards to draw from the next frame on. A board whose cells keep their count eases to its new levels;
    /// a new or reshaped set of boards is drawn at its levels at once.
    pub fn set(&mut self, layout: Layout) {
        let shape: Vec<usize> = layout
            .panels
            .iter()
            .map(|p| p.board.levels().len())
            .collect();
        if shape != self.shape {
            self.shown = cells(&layout).0;
            self.shape = shape;
        }
        self.layout = layout;
    }

    /// The layout drawn.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }
}

impl Scene3d for DotMatrix {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let (target, offsets) = cells(&self.layout);
        if self.shown.len() != target.len() {
            self.shown = target.clone();
        }
        let dt = self.last.map_or(0.0, |last| (f.now - last).max(0.0));
        let moving = ease(&mut self.shown, &target, dt);
        self.last = moving.then_some(f.now);
        let u = uniforms(&self.layout, &offsets, f.size, f.scale, self.encode);
        let bytes: Vec<u8> = u.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        f.gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
        if !self.shown.is_empty() {
            let cells: Vec<u8> = self.shown.iter().flat_map(|v| v.to_le_bytes()).collect();
            f.gpu.queue.write_buffer(&self.cells, 0, &cells);
        }
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("dotmatrix"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.target,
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
            pass.set_bind_group(0, &self.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        if moving {
            Wake::Frame
        } else {
            Wake::Idle
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        let layout = std::mem::take(&mut self.layout);
        *self = DotMatrix::new(gpu, format);
        self.set(layout);
        true
    }
}

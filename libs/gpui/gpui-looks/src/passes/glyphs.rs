//! The terminal look (concept 2, "the fox on a terminal"): a surface3d post-pass that draws any scene as terminal
//! glyphs, made the kit's. The `effect` shades what GPUI draws and cannot reach
//! a native surface; this is the same look inside one.
//!
//! - **How.** [`GlyphPass`] wraps a [`Scene3d`]. With a [`GlyphStyle`] on, the scene draws into a texture on the view's own
//!   device (at a fraction of the drawable's size, [`source_divisor`]: a cell reads four taps, so a 10 pt cell needs
//!   no more than a few texels), then one full-screen pass draws the drawable as a grid of cells, each cell one glyph
//!   of a ten-step ramp ([`GLYPHS`], 5 x 6 dots built here from ASCII art, never a font) picked by the cell's light
//!   and coverage, in one of four inks ([`Ink`]). With the look off the scene draws straight to the drawable, as
//!   before, and the texture is let go.
//! - **Per surface.** Each view holds its own [`GlyphControl`]: the window turns the look on or off, or changes its
//!   ink or cell, and asks the view for a frame (the view's `Surface3d::request_frame`). The pass reads the control at
//!   the frame's start.
//! - **At rest it draws nothing.** The pass answers what its scene answers: a fox at rest presents 0 frames with the
//!   look on, and a change of look draws exactly one frame (the scene's draw at its held pose, through the pass).
//! - **Transparent or not.** [`GlyphStyle::backdrop`] fills the view with the ink's terminal ground (an opaque screen);
//!   off, only the cells draw (premultiplied, over what is behind a transparent view, such as the fox window's card).
//! - **Counted.** [`GlyphControl::counts`]: frames drawn through the pass and frames drawn plain, from any thread.
//! - **In place.** A scene that renders into a colour target of its own (three-rs's canvas) hands it to the pass
//!   ([`Scene3d::draw_own`]), and the pass samples it there: no copy of the frame into the pass's texture
//!   ([`GlyphControl::copies`] stays 0). Any other scene draws into the pass's texture as above.
//! - **Modes** ([`GlyphMethod`], the look's `mode`): the ramp (the cheap mode, above), **shape** (each cell's 8 x 8
//!   samples matched against the glyphs' 8 x 8 masks, a compute pass with an exact temporal skip), **braille** (2 x 4
//!   dithered dots, gap-filled) and **edges** (the ramp with `-`, `\`, `|`, `/` along strong edges); `modes` is how,
//!   `table` the glyphs they draw.
//! - **Styles** ([`styles`]): **half block** (each cell two colored pixels, upper and lower, snapped
//!   to a [`BlockColors`]), **octant** (2 x 4 blocks a cell in two colors, snapped) and **flow** (the scene streams
//!   down its own columns for [`styles::FLOW_S`], then lands back on the still ramp and rests). The block styles draw
//!   in the look's palette, not its ink; [`GlyphStyle::auto_levels`] stretches the frame's darkest to lightest covered
//!   light over the palette first.
//! - **Its twin** ([`grid`]): which glyph each cell of the ramp mode should show over a source frame, and which each
//!   cell of a drawn frame does show, so a test holds the pass's cells over any scene.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::profile::{self, Profiled};
use super::shaders::TimedShaders;
use super::{wgpu, Frame, Gpu, OwnFrame, Scene3d, Wake};

// The ramp's cell grid on the CPU (the pass's twin and a drawn frame's reader), for tests and receipts.
pub mod grid;
#[cfg(test)]
mod grid_tests;
pub mod modes;
#[cfg(test)]
mod modes_tests;
#[cfg(test)]
mod own_tests;
pub mod styles;
#[cfg(test)]
mod styles_tests;
pub mod table;

/// The ramp, darkest first, each glyph 5 dots wide and 6 tall (`#` is ink); the showcase's, unchanged.
pub const GLYPHS: [(char, [&str; 6]); 10] = [
    (' ', [".....", ".....", ".....", ".....", ".....", "....."]),
    ('.', [".....", ".....", ".....", ".....", "..#..", "....."]),
    (':', [".....", "..#..", ".....", ".....", "..#..", "....."]),
    ('-', [".....", ".....", ".###.", ".....", ".....", "....."]),
    ('+', [".....", "..#..", ".###.", "..#..", ".....", "....."]),
    ('=', [".....", ".###.", ".....", ".###.", ".....", "....."]),
    ('%', ["##.##", "##.#.", "..#..", ".#.##", "##.##", "....."]),
    ('#', [".#.#.", "#####", ".#.#.", "#####", ".#.#.", "....."]),
    ('*', ["#.#.#", ".###.", "#####", ".###.", "#.#.#", "....."]),
    ('@', [".###.", "#...#", "#.###", "#.#.#", "#.###", ".###."]),
];

/// A glyph's dots as bits: row r, column c at bit r * 5 + c.
pub fn bits(rows: &[&str; 6]) -> u32 {
    let mut b = 0u32;
    for (r, row) in rows.iter().enumerate() {
        for (c, ch) in row.chars().enumerate() {
            if ch == '#' {
                b |= 1 << (r * 5 + c);
            }
        }
    }
    b
}

/// Whether glyph `g` inks the dot at column `x` (0..5), row `y` (0..6).
pub fn dot(g: usize, x: u32, y: u32) -> bool {
    bits(&GLYPHS[g.min(9)].1) >> (y.min(5) * 5 + x.min(4)) & 1 == 1
}

/// The ramp step a cell takes from its averaged color (RGBA 0..1, premultiplied as a scene draws it): its coverage
/// times a floor plus its light. The shader's rule (`fs_glyphs`), for tests and receipts.
pub fn step_of(c: [f32; 4]) -> usize {
    let light = c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114;
    let level = (c[3] * (0.25 + light * 1.1)).clamp(0.0, 1.0);
    ((level * 9.99) as usize).min(9)
}

/// The smallest and largest cell, in points (a cell is 6/5 as tall as it is wide).
pub const CELL_MIN_PT: f32 = 4.0;
pub const CELL_MAX_PT: f32 = 32.0;

/// The inks a terminal shows a scene in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// A green phosphor screen.
    Phosphor,
    /// An amber screen.
    Amber,
    /// The signal ramp (deep blue to acid green to white by the cell's light), vulpine's palette.
    Signal,
    /// The scene's own color under each cell.
    Source,
}

impl Ink {
    pub const ALL: [Ink; 4] = [Ink::Phosphor, Ink::Amber, Ink::Signal, Ink::Source];

    /// The ink in words (a control's description, a log line).
    pub fn word(self) -> &'static str {
        match self {
            Ink::Phosphor => "Phosphor",
            Ink::Amber => "Amber",
            Ink::Signal => "Signal",
            Ink::Source => "Source color",
        }
    }

    /// The ink as a flag's word.
    pub fn id(self) -> &'static str {
        match self {
            Ink::Phosphor => "phosphor",
            Ink::Amber => "amber",
            Ink::Signal => "signal",
            Ink::Source => "source",
        }
    }

    pub fn parse(word: &str) -> Option<Ink> {
        Ink::ALL.into_iter().find(|i| i.id() == word)
    }

    /// The next ink, or none after the last (a control that cycles off, phosphor, amber, signal, source, off).
    pub fn next(self) -> Option<Ink> {
        let at = Ink::ALL.iter().position(|i| *i == self).unwrap_or(0);
        Ink::ALL.get(at + 1).copied()
    }

    /// The ink's color, its terminal ground and how the shader colors a cell (0 the ink, 1 the signal ramp, 2 the
    /// scene's own color).
    fn colors(self) -> ([f32; 3], [f32; 3], f32) {
        const GROUND: [f32; 3] = [0.012, 0.016, 0.035];
        match self {
            Ink::Phosphor => ([0.2, 1.0, 0.4], [0.008, 0.035, 0.016], 0.0),
            Ink::Amber => ([1.0, 0.69, 0.0], [0.035, 0.02, 0.0], 0.0),
            Ink::Signal => ([0.22, 1.0, 0.53], GROUND, 1.0),
            Ink::Source => ([1.0, 1.0, 1.0], GROUND, 2.0),
        }
    }
}

/// How a cell picks what it draws ([`modes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphMethod {
    /// The ten-step ramp by the cell's light and coverage ([`step_of`]): the cheap mode, the original's.
    Ramp,
    /// The glyph whose shape fits the cell's 8 x 8 samples best (a compute pass; the ramp on flat cells).
    Shape,
    /// Braille-like cells of 2 x 4 dithered dots.
    Braille,
    /// The ramp, with line glyphs along strong edges.
    Edges,
    /// Two colored pixels a cell (the upper and the lower half, a terminal's `▀`), snapped to the palette.
    HalfBlock,
    /// 2 x 4 blocks a cell in the cell's two colors (a terminal's octants), snapped to the palette.
    Octant,
    /// The ramp, streaming down its columns for [`styles::FLOW_S`] after the look changes, then still.
    Flow,
}

impl GlyphMethod {
    pub const ALL: [GlyphMethod; 7] = [
        GlyphMethod::Ramp,
        GlyphMethod::Shape,
        GlyphMethod::Braille,
        GlyphMethod::Edges,
        GlyphMethod::HalfBlock,
        GlyphMethod::Octant,
        GlyphMethod::Flow,
    ];

    /// The mode in words (a control's label).
    pub fn word(self) -> &'static str {
        match self {
            GlyphMethod::Ramp => "Ramp",
            GlyphMethod::Shape => "Shape",
            GlyphMethod::Braille => "Braille",
            GlyphMethod::Edges => "Edges",
            GlyphMethod::HalfBlock => "Half block",
            GlyphMethod::Octant => "Octant",
            GlyphMethod::Flow => "Flow",
        }
    }

    /// The mode as a flag's word.
    pub fn id(self) -> &'static str {
        match self {
            GlyphMethod::Ramp => "ramp",
            GlyphMethod::Shape => "shape",
            GlyphMethod::Braille => "braille",
            GlyphMethod::Edges => "edges",
            GlyphMethod::HalfBlock => "halfblock",
            GlyphMethod::Octant => "octant",
            GlyphMethod::Flow => "flow",
        }
    }

    pub fn parse(word: &str) -> Option<GlyphMethod> {
        GlyphMethod::ALL.into_iter().find(|m| m.id() == word)
    }

    /// The next mode, round to the ramp after the last (a control that cycles).
    pub fn next(self) -> GlyphMethod {
        let at = GlyphMethod::ALL
            .iter()
            .position(|m| *m == self)
            .unwrap_or(0);
        GlyphMethod::ALL[(at + 1) % GlyphMethod::ALL.len()]
    }

    /// Whether the mode draws in the look's [`BlockColors`] (the block styles) rather than its [`Ink`].
    pub fn paletted(self) -> bool {
        matches!(self, GlyphMethod::HalfBlock | GlyphMethod::Octant)
    }
}

/// The colors the block styles snap to ([`GlyphMethod::paletted`]), darkest first: the first is the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockColors {
    /// The signal ramp quantized to five: ground, deep blue, signal blue, acid green, white (vulpine's palette).
    Signal,
    /// Four greens of a handheld's reflective screen.
    Handheld,
    /// Black, cyan, magenta and white: the four-color graphics card's high palette.
    Cga,
    /// The 6 x 6 x 6 color cube of a 256-color terminal, each channel snapped on its own.
    Cube,
}

impl BlockColors {
    pub const ALL: [BlockColors; 4] = [
        BlockColors::Signal,
        BlockColors::Handheld,
        BlockColors::Cga,
        BlockColors::Cube,
    ];

    /// The palette in words (a control's label).
    pub fn word(self) -> &'static str {
        match self {
            BlockColors::Signal => "Signal 5",
            BlockColors::Handheld => "Handheld 4",
            BlockColors::Cga => "CGA 4",
            BlockColors::Cube => "256-color cube",
        }
    }

    /// The palette as a flag's word.
    pub fn id(self) -> &'static str {
        match self {
            BlockColors::Signal => "signal",
            BlockColors::Handheld => "handheld",
            BlockColors::Cga => "cga",
            BlockColors::Cube => "cube",
        }
    }

    pub fn parse(word: &str) -> Option<BlockColors> {
        BlockColors::ALL.into_iter().find(|p| p.id() == word)
    }

    /// The palette's colors as the drawable stores them (sRGB-encoded, 0..1), darkest first; the cube's are its
    /// ground alone (its colors are the cube's levels, [`styles::CUBE_LEVELS`]).
    pub fn colors(self) -> &'static [[f32; 3]] {
        match self {
            BlockColors::Signal => &styles::SIGNAL5,
            BlockColors::Handheld => &styles::HANDHELD4,
            BlockColors::Cga => &styles::CGA4,
            BlockColors::Cube => &styles::CUBE_GROUND,
        }
    }
}

/// The terminal look of one view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphStyle {
    pub ink: Ink,
    /// A cell's width in points ([`CELL_MIN_PT`]..=[`CELL_MAX_PT`]).
    pub cell_pt: f32,
    /// Fill the view with the ink's ground (an opaque screen); off, only the cells draw.
    pub backdrop: bool,
    /// How a cell picks its glyph.
    pub mode: GlyphMethod,
    /// What the block styles snap to ([`GlyphMethod::paletted`]; the glyph modes draw in the ink).
    pub palette: BlockColors,
    /// The block styles stretch the frame's darkest to lightest covered light over the palette first.
    pub auto_levels: bool,
}

impl GlyphStyle {
    /// `ink` in 10 pt cells, no backdrop.
    pub fn new(ink: Ink) -> GlyphStyle {
        GlyphStyle {
            ink,
            cell_pt: 10.0,
            backdrop: false,
            mode: GlyphMethod::Ramp,
            palette: BlockColors::Signal,
            auto_levels: false,
        }
    }

    pub fn palette(self, palette: BlockColors) -> GlyphStyle {
        GlyphStyle { palette, ..self }
    }

    pub fn auto_levels(self, auto_levels: bool) -> GlyphStyle {
        GlyphStyle {
            auto_levels,
            ..self
        }
    }

    pub fn mode(self, mode: GlyphMethod) -> GlyphStyle {
        GlyphStyle { mode, ..self }
    }

    pub fn cell(self, cell_pt: f32) -> GlyphStyle {
        GlyphStyle { cell_pt, ..self }
    }

    pub fn backdrop(self, backdrop: bool) -> GlyphStyle {
        GlyphStyle { backdrop, ..self }
    }

    /// The cell's width in device pixels at `scale`, clamped to the range.
    pub fn cell_px(&self, scale: f32) -> f32 {
        let pt = if self.cell_pt.is_finite() {
            self.cell_pt
        } else {
            10.0
        };
        pt.clamp(CELL_MIN_PT, CELL_MAX_PT) * scale.max(0.5)
    }

    /// How much smaller than the drawable the scene draws under this look: [`source_divisor`], except the shape
    /// mode keeps about 8 texels across a cell for its 8 x 8 samples (1 under a 16 px cell, at most 4).
    pub fn divisor(&self, scale: f32) -> u32 {
        let cell = self.cell_px(scale);
        match self.mode {
            GlyphMethod::Shape => (cell / 8.0).floor().clamp(1.0, 4.0) as u32,
            _ => source_divisor(cell),
        }
    }
}

/// How much smaller than the drawable the scene draws under the look: a cell `cell_px` wide reads four taps, so the
/// scene needs about five texels across a cell (1 for a cell under 10 px, at most 4).
pub fn source_divisor(cell_px: f32) -> u32 {
    (cell_px / 5.0).floor().clamp(1.0, 4.0) as u32
}

/// The size the scene draws at under the look: the drawable's, divided and rounded up.
pub fn source_size(size: (u32, u32), divisor: u32) -> (u32, u32) {
    let d = divisor.max(1);
    (size.0.div_ceil(d).max(1), size.1.div_ceil(d).max(1))
}

#[derive(Debug, Default)]
struct Shared {
    look: Mutex<Option<GlyphStyle>>,
    passes: AtomicU64,
    plain: AtomicU64,
    /// Frames whose scene drew into the pass's own source texture rather than handing the pass its own colour target.
    copies: AtomicU64,
    /// The flow keeps streaming while held ([`GlyphControl::hold_flow`]).
    hold: AtomicBool,
}

/// One view's terminal look, shared between the window (main thread) and its scene (the producer thread).
#[derive(Clone, Debug, Default)]
pub struct GlyphControl(Arc<Shared>);

/// What a [`GlyphPass`] drew.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlyphCounts {
    /// Frames drawn through the pass (the look on).
    pub passes: u64,
    /// Frames the scene drew straight to the drawable (the look off).
    pub plain: u64,
}

impl GlyphControl {
    pub fn new(look: Option<GlyphStyle>) -> GlyphControl {
        let control = GlyphControl::default();
        control.set(look);
        control
    }

    /// Sets the look (`None`: off); `true` when it changed, so the window asks the view for a frame.
    pub fn set(&self, look: Option<GlyphStyle>) -> bool {
        let mut held = self.0.look.lock().unwrap_or_else(|p| p.into_inner());
        if *held == look {
            return false;
        }
        *held = look;
        true
    }

    pub fn look(&self) -> Option<GlyphStyle> {
        *self.0.look.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Hold the [`GlyphMethod::Flow`] streaming (a model thinking), or let it land (the reply starts): held, each wave
    /// starts again where the last landed; let go, the wave running lands within [`styles::FLOW_S`] and the pass rests.
    /// `true` when it changed, so the window asks the view for a frame.
    pub fn hold_flow(&self, held: bool) -> bool {
        self.0.hold.swap(held, Relaxed) != held
    }

    /// Whether the flow is held.
    pub fn flow_held(&self) -> bool {
        self.0.hold.load(Relaxed)
    }

    /// Frames drawn through the pass whose scene drew into the pass's own source texture for the pass to sample (any
    /// thread). A scene that hands the pass its own colour target ([`Scene3d::draw_own`]) is sampled in place and
    /// leaves this at 0; for any other scene it counts every look frame.
    pub fn copies(&self) -> u64 {
        self.0.copies.load(Relaxed)
    }

    pub fn counts(&self) -> GlyphCounts {
        GlyphCounts {
            passes: self.0.passes.load(Relaxed),
            plain: self.0.plain.load(Relaxed),
        }
    }
}

/// Words in the uniform block (six vec4s).
pub const UNIFORM_WORDS: usize = 24;

/// The uniform block for `look` on a drawable of `size` pixels at `scale`: the resolution, the cell, the ink's mode,
/// its color, its ground (w: the backdrop), the ramp's bits.
pub fn uniform_words(look: &GlyphStyle, size: (u32, u32), scale: f32) -> [u32; UNIFORM_WORDS] {
    let (ink, ground, mode) = look.ink.colors();
    let mut w = [0u32; UNIFORM_WORDS];
    let floats = [
        size.0 as f32,
        size.1 as f32,
        look.cell_px(scale),
        mode,
        ink[0],
        ink[1],
        ink[2],
        1.0,
        ground[0],
        ground[1],
        ground[2],
        if look.backdrop { 1.0 } else { 0.0 },
    ];
    for (i, f) in floats.iter().enumerate() {
        w[i] = f.to_bits();
    }
    for (i, (_, rows)) in GLYPHS.iter().enumerate() {
        w[12 + i] = bits(rows);
    }
    w
}

const SHADER: &str = crate::wgsl::GLYPHS;

struct Gpus {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    sampler: wgpu::Sampler,
}

fn resources(gpu: &Gpu, format: wgpu::TextureFormat) -> Gpus {
    let device = &gpu.device;
    let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("glyphs"),
        source: wgpu::ShaderSource::Wgsl(SHADER.into()),
    });
    let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("glyphs"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_glyphs"),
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
        label: Some("glyph uniforms"),
        size: (UNIFORM_WORDS * 4) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("glyph source"),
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

/// The texture the scene draws into under the look, and its bind group.
struct Source {
    size: (u32, u32),
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

/// The scene's own colour target ([`Scene3d::draw_own`]) and its bind group, kept while the scene hands out the same
/// texture: the view the modes read stays the same view, so they keep their bind groups too.
struct Own {
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
}

/// Where the pass's next frame writes its GPU time (a receipt's timer, `vulpine_gpui_surface::gpu_timer::GpuTimer`):
/// the query set, the index the first glyph pass stamps at its start and the one the last stamps at its end. The
/// scene's own passes are not timed.
#[derive(Clone, Debug)]
pub struct PassStamps {
    pub set: wgpu::QuerySet,
    pub begin: u32,
    pub end: u32,
}

/// A scene drawn as terminal glyphs while its [`GlyphControl`] has a look, and as itself while it has none.
pub struct GlyphPass<S> {
    inner: S,
    control: GlyphControl,
    format: wgpu::TextureFormat,
    gpus: Gpus,
    source: Option<Source>,
    own: Option<Own>,
    stamps: Option<PassStamps>,
    /// The modes past the ramp (their pipelines built the first frame each draws).
    modes: modes::Modes,
    /// The look the last frame drew (`None`: off), and when the flow began (the surface's clock).
    drawn: Option<GlyphStyle>,
    flow_from: f64,
}

impl<S: Scene3d> GlyphPass<S> {
    /// Wraps `inner` (built on `gpu` for `format`, as any scene); `control` is the window's handle on its look.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        inner: S,
        control: GlyphControl,
    ) -> GlyphPass<S> {
        GlyphPass {
            inner,
            control,
            format,
            gpus: resources(gpu, format),
            source: None,
            own: None,
            stamps: None,
            modes: modes::Modes::new(gpu, format),
            drawn: None,
            flow_from: 0.0,
        }
    }

    /// Seconds into the flow at `now` (the flow begins when the look changes to one in [`GlyphMethod::Flow`]), or
    /// [`styles::FLOW_S`] once it has landed and for every other mode.
    fn flow_time(&mut self, look: GlyphStyle, now: f64) -> f32 {
        if self.drawn != Some(look) {
            self.drawn = Some(look);
            self.flow_from = now;
        }
        if look.mode != GlyphMethod::Flow {
            return styles::FLOW_S as f32;
        }
        let (t, restart) = styles::flow_clock(now - self.flow_from, self.control.flow_held());
        if restart {
            self.flow_from = now;
        }
        t
    }

    /// The cells the shape mode worked out (not skipped as unchanged) since the last call, read back on `gpu` (a test's
    /// or a receipt's; a window never reads it). `None` before the shape mode drew.
    #[doc(hidden)]
    pub fn take_matched(&self, gpu: &Gpu) -> Option<u32> {
        self.modes.take_matched(gpu)
    }

    /// The shape mode's kept cells, read back on `gpu` (a test's).
    #[doc(hidden)]
    pub fn shape_cells(&self, gpu: &Gpu) -> Option<Vec<modes::CellFit>> {
        self.modes.cells(gpu)
    }

    /// The next frame's glyph passes write their GPU time into `stamps` (a receipt's; a window never asks).
    #[doc(hidden)]
    pub fn stamp_next(&mut self, stamps: Option<PassStamps>) {
        self.stamps = stamps;
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    pub fn control(&self) -> &GlyphControl {
        &self.control
    }

    fn source(
        &mut self,
        device: &wgpu::Device,
        size: (u32, u32),
    ) -> (wgpu::TextureView, wgpu::BindGroup) {
        if self.source.as_ref().is_none_or(|s| s.size != size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("glyph source"),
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
            let bind = self.bind(device, &view);
            self.source = Some(Source { size, view, bind });
        }
        let s = self.source.as_ref().expect("made above");
        (s.view.clone(), s.bind.clone())
    }

    /// The scene's own colour target `view` and its bind group, both kept until the scene hands out another texture
    /// (three-rs rebuilds its canvas on a resize).
    fn own(
        &mut self,
        device: &wgpu::Device,
        view: wgpu::TextureView,
    ) -> (wgpu::TextureView, wgpu::BindGroup) {
        if self
            .own
            .as_ref()
            .is_none_or(|o| o.view.texture() != view.texture())
        {
            let bind = self.bind(device, &view);
            self.own = Some(Own { view, bind });
        }
        let o = self.own.as_ref().expect("made above");
        (o.view.clone(), o.bind.clone())
    }

    fn bind(&self, device: &wgpu::Device, view: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glyphs"),
            layout: &self.gpus.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.gpus.uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.gpus.sampler),
                },
            ],
        })
    }
}

impl<S: Scene3d> Scene3d for GlyphPass<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let Some(look) = self.control.look() else {
            // Off: the scene as itself, and the source texture (and the modes' buffers) let go.
            self.source = None;
            self.own = None;
            self.modes.release();
            self.drawn = None;
            self.control.0.plain.fetch_add(1, Relaxed);
            return self.inner.draw(f);
        };
        let flow_t = self.flow_time(look, f.now);
        let divisor = look.divisor(f.scale);
        let size = source_size(f.size, divisor);
        let device = f.gpu.device.clone();
        let scale = f.scale / divisor as f32;
        let (view, bind, wake) = profile::group(f.encoder, "scene", |encoder| {
            // the scene's own colour target, sampled in place, when it hands one out
            let mut own_frame = OwnFrame {
                gpu: f.gpu,
                encoder,
                size,
                scale,
                now: f.now,
            };
            if let Some(own) = self.inner.draw_own(&mut own_frame) {
                self.source = None;
                let (view, bind) = self.own(&device, own.view);
                return (view, bind, own.wake);
            }
            self.own = None;
            let (view, bind) = self.source(&device, size);
            let wake = self.inner.draw(&mut Frame {
                gpu: f.gpu,
                encoder: own_frame.encoder,
                target: &view,
                format: f.format,
                size,
                scale,
                now: f.now,
            });
            self.control.0.copies.fetch_add(1, Relaxed);
            (view, bind, wake)
        });
        let stamps = self.stamps.take();
        if look.mode == GlyphMethod::Ramp {
            self.modes.release();
        } else {
            self.modes.draw(modes::Draw {
                device: &device,
                gpu: f.gpu,
                encoder: &mut *f.encoder,
                target: f.target,
                source: &view,
                sampler: &self.gpus.sampler,
                look,
                size: f.size,
                scale: f.scale,
                stamps: stamps.as_ref(),
                flow_t,
            });
            self.control.0.passes.fetch_add(1, Relaxed);
            // the flow draws every frame until it lands; the frame it lands on is the still ramp, at rest
            if f64::from(flow_t) < styles::FLOW_S {
                return Wake::Frame;
            }
            return wake;
        }
        let words = uniform_words(&look, f.size, f.scale);
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_ne_bytes()).collect();
        f.gpu.queue.write_buffer(&self.gpus.uniforms, 0, &bytes);
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glyphs"),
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
                timestamp_writes: stamps.as_ref().map(|t| wgpu::RenderPassTimestampWrites {
                    query_set: &t.set,
                    beginning_of_pass_write_index: Some(t.begin),
                    end_of_pass_write_index: Some(t.end),
                }),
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
        self.source = None;
        self.own = None;
        self.modes = modes::Modes::new(gpu, format);
        self.drawn = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ramp_darkens_to_light_and_fits_its_cells() {
        let mut last = 0;
        for (ch, rows) in GLYPHS {
            assert!(rows.iter().all(|r| r.len() == 5), "{ch}");
            let ink = bits(&rows).count_ones();
            assert!(
                ink >= last,
                "{ch} has less ink ({ink}) than the glyph before ({last})"
            );
            last = ink;
        }
        assert_eq!(bits(&GLYPHS[0].1), 0);
        assert_eq!(bits(&GLYPHS[1].1), 1 << (4 * 5 + 2));
        assert!(dot(9, 1, 0) && !dot(9, 0, 0), "@'s top row is .###.");
    }

    #[test]
    fn a_cell_takes_its_step_from_coverage_and_light() {
        assert_eq!(
            step_of([0.0, 0.0, 0.0, 0.0]),
            0,
            "nothing drawn: a blank cell"
        );
        assert_eq!(step_of([1.0, 1.0, 1.0, 1.0]), 9, "white: @");
        assert_eq!(step_of([0.5, 0.5, 0.5, 1.0]), 7, "mid gray: #");
        assert_eq!(step_of([0.0, 0.0, 0.0, 1.0]), 2, "black, covered: :");
    }

    #[test]
    fn the_source_shrinks_with_the_cell_and_is_never_empty() {
        assert_eq!(source_divisor(8.0), 1);
        assert_eq!(source_divisor(10.0), 2);
        assert_eq!(source_divisor(20.0), 4);
        assert_eq!(source_divisor(64.0), 4);
        assert_eq!(source_size((557, 280), 2), (279, 140));
        assert_eq!(source_size((1, 1), 4), (1, 1));
        assert_eq!(GlyphStyle::new(Ink::Amber).cell(100.0).cell_px(2.0), 64.0);
        assert_eq!(
            GlyphStyle::new(Ink::Amber).cell(f32::NAN).cell_px(1.0),
            10.0
        );
    }

    #[test]
    fn the_inks_cycle_to_off_and_parse_their_words() {
        assert_eq!(Ink::Phosphor.next(), Some(Ink::Amber));
        assert_eq!(Ink::Source.next(), None);
        for ink in Ink::ALL {
            assert_eq!(Ink::parse(ink.id()), Some(ink));
        }
        assert_eq!(Ink::parse("green"), None);
    }

    #[test]
    fn the_uniforms_carry_the_look() {
        let look = GlyphStyle::new(Ink::Amber).cell(6.0).backdrop(true);
        let w = uniform_words(&look, (800, 400), 2.0);
        let f = |i: usize| f32::from_bits(w[i]);
        assert_eq!((f(0), f(1), f(2), f(3)), (800.0, 400.0, 12.0, 0.0));
        assert_eq!((f(4), f(5), f(6)), (1.0, 0.69, 0.0));
        assert_eq!(f(11), 1.0, "the backdrop");
        assert_eq!(w[12], 0, "the blank glyph");
        assert_eq!(w[21], bits(&GLYPHS[9].1));
        assert_eq!(
            f32::from_bits(uniform_words(&GlyphStyle::new(Ink::Source), (8, 8), 1.0)[3]),
            2.0
        );
    }

    #[test]
    fn the_modes_cycle_and_parse_their_words() {
        assert_eq!(
            GlyphStyle::new(Ink::Amber).mode,
            GlyphMethod::Ramp,
            "the ramp unless asked"
        );
        let mut m = GlyphMethod::Ramp;
        for want in [
            GlyphMethod::Shape,
            GlyphMethod::Braille,
            GlyphMethod::Edges,
            GlyphMethod::HalfBlock,
            GlyphMethod::Octant,
            GlyphMethod::Flow,
            GlyphMethod::Ramp,
        ] {
            m = m.next();
            assert_eq!(m, want);
        }
        for mode in GlyphMethod::ALL {
            assert_eq!(GlyphMethod::parse(mode.id()), Some(mode));
        }
        assert_eq!(GlyphMethod::parse("dots"), None);
        // the shape mode keeps about 8 texels a cell; the others the ramp's divisor
        let shape = GlyphStyle::new(Ink::Phosphor).mode(GlyphMethod::Shape);
        assert_eq!(shape.cell(10.0).divisor(2.0), 2);
        assert_eq!(shape.cell(5.0).divisor(2.0), 1);
        assert_eq!(shape.cell(32.0).divisor(2.0), 4);
        assert_eq!(GlyphStyle::new(Ink::Phosphor).divisor(2.0), 4);
        assert_eq!(
            GlyphStyle::new(Ink::Phosphor)
                .mode(GlyphMethod::Braille)
                .divisor(2.0),
            4
        );
    }

    #[test]
    fn a_control_says_when_the_look_changed() {
        let control = GlyphControl::new(None);
        assert!(!control.set(None));
        assert!(control.set(Some(GlyphStyle::new(Ink::Phosphor))));
        assert!(!control.set(Some(GlyphStyle::new(Ink::Phosphor))));
        assert!(control.set(Some(GlyphStyle::new(Ink::Amber))));
        assert_eq!(control.look().map(|l| l.ink), Some(Ink::Amber));
        assert_eq!(control.counts(), GlyphCounts::default());
    }

    #[test]
    fn the_shader_parses() {
        let module =
            wgpu::naga::front::wgsl::parse_str(SHADER).map_err(|e| e.emit_to_string(SHADER));
        let module = module.expect("parses");
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("validates");
    }
}

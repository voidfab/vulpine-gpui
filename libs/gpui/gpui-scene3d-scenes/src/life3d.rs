//! The living lattice: a 3D cellular automaton stepped on the GPU a few generations a second and drawn as instanced
//! points on a dot-matrix board (the showcase's Living lattice tile). After the technique of cellular_automata_3d
//! (GPL-3.0): technique only, written fresh; no code and no rule table copied (Bays' two rules are the published ones;
//! Cumulus and Reef are this crate's own, [`Rule`]).
//!
//! - **Packed bits and a rule mask.** The cells are bits, 32 to a word ([`Lattice`]); a rule is two 27-bit masks (which
//!   neighbour counts keep a live cell, which light a dead one). One compute thread a cell counts its 26 neighbours on
//!   a torus and sets its bit in the next generation's word with `atomicOr`. [`Lattice::step`] is the CPU mirror the
//!   step is held to bit for bit.
//! - **A few generations a second, never a loop.** A seed starts an episode ([`Cadence`]): one step every
//!   [`STEP_S`], each asked for as a [`Wake::At`]. Each generation's words are copied to a read-back buffer and read a
//!   step later; a generation seen again within [`MAX_PERIOD`] (a still life, an empty lattice, a cycle) rests the
//!   lattice, and so does a spent episode: [`Wake::Idle`], 0 frames, until the next seed.
//! - **Instanced points through the dot matrix.** The board is the looks crate's [`DotMatrix`] (dark LEDs on their
//!   ground); every cell of this generation and the last is one instanced quad, turned with the lattice (a small turn
//!   each generation), seen in perspective and snapped to the board's LED under it, so a live cell lights a dot the
//!   board already draws: born cells brightest, dying ones faint, the far side dimmer, the nearest cell winning an LED.
//!   A soft halo around each lit LED is added under the cores. An [`LedRamp`] is one colour or a ramp of up to
//!   [`MAX_STOPS`] by height (a host hands in its spectrum).
//! - **Seeds** ([`Spore`]): a ball of hashed cells, dropped on the GPU (the same hash as the mirror's); a voice's
//!   onsets drop them ([`Life3d::voice`], [`OnsetTrack`]).
//! - **Under a face** ([`Life3d::draw_under`]): the lattice is drawn into its own picture only when a generation, a seed
//!   or the size changed, and put under what the target holds each frame (a host's face over it).
//! - **Reduce Motion** ([`Life3d::set_reduced`]): a seed is stepped [`STILL_STEPS`] generations inside one frame and
//!   the lattice is drawn once, still; no voice seeds.
//!
//! Library-shaped: numbers and colours in, a picture out; no window, protocol or vulpine type.

#[path = "life3d/cadence.rs"]
pub mod cadence;
#[path = "life3d/draw.rs"]
mod draw;
#[path = "life3d/lattice.rs"]
pub mod lattice;

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::Arc;

pub use cadence::{Cadence, OnsetTrack, Rest, EPISODE, MAX_PERIOD, STEP_S};
pub use lattice::{Lattice, Rule, Spore, MAX_SIDE};

use vulpine_gpui_looks::passes::dotmatrix::{self, Board, DotMatrix, Grid, Layout, Panel, Snap};
use vulpine_gpui_surface::profile::Profiled;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake};

/// The lattice's side by default (32,768 cells).
pub const SIDE: u32 = 32;
/// The most colours a ramp holds.
pub const MAX_STOPS: usize = 8;
/// The most seeds one frame drops.
pub const MAX_SEEDS: usize = 8;
/// Above this share of its cells alive the lattice fades out before it takes another seed (Cumulus keeps
/// every cloud, so seeds would otherwise fill it to one still block).
pub const CEILING: f32 = 0.35;
/// The steps a fade takes: each clears another hashed share of the live cells, the last clears the rest.
pub const FADE_STEPS: u32 = 6;
/// The most seeds waiting for a frame; older ones beyond it are dropped.
pub const MAX_PENDING: usize = 2 * MAX_SEEDS;
/// Generations a seed is stepped in one frame under Reduce Motion (the still shows what it grew into).
pub const STILL_STEPS: u32 = 24;
/// The eye's distance from the lattice's centre (the lattice spans -1..1).
const EYE: f32 = 4.6;
/// The lattice's turn before its first generation, radians.
const YAW0: f32 = 0.6;

const SHADER: &str = include_str!("life3d/life3d.wgsl");

/// The shader as compiled: vulpine-gpui-motion's integer hash (`pcg`) before life3d.wgsl.
fn shader() -> String {
    format!("{}\n{SHADER}", vulpine_gpui_motion::wgsl::NOISE)
}
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const DRAW_BYTES: u64 = 272;
const SEED_BYTES: u64 = 16 + 16 * 2 * MAX_SEEDS as u64;

/// The lattice's colours, linear light (0..1 at UI white).
#[derive(Clone, Debug, PartialEq)]
pub struct LedRamp {
    /// A lit cell's colour by its height, the top first (one colour, or up to [`MAX_STOPS`]).
    pub ramp: Vec<[f32; 3]>,
    /// A dark LED.
    pub unlit: [f32; 3],
    /// The board's ground.
    pub ground: [f32; 3],
}

impl LedRamp {
    /// Amber LEDs on a deep blue board (the dot matrix's own amber).
    pub fn amber() -> LedRamp {
        let a = dotmatrix::DotColors::amber();
        LedRamp {
            ramp: vec![a.lit],
            unlit: a.unlit,
            ground: dotmatrix::srgb(0x05070d),
        }
    }

    /// A spectrum's stops given as display (sRGB-encoded) values, made linear: [`LedRamp::spectrum`] for a palette written
    /// as a designer writes it (Opal's stops, say).
    pub fn spectrum_srgb(stops: &[[f32; 3]]) -> LedRamp {
        let linear = |c: f32| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let stops: Vec<[f32; 3]> = stops.iter().map(|c| c.map(linear)).collect();
        LedRamp::spectrum(&stops)
    }

    /// A spectrum's stops (linear light, the top first, at most [`MAX_STOPS`] kept) on a dark, faintly blue board.
    pub fn spectrum(stops: &[[f32; 3]]) -> LedRamp {
        LedRamp {
            ramp: stops.iter().copied().take(MAX_STOPS).collect(),
            unlit: dotmatrix::srgb(0x10121e),
            ground: dotmatrix::srgb(0x04050a),
        }
    }
}

/// How the lattice looks on its board.
#[derive(Clone, Debug, PartialEq)]
pub struct LedStyle {
    pub ink: LedRamp,
    /// From one LED to the next, points.
    pub pitch_pt: f32,
    /// A dot's width, a share of the pitch.
    pub dot: f32,
    /// The halo's strength, 0 to 1.
    pub glow: f32,
    /// A lit core's light, multiples of UI white.
    pub peak: f32,
    /// The lattice's tilt toward the eye, radians.
    pub tilt: f32,
    /// How far it turns each generation, radians.
    pub turn: f32,
    /// The share of the view's short side the lattice spans.
    pub fill: f32,
}

impl Default for LedStyle {
    fn default() -> LedStyle {
        LedStyle {
            ink: LedRamp::amber(),
            pitch_pt: 5.0,
            dot: 0.72,
            glow: 0.35,
            peak: 1.0,
            tilt: 0.42,
            turn: 0.03,
            fill: 1.0,
        }
    }
}

/// What a lattice is made with.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// Cells on an edge (a multiple of 4 up to [`MAX_SIDE`]).
    pub side: u32,
    pub rule: Rule,
    pub look: LedStyle,
    /// Seconds between generations.
    pub step_s: f64,
    /// The most generations a seed runs.
    pub episode: u32,
    /// The soup dropped on the first frame (its density), or none (an empty board until seeded).
    pub soup: Option<f32>,
    /// How far from the middle a press's or a voice's seeds land, a share of the half side ([`Spore::nth`]).
    pub spread: f32,
    /// A press's or a voice's seed's radius, a share of the side.
    pub seed_radius: f32,
    /// The share of the cells alive above which the lattice fades out ([`CEILING`]; 1 never fades by itself).
    pub ceiling: f32,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            side: SIDE,
            rule: Rule::CUMULUS,
            look: LedStyle::default(),
            step_s: STEP_S,
            episode: EPISODE,
            soup: Some(0.5),
            spread: 0.45,
            seed_radius: 0.2,
            ceiling: CEILING,
        }
    }
}

/// A read-back buffer's state: free, holding a generation's copy, or being mapped.
#[derive(Debug)]
enum Slot {
    Free,
    Copied(u64),
    Mapping(u64, Arc<AtomicU8>),
}

const MAP_PENDING: u8 = 0;
const MAP_OK: u8 = 1;
const MAP_FAILED: u8 = 2;

struct Readback {
    buffer: wgpu::Buffer,
    slot: Slot,
}

/// The lattice as a scene.
pub struct Life3d {
    config: Config,
    words: usize,
    cells: [wgpu::Buffer; 2],
    /// Which of `cells` holds this generation (the other holds the one before).
    now: usize,
    step: wgpu::ComputePipeline,
    step_bind: [wgpu::BindGroup; 2],
    seed: wgpu::ComputePipeline,
    seed_u: wgpu::Buffer,
    seed_bind: [wgpu::BindGroup; 2],
    /// The fade's pass, its block and its bindings (the cells it clears in).
    fade: wgpu::ComputePipeline,
    fade_u: wgpu::Buffer,
    fade_bind: [wgpu::BindGroup; 2],
    /// How open each live cell is, counted once a change (not at every corner of every quad).
    shade: wgpu::ComputePipeline,
    shade_bind: [wgpu::BindGroup; 2],
    core: wgpu::RenderPipeline,
    halo: wgpu::RenderPipeline,
    draw_u: wgpu::Buffer,
    draw_bind: [wgpu::BindGroup; 2],
    under: wgpu::RenderPipeline,
    board: DotMatrix,
    board_key: Option<(u32, u32, u32, LedStyle)>,
    grid: Option<(Grid, [u16; 2])>,
    depth: Option<((u32, u32), wgpu::TextureView)>,
    cache: Option<((u32, u32), wgpu::TextureView, wgpu::BindGroup)>,
    readbacks: Vec<Readback>,
    cadence: Cadence,
    onsets: OnsetTrack,
    pending: Vec<Spore>,
    seeds: u32,
    reduced: bool,
    /// A hidden host's lattice: no step, no seed, no timer until shown again.
    paused: bool,
    /// Fades begun so far (each fade's hash key).
    fades: u32,
    /// A fade asked for (begun on the next frame), and the one running: its key and the steps taken.
    fade_wanted: bool,
    fading: Option<(u32, u32)>,
    dirty: bool,
    population: Option<u32>,
    format: wgpu::TextureFormat,
    frames: u64,
}

fn u32_bytes(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn f32_bytes(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

impl Life3d {
    /// The lattice drawing into `format`, made with `config` (its soup, if any, dropped on the first frame).
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat, config: Config) -> Life3d {
        let device = &gpu.device;
        let side = if lattice::valid_side(config.side) {
            config.side
        } else {
            Lattice::new(config.side).side()
        };
        let config = Config { side, ..config };
        let words = lattice::words(side);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("life3d"),
            source: wgpu::ShaderSource::Wgsl(shader().into()),
        });
        let compute = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let step = compute("cs_step");
        let seed = compute("cs_seed");
        let fade = compute("cs_fade");
        let shade = compute("cs_shade");
        let cell = |label: &str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: (words * 4) as u64,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let cells = [cell("life3d cells a"), cell("life3d cells b")];
        let uniform = |label: &str, size: u64| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let step_u = uniform("life3d step", 16);
        let total = side * side * side;
        gpu.queue.write_buffer(
            &step_u,
            0,
            &u32_bytes(&[side, config.rule.survive, config.rule.birth, total]),
        );
        let seed_u = uniform("life3d seeds", SEED_BYTES);
        let fade_u = uniform("life3d fade", 16);
        let shades = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("life3d shade"),
            size: u64::from(total) * 4,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let draw_u = uniform("life3d draw", DRAW_BYTES);
        let bind = |pipeline_layout: wgpu::BindGroupLayout, entries: &[(u32, &wgpu::Buffer)]| {
            let entries: Vec<wgpu::BindGroupEntry<'_>> = entries
                .iter()
                .map(|(binding, buffer)| wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: buffer.as_entire_binding(),
                })
                .collect();
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("life3d"),
                layout: &pipeline_layout,
                entries: &entries,
            })
        };
        let step_bind = [0, 1].map(|k| {
            bind(
                step.get_bind_group_layout(0),
                &[(0, &step_u), (1, &cells[k]), (2, &cells[1 - k])],
            )
        });
        let seed_bind = [0, 1].map(|k| {
            bind(
                seed.get_bind_group_layout(0),
                &[(3, &seed_u), (4, &cells[k])],
            )
        });
        let fade_bind = [0, 1].map(|k| {
            bind(
                fade.get_bind_group_layout(0),
                &[(9, &fade_u), (10, &cells[k])],
            )
        });
        let shade_bind = [0, 1].map(|k| {
            bind(
                shade.get_bind_group_layout(0),
                &[(0, &step_u), (1, &cells[k]), (11, &shades)],
            )
        });
        let depth_state = |write: bool, compare: wgpu::CompareFunction| wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(write),
            depth_compare: Some(compare),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        };
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        // The core and the halo share one layout (the same three bindings), so one bind group serves both.
        let buffer = |binding: u32, ty: wgpu::BufferBindingType, visibility: wgpu::ShaderStages| {
            wgpu::BindGroupLayoutEntry {
                binding,
                visibility,
                ty: wgpu::BindingType::Buffer {
                    ty,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }
        };
        let storage = wgpu::BufferBindingType::Storage { read_only: true };
        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("life3d draw"),
            entries: &[
                buffer(
                    5,
                    wgpu::BufferBindingType::Uniform,
                    wgpu::ShaderStages::VERTEX_FRAGMENT,
                ),
                buffer(6, storage, wgpu::ShaderStages::VERTEX),
                buffer(7, storage, wgpu::ShaderStages::VERTEX),
                buffer(12, storage, wgpu::ShaderStages::VERTEX),
            ],
        });
        let draw_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("life3d draw"),
            bind_group_layouts: &[Some(&draw_layout)],
            immediate_size: 0,
        });
        let points = |label: &str,
                      vs: &str,
                      fs: &str,
                      blend: Option<wgpu::BlendState>,
                      depth: wgpu::DepthStencilState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&draw_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(depth),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let core = points(
            "life3d core",
            "vs_core",
            "fs_core",
            None,
            depth_state(true, wgpu::CompareFunction::Less),
        );
        let halo = points(
            "life3d halo",
            "vs_halo",
            "fs_halo",
            Some(wgpu::BlendState {
                color: add,
                alpha: add,
            }),
            depth_state(false, wgpu::CompareFunction::Always),
        );
        let draw_bind = [0, 1].map(|k| {
            bind(
                draw_layout.clone(),
                &[
                    (5, &draw_u),
                    (6, &cells[k]),
                    (7, &cells[1 - k]),
                    (12, &shades),
                ],
            )
        });
        let under_blend = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let under = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("life3d under"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_under"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: under_blend,
                        alpha: under_blend,
                    }),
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
        let readbacks = (0..2)
            .map(|_| Readback {
                buffer: device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("life3d read-back"),
                    size: (words * 4) as u64,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                slot: Slot::Free,
            })
            .collect();
        let pending = config
            .soup
            .map(|density| Spore::soup(side, density, 0x1ce_b00c))
            .into_iter()
            .collect();
        Life3d {
            cadence: Cadence::new(config.step_s, config.episode),
            config,
            words,
            cells,
            now: 0,
            step,
            step_bind,
            seed,
            seed_u,
            seed_bind,
            fade,
            fade_u,
            fade_bind,
            shade,
            shade_bind,
            core,
            halo,
            draw_u,
            draw_bind,
            under,
            board: DotMatrix::new(gpu, format),
            board_key: None,
            grid: None,
            depth: None,
            cache: None,
            readbacks,
            onsets: OnsetTrack::new(),
            pending,
            seeds: 0,
            reduced: false,
            paused: false,
            fades: 0,
            fade_wanted: false,
            fading: None,
            dirty: true,
            population: None,
            format,
            frames: 0,
        }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Drops `seed` on the next frame (at most [`MAX_SEEDS`] a frame; the rest wait for the frames after, and beyond
    /// [`MAX_PENDING`] the oldest are dropped).
    pub fn seed(&mut self, seed: Spore) {
        self.pending.push(seed);
        if self.pending.len() > MAX_PENDING {
            let over = self.pending.len() - MAX_PENDING;
            self.pending.drain(..over);
        }
    }

    /// Drops the lattice's next seed from its own sequence ([`Spore::nth`]): what a press or a voice drops.
    pub fn seed_next(&mut self) {
        let seed = Spore::nth(
            self.seeds,
            self.config.side,
            self.config.spread,
            self.config.seed_radius,
        );
        self.seeds = self.seeds.wrapping_add(1);
        self.seed(seed);
    }

    /// A voice's level at `now` (none is silence): an onset drops the next seed. Whether it did. Under Reduce Motion
    /// a voice drops nothing.
    pub fn voice(&mut self, now: f64, level: Option<f32>) -> bool {
        if self.paused {
            return false;
        }
        let onset = self.onsets.feed(now, level);
        if onset && !self.reduced {
            self.seed_next();
        }
        onset && !self.reduced
    }

    /// Reduce Motion on or off: on, the episode stops where it is and the next seed is drawn as a still.
    pub fn set_reduced(&mut self, reduced: bool) {
        if reduced && !self.reduced {
            self.cadence.stop();
            self.dirty = true;
        }
        self.reduced = reduced;
    }

    /// Paused (a hidden window) or not: paused, the lattice takes no step and no seed and asks for nothing; shown
    /// again, a step that fell due meanwhile is taken at once.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Fades the lattice out over [`FADE_STEPS`] steps (what it does by itself above [`CEILING`]).
    pub fn begin_fade(&mut self) {
        if self.fading.is_none() {
            self.fade_wanted = true;
        }
    }

    /// Whether a fade runs (or is asked for).
    pub fn fading(&self) -> bool {
        self.fade_wanted || self.fading.is_some()
    }

    /// Whether `population` is over the lattice's ceiling.
    fn over(&self, population: u32) -> bool {
        population as f32 > self.config.ceiling * self.config.side.pow(3) as f32
    }

    /// Fades begun so far; the next fade's key ([`Lattice::fade`]).
    pub fn fades(&self) -> u32 {
        self.fades
    }

    /// Seeds waiting for a frame.
    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// A new look from the next frame on.
    pub fn set_look(&mut self, look: LedStyle) {
        if look != self.config.look {
            self.config.look = look;
            self.dirty = true;
        }
    }

    /// Generations stepped so far.
    pub fn generation(&self) -> u64 {
        self.cadence.generation()
    }

    /// Why the lattice rests (none while it steps).
    pub fn rest(&self) -> Option<Rest> {
        self.cadence.rest()
    }

    /// Live cells in the last generation read back (none before the first).
    pub fn population(&self) -> Option<u32> {
        self.population
    }

    /// Frames drawn.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// The scene's answer: a seed waiting is a frame, a running episode its next step's time, else rest.
    pub fn wake(&self) -> Wake {
        if self.paused {
            return Wake::Idle;
        }
        if self.fade_wanted || (!self.pending.is_empty() && self.fading.is_none()) {
            return Wake::Frame;
        }
        if self.reduced {
            return Wake::Idle;
        }
        self.cadence.wake()
    }

    /// Reads finished read-backs into the cadence and maps the ones whose copy has been submitted since.
    fn harvest(&mut self, gpu: &Gpu) {
        let mut mapped = false;
        for r in &mut self.readbacks {
            if let Slot::Copied(generation) = r.slot {
                let flag = Arc::new(AtomicU8::new(MAP_PENDING));
                let done = flag.clone();
                r.buffer
                    .slice(..)
                    .map_async(wgpu::MapMode::Read, move |result| {
                        done.store(if result.is_ok() { MAP_OK } else { MAP_FAILED }, Relaxed);
                    });
                r.slot = Slot::Mapping(generation, flag);
                mapped = true;
            }
        }
        if mapped {
            let _ = gpu.device.poll(wgpu::PollType::Poll);
        }
        let fading = self.fading();
        let ceiling = self.config.ceiling * self.config.side.pow(3) as f32;
        for r in &mut self.readbacks {
            let Slot::Mapping(generation, flag) = &r.slot else {
                continue;
            };
            let generation = *generation;
            match flag.load(Relaxed) {
                MAP_PENDING => continue,
                MAP_OK => {
                    let words: Option<Vec<u32>> =
                        r.buffer.slice(..).get_mapped_range().ok().map(|data| {
                            data.as_chunks::<4>()
                                .0
                                .iter()
                                .map(|b| u32::from_le_bytes(*b))
                                .collect()
                        });
                    r.buffer.unmap();
                    if let Some(words) = words {
                        let population = words.iter().map(|w| w.count_ones()).sum();
                        self.population = Some(population);
                        // over the ceiling the lattice fades instead of resting; a fade's own generations are not
                        // watched for rest
                        match (fading, population as f32 > ceiling) {
                            (true, _) => {}
                            (false, true) => self.fade_wanted = true,
                            (false, false) => {
                                self.cadence.observe(generation, lattice::digest(&words));
                            }
                        }
                    }
                }
                _ => {}
            }
            r.slot = Slot::Free;
        }
    }

    /// One generation: the next words cleared, the step dispatched, the buffers swapped.
    fn step_once(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let next = 1 - self.now;
        encoder.clear_buffer(&self.cells[next], 0, None);
        {
            let mut pass = encoder.profiled_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("life3d step"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.step);
            pass.set_bind_group(0, &self.step_bind[self.now], &[]);
            pass.dispatch_workgroups(self.config.side.pow(3).div_ceil(64), 1, 1);
        }
        self.now = next;
    }

    /// The seeds waiting (up to [`MAX_SEEDS`]) dropped on this generation.
    fn drop_seeds(&mut self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder) -> bool {
        if self.pending.is_empty() || self.fading() {
            return false;
        }
        // a seed on a lattice over its ceiling waits for the fade
        if self.population.is_some_and(|p| self.over(p)) {
            self.fade_wanted = true;
            return false;
        }
        let take = self.pending.len().min(MAX_SEEDS);
        let seeds: Vec<Spore> = self.pending.drain(..take).collect();
        let side = self.config.side;
        let largest = seeds.iter().map(|s| s.edge()).max().unwrap_or(1);
        let mut block = vec![seeds.len() as u32, largest, side, 0];
        for s in &seeds {
            block.extend([s.at[0], s.at[1], s.at[2], s.radius]);
            block.extend([s.threshold(), lattice::pcg(s.key), s.edge(), 0]);
        }
        block.resize((SEED_BYTES / 4) as usize, 0);
        gpu.queue.write_buffer(&self.seed_u, 0, &u32_bytes(&block));
        {
            let mut pass = encoder.profiled_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("life3d seed"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.seed);
            pass.set_bind_group(0, &self.seed_bind[self.now], &[]);
            pass.dispatch_workgroups(largest.pow(3).div_ceil(64), 1, 1);
        }
        true
    }

    /// One step of the running fade: this generation copied to the other buffer, the fade's share cleared there, the
    /// buffers swapped (so the cells it cleared are drawn dying, a dissolve).
    fn fade_once(&mut self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, key: u32, k: u32) {
        let next = 1 - self.now;
        encoder.copy_buffer_to_buffer(
            &self.cells[self.now],
            0,
            &self.cells[next],
            0,
            (self.words * 4) as u64,
        );
        let side = self.config.side;
        let block = [
            side,
            side.pow(3),
            lattice::pcg(key),
            lattice::fade_threshold(k, FADE_STEPS),
        ];
        gpu.queue.write_buffer(&self.fade_u, 0, &u32_bytes(&block));
        {
            let mut pass = encoder.profiled_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("life3d fade"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.fade);
            pass.set_bind_group(0, &self.fade_bind[next], &[]);
            pass.dispatch_workgroups(side.pow(3).div_ceil(64), 1, 1);
        }
        self.now = next;
    }

    /// How open each live cell of this generation is, for the points.
    fn shade_once(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.profiled_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("life3d shade"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.shade);
        pass.set_bind_group(0, &self.shade_bind[self.now], &[]);
        pass.dispatch_workgroups(self.config.side.pow(3).div_ceil(64), 1, 1);
    }

    /// This frame's seeds and step (or fade step); whether the lattice changed.
    fn advance(&mut self, f: &mut Frame<'_>) -> bool {
        if self.paused {
            return false;
        }
        if !self.reduced {
            self.harvest(f.gpu);
        }
        if self.fade_wanted && self.fading.is_none() {
            self.fade_wanted = false;
            self.fading = Some((self.fades, 0));
            self.fades += 1;
            if self.cadence.wake() == Wake::Idle {
                self.cadence.seeded(f.now);
            }
        }
        let changed = self.advance_cells(f);
        if changed {
            self.shade_once(f.encoder);
        }
        changed
    }

    fn advance_cells(&mut self, f: &mut Frame<'_>) -> bool {
        let mut changed = false;
        if self.drop_seeds(f.gpu, f.encoder) {
            changed = true;
            if self.reduced {
                for _ in 0..STILL_STEPS {
                    self.step_once(f.encoder);
                }
                self.cadence.stop();
            } else {
                self.cadence.seeded(f.now);
            }
        }
        if !self.reduced
            && self.cadence.due(f.now)
            && let Some((key, k)) = self.fading
        {
            self.fade_once(f.gpu, f.encoder, key, k + 1);
            self.cadence.stepped(f.now);
            if k + 1 >= FADE_STEPS {
                self.fading = None;
                self.population = Some(0);
                self.cadence.stop();
            } else {
                self.fading = Some((key, k + 1));
            }
            return true;
        }
        if !self.reduced && self.cadence.due(f.now) {
            self.step_once(f.encoder);
            let generation = self.cadence.stepped(f.now);
            if let Some(r) = self
                .readbacks
                .iter_mut()
                .find(|r| matches!(r.slot, Slot::Free))
            {
                f.encoder.copy_buffer_to_buffer(
                    &self.cells[self.now],
                    0,
                    &r.buffer,
                    0,
                    (self.words * 4) as u64,
                );
                r.slot = Slot::Copied(generation);
            }
            changed = true;
        }
        changed
    }
}

impl Scene3d for Life3d {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        self.draw_into(frame)
    }

    /// A new device: everything made again; the cells start over from the config's soup.
    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        let reduced = self.reduced;
        *self = Life3d::new(gpu, format, self.config.clone());
        self.reduced = reduced;
        true
    }
}

#[cfg(test)]
#[path = "life3d_tests.rs"]
mod tests;

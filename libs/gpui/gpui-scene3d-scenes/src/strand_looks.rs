//! The strand looks: the Vulpi Mark drawn in strands that answer the voice's shape, two styles beside the signal
//! filaments ([super::filaments], whose voice, link and ladder they share).
//!
//! - **[Fiber::Carrier]**: the mark as a stack of signal traces across the whole stage, a ridgeline relief the voice
//!   pushes out and rides outward from the mouth as wave packets.
//! - **[Fiber::Pelt]**: the mark regrown as a short dense coat; each syllable is a ring of lifted, brighter fur
//!   travelling to the ear tips, and a loud word raises the hackles.
//! - **One frame is two passes**: the strands summed into a half-float picture (each stroke anti-aliased by its own
//!   coverage, no multisampling), then the hue-kept glow resolve ([vulpine_gpui_looks::glow]) onto the drawable. Nothing is
//!   kept between frames, so the picture at rest and the Reduce Motion still are the same frame.
//! - **The ladder** ([RUNGS], [tier]): full, medium and low by strand count, segments and the picture's scale, each
//!   under its GPU budget; on auto the frame's GPU time moves it and the low-power rule lowers or stops it.
//! - **At rest, nothing**: it draws for [GROW_S] when it opens, while the voice speaks and for [AFTER_S] after
//!   (the voice's signals released to zero by then), then answers [Wake::Idle].

use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, OnceLock};

use gpui::{ElementId, Window};

use super::filaments::STOPPED_RECHECK_S;
pub use super::filaments::{wish, LevelTrack, Link, Speech, Stats, RUNGS};
use vulpine_gpui_components::a11y::{Name, Node};
use vulpine_gpui_components::view3d::quality::{
    Choice, Governor, Power, Reading, Verdict, POWER_EVERY_S,
};
use vulpine_gpui_components::view3d::View3d;
use vulpine_gpui_looks::glow::GlowResolve;
use vulpine_gpui_surface::gpu_timer::GpuTimer;
use vulpine_gpui_surface::profile::Profiled;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Options, Scene3d, Surface3dError, Wake};

#[path = "strand_looks/ear.rs"]
pub mod ear;
#[path = "strand_looks/form.rs"]
pub mod form;

use ear::{Ear, HIST, ONSETS, STEP};

/// The entry, seconds.
pub const GROW_S: f64 = 0.9;
/// How long the strands keep moving after the voice stops, seconds: the last of the wave leaves the head and the
/// springs settle, the voice's signals released to zero over the last third.
pub const AFTER_S: f64 = 1.2;
/// How long the voice's share takes to come up from nothing, seconds (the voice starting, or returning mid-settle).
pub const RETURN_S: f64 = 0.10;
/// The richest rung's hairs.
pub const MAX_HAIRS: u32 = 16_000;
/// The glow's gain on the sums and its pale share (gpui-maps' 0.35).
pub const DEFAULT_GLOW: GlowResolve = GlowResolve::new(1.0, 0.35);

const SUMS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const U_FLOATS: usize = 12 + (ONSETS + HIST) * 4;

/// Which strands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fiber {
    Carrier,
    Pelt,
}

impl Fiber {
    pub const ALL: [Fiber; 2] = [Fiber::Carrier, Fiber::Pelt];

    pub fn word(self) -> &'static str {
        match self {
            Fiber::Carrier => "carrier",
            Fiber::Pelt => "pelt",
        }
    }

    pub fn parse(word: &str) -> Option<Fiber> {
        Fiber::ALL.into_iter().find(|s| s.word() == word)
    }
}

/// What a rung draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tier {
    /// Strands at most (traces, hairs).
    pub strands: u32,
    /// The carrier draws at most the picture's height in pixels over this many traces (a short view wants fewer).
    pub px_a_strand: f32,
    /// Segments a strand.
    pub segments: u32,
    /// The picture's side against the drawable's.
    pub scale: f32,
    /// The stroke width, length and light scales that keep a thinner rung as full.
    pub width: f32,
    pub length: f32,
    pub gain: f32,
}

/// The rung's tier for a style (rung 0 the richest).
pub fn tier(style: Fiber, rung: usize) -> Tier {
    let t = |strands, px_a_strand, segments, scale, width, length, gain| Tier {
        strands,
        px_a_strand,
        segments,
        scale,
        width,
        length,
        gain,
    };
    match (style, rung) {
        (Fiber::Carrier, 0) => t(46, 9.0, 160, 1.0, 1.0, 1.0, 1.15),
        (Fiber::Carrier, 1) => t(34, 11.0, 112, 1.0, 1.1, 1.0, 1.15),
        (Fiber::Carrier, _) => t(24, 6.0, 80, 0.5, 1.25, 1.0, 1.2),
        (Fiber::Pelt, 0) => t(MAX_HAIRS, 0.0, 5, 1.0, 1.0, 1.0, 0.46),
        (Fiber::Pelt, 1) => t(8_000, 0.0, 4, 1.0, 1.35, 1.1, 0.64),
        (Fiber::Pelt, _) => t(3_600, 0.0, 3, 0.5, 1.7, 1.2, 0.90),
    }
}

impl Tier {
    /// The strands drawn in a picture this many pixels tall.
    pub fn strands_at(&self, height: u32) -> u32 {
        if self.px_a_strand > 0.0 {
            self.strands
                .min((height as f32 / self.px_a_strand) as u32)
                .max(8)
        } else {
            self.strands
        }
    }

    /// The vertices of one strand's strip.
    pub fn verts(&self, style: Fiber) -> u32 {
        match style {
            // the fill's pairs, two repeats, the trace's pairs
            Fiber::Carrier => 4 * self.segments + 6,
            Fiber::Pelt => 2 * (self.segments + 1),
        }
    }
}

/// How the scene is built.
#[derive(Clone, Copy, Debug)]
pub struct StrandScene {
    pub style: Fiber,
    pub reduce_motion: bool,
    /// The colour the picture is laid over (premultiplied RGBA; transparent for a view over its card).
    pub ground: [f64; 4],
    /// The hue-kept glow resolve ([Link::set_glow] switches it off and on); None: the per-channel curve only.
    pub glow: Option<GlowResolve>,
}

impl StrandScene {
    pub fn new(style: Fiber) -> StrandScene {
        StrandScene {
            style,
            reduce_motion: false,
            ground: [0.0; 4],
            glow: Some(DEFAULT_GLOW),
        }
    }
}

struct Sums {
    size: (u32, u32),
    view: wgpu::TextureView,
    tone_bind: wgpu::BindGroup,
}

/// The scene ([Scene3d]).
pub struct Weave {
    link: Arc<Link>,
    look: StrandScene,
    strands: wgpu::RenderPipeline,
    strands_bind: wgpu::BindGroup,
    tone: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    sampler: wgpu::Sampler,
    sums: Option<Sums>,
    governor: Governor,
    timer: Option<GpuTimer>,
    ear: Ear,
    /// The ear's clock, seconds on the scene's.
    heard_to: Option<f64>,
    started: Option<f64>,
    /// The voice spoke at the last frame; when it last stopped.
    speaking: bool,
    hushed: Option<f64>,
    power_at: Option<f64>,
    moved: bool,
    /// The voice's share drawn at the last moving frame and that frame's time: the share falls with the release
    /// and rises again over [RETURN_S], so a voice that comes back during the settle eases in.
    share: f32,
    drawn_at: Option<f64>,
}

/// The mark's two textures' bytes, baked once a process.
fn fields() -> &'static [Vec<u8>; 2] {
    static FIELDS: OnceLock<[Vec<u8>; 2]> = OnceLock::new();
    FIELDS.get_or_init(form::textures)
}

fn roots() -> &'static [f32] {
    static ROOTS: OnceLock<Vec<f32>> = OnceLock::new();
    ROOTS.get_or_init(|| form::roots(MAX_HAIRS as usize))
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_ne_bytes()).collect()
}

const COMMON: &str = include_str!("strand_looks/common.wgsl");

/// A style's WGSL.
pub fn shader_for(style: Fiber) -> String {
    let body = match style {
        Fiber::Carrier => include_str!("strand_looks/carrier.wgsl"),
        Fiber::Pelt => include_str!("strand_looks/pelt.wgsl"),
    };
    format!("{COMMON}\n{body}")
}

/// The tone pass's WGSL.
pub fn tone_shader() -> String {
    format!(
        "{}\n{COMMON}\n{}",
        vulpine_gpui_looks::wgsl::GLOW_FN,
        include_str!("strand_looks/tone.wgsl")
    )
}

fn pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    (vs, fs): (&str, &str),
    format: wgpu::TextureFormat,
    blend: wgpu::BlendState,
    topology: wgpu::PrimitiveTopology,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fs),
        layout: None,
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vs),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fs),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    pairs: &[(u32, wgpu::BindingResource<'_>)],
) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry<'_>> = pairs
        .iter()
        .map(|(binding, resource)| wgpu::BindGroupEntry {
            binding: *binding,
            resource: resource.clone(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

fn field_texture(gpu: &Gpu, data: &[u8]) -> wgpu::TextureView {
    let side = form::SIDE as u32;
    let size = wgpu::Extent3d {
        width: side,
        height: side,
        depth_or_array_layers: 1,
    };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("strand field"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SUMS,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(side * 8),
            rows_per_image: Some(side),
        },
        size,
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// The voice's signals let go after it stops: whole for the first 0.55 of [AFTER_S], gone by 0.95 of it.
pub fn release(after_hush: f64) -> f32 {
    let t = ((after_hush / AFTER_S - 0.55) / 0.40).clamp(0.0, 1.0) as f32;
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// The share a frame dt seconds after one that drew share: down with the release at once, up toward wanted over
/// [RETURN_S] (the voice starting, or coming back while the strands settle: no jump).
pub fn eased(share: f32, wanted: f32, dt: f64) -> f32 {
    if wanted <= share {
        wanted
    } else {
        (share + (dt / RETURN_S) as f32).min(wanted)
    }
}

impl Weave {
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        link: Arc<Link>,
        look: StrandScene,
    ) -> Weave {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(look.style.word()),
            source: wgpu::ShaderSource::Wgsl(shader_for(look.style).into()),
        });
        let tone_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("strand tone"),
            source: wgpu::ShaderSource::Wgsl(tone_shader().into()),
        });
        // a stroke lays its light over what is behind by its coverage: a trace's fill hides, a hair only adds
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let strands = pipeline(
            device,
            &module,
            ("vs_main", "fs_main"),
            SUMS,
            wgpu::BlendState {
                color: over,
                alpha: over,
            },
            wgpu::PrimitiveTopology::TriangleStrip,
        );
        let tone = pipeline(
            device,
            &tone_module,
            ("vs_full", "fs_tone"),
            format,
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
            wgpu::PrimitiveTopology::TriangleList,
        );
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("strand uniforms"),
            size: (U_FLOATS * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("strands"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let u = uniforms.as_entire_binding();
        let strands_bind = match look.style {
            Fiber::Carrier => {
                let [f0, f1] = fields();
                let (f0, f1) = (field_texture(gpu, f0), field_texture(gpu, f1));
                bind(
                    device,
                    &strands,
                    &[
                        (0, u),
                        (1, wgpu::BindingResource::TextureView(&f0)),
                        (2, wgpu::BindingResource::TextureView(&f1)),
                        (3, wgpu::BindingResource::Sampler(&sampler)),
                    ],
                )
            }
            Fiber::Pelt => {
                let data = bytes(roots());
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("strand roots"),
                    size: data.len() as u64,
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                gpu.queue.write_buffer(&buffer, 0, &data);
                bind(device, &strands, &[(0, u), (1, buffer.as_entire_binding())])
            }
        };
        Weave {
            governor: Governor::new(&RUNGS, link.choice()),
            link,
            look,
            strands,
            strands_bind,
            tone,
            uniforms,
            sampler,
            sums: None,
            timer: GpuTimer::new(gpu),
            ear: Ear::default(),
            heard_to: None,
            started: None,
            speaking: false,
            hushed: None,
            power_at: None,
            moved: false,
            share: 0.0,
            drawn_at: None,
        }
    }

    /// Whether the device gave it GPU timestamps (without them auto holds its rung).
    pub fn measures(&self) -> bool {
        self.timer.is_some()
    }

    fn sums(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.sums.as_ref().is_some_and(|s| s.size == size) {
            return;
        }
        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("strand sums"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: SUMS,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let tone_bind = bind(
            device,
            &self.tone,
            &[
                (0, self.uniforms.as_entire_binding()),
                (1, wgpu::BindingResource::TextureView(&view)),
                (2, wgpu::BindingResource::Sampler(&self.sampler)),
            ],
        );
        self.sums = Some(Sums {
            size,
            view,
            tone_bind,
        });
    }

    /// The ear heard up to now (sixty steps a second; a gap, as after a rest, is not replayed).
    fn hear(&mut self, now: f64) {
        let mut at = match self.heard_to {
            Some(at) if now - at < 0.25 => at,
            _ => now - STEP,
        };
        while at + STEP <= now + 1e-9 {
            at += STEP;
            let heard = self.link.voice.heard(self.link.at(at));
            self.ear.step(heard.level);
        }
        self.heard_to = Some(at);
    }

    /// One frame: the strands summed, then toned onto the drawable over the ground. grow is the entry (1: grown),
    /// voice the ear's signals' share (0: the picture at rest, the still).
    fn encode(&mut self, f: &mut Frame<'_>, rung: usize, grow: f32, voice: f32, timed: bool) {
        let style = self.look.style;
        let tier = tier(style, rung);
        let side = |n: u32| ((n as f32 * tier.scale).round() as u32).max(1);
        let size = (side(f.size.0), side(f.size.1));
        let device = f.gpu.device.clone();
        self.sums(&device, size);
        let count = tier.strands_at(size.1);
        let glow = match (self.look.glow, self.link.glow()) {
            (Some(g), true) => g,
            (Some(g), false) => GlowResolve::per_channel(g.exposure),
            (None, _) => GlowResolve::per_channel(DEFAULT_GLOW.exposure),
        };
        let mut u = vec![
            size.0 as f32,
            size.1 as f32,
            (f.now % 3600.0) as f32,
            grow,
            count as f32,
            tier.segments as f32,
            size.1 as f32 / 600.0,
            glow.desaturate,
            tier.width,
            tier.length,
            tier.gain,
            glow.exposure,
        ];
        u.extend(self.ear.block(voice));
        f.gpu.queue.write_buffer(&self.uniforms, 0, &bytes(&u));
        let stamp = timed
            .then(|| self.timer.as_ref().and_then(|t| t.begin(2)))
            .flatten();
        let stamp = vulpine_gpui_surface::profile::unless_profiled(stamp);
        let Some(sums) = self.sums.as_ref() else {
            return;
        };
        let stamps = |pass: usize| -> Option<wgpu::RenderPassTimestampWrites<'_>> {
            stamp
                .zip(self.timer.as_ref())
                .map(|(s, t)| wgpu::RenderPassTimestampWrites {
                    query_set: t.query_set(),
                    beginning_of_pass_write_index: Some(s.begin(pass)),
                    end_of_pass_write_index: Some(s.end(pass)),
                })
        };
        {
            let mut pass = render_pass(
                f.encoder,
                "strands",
                &sums.view,
                wgpu::Color::TRANSPARENT,
                stamps(0),
            );
            pass.set_pipeline(&self.strands);
            pass.set_bind_group(0, &self.strands_bind, &[]);
            pass.draw(0..tier.verts(style), 0..count);
        }
        {
            let [r, g, b, a] = self.look.ground;
            let mut pass = render_pass(
                f.encoder,
                "strand tone",
                f.target,
                wgpu::Color { r, g, b, a },
                stamps(1),
            );
            pass.set_pipeline(&self.tone);
            pass.set_bind_group(0, &sums.tone_bind, &[]);
            pass.draw(0..3, 0..1);
        }
        if let (Some(stamp), Some(timer)) = (stamp, self.timer.as_mut()) {
            timer.finish(stamp, rung);
        }
    }

    fn rest(&mut self) -> Wake {
        self.heard_to = None;
        self.share = 0.0;
        self.drawn_at = None;
        self.ear = Ear::default();
        if !self.link.stats.at_rest.swap(true, Relaxed) {
            self.link.stats.rests.fetch_add(1, Relaxed);
        }
        Wake::Idle
    }

    /// The power read when a burst starts and once a second while it draws (never at rest).
    fn read_power(&mut self, now: f64) {
        if self
            .power_at
            .is_none_or(|at| now - at >= POWER_EVERY_S || !self.moved)
        {
            self.governor.set_power(self.link.power());
            self.power_at = Some(now);
        }
    }
}

fn render_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    clear: wgpu::Color,
    timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
) -> wgpu::RenderPass<'e> {
    encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(clear),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

impl Scene3d for Weave {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let now = f.now;
        let started = *self.started.get_or_insert(now);
        self.link.stats.frames.fetch_add(1, Relaxed);
        let choice = self.link.choice();
        if choice != self.governor.choice() {
            self.governor.set_choice(choice);
        }
        if let Some(timer) = self.timer.as_mut() {
            for (rung, ms) in timer.collect(&f.gpu.device, f.encoder) {
                self.governor.observe(rung, ms);
                self.link.readout.measured(ms);
            }
        }
        let heard = self.link.voice.heard(self.link.at(now));
        if heard.speaking {
            self.hushed = None;
        } else if self.speaking {
            self.hushed = Some(now);
        }
        self.speaking = heard.speaking;
        let after = self.hushed.map(|h| now - h).filter(|a| *a < AFTER_S);
        let voice = heard.speaking || after.is_some();
        let growing = now < started + GROW_S;
        self.read_power(now);
        let verdict = self.governor.verdict();
        self.link.readout.store(&self.governor, verdict);
        let rung = match verdict {
            Verdict::Run(rung) if !self.look.reduce_motion => rung,
            Verdict::Run(rung) => {
                // Reduce Motion: the still, then nothing
                self.encode(f, rung, 1.0, 0.0, false);
                self.link.stats.stills.fetch_add(1, Relaxed);
                return self.rest();
            }
            Verdict::Stopped(_) => {
                self.encode(f, RUNGS.len() - 1, 1.0, 0.0, false);
                self.link.stats.stills.fetch_add(1, Relaxed);
                let _ = self.rest();
                self.power_at = None;
                self.moved = false;
                // stopped: only a voice brings a look at the power again
                return if voice {
                    Wake::At(now + STOPPED_RECHECK_S)
                } else {
                    Wake::Idle
                };
            }
        };
        if !growing && !voice {
            // a frame at rest (a resize, the glow's switch): the picture at rest again
            self.encode(f, rung, 1.0, 0.0, false);
            self.moved = false;
            return self.rest();
        }
        self.link.stats.at_rest.store(false, Relaxed);
        self.link.stats.moving.fetch_add(1, Relaxed);
        self.moved = true;
        self.hear(now);
        let grow = ((now - started) / GROW_S).clamp(0.0, 1.0) as f32;
        let wanted = if heard.speaking {
            1.0
        } else {
            after.map_or(0.0, release)
        };
        let dt = self.drawn_at.map_or(STEP, |at| (now - at).clamp(0.0, 0.05));
        self.share = eased(self.share, wanted, dt);
        self.drawn_at = Some(now);
        self.encode(f, rung, grow, self.share, true);
        Wake::Frame
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        let fresh = Weave::new(gpu, format, self.link.clone(), self.look);
        let governor = self.governor.clone();
        *self = fresh;
        self.governor = governor;
        true
    }
}

/// The strands in a window: the surface and the link to its scene, as [super::filaments::FilamentsView] is.
pub struct StrandsView {
    surface: View3d,
    link: Arc<Link>,
    style: Fiber,
}

impl StrandsView {
    /// Opens the strands in window (main thread, inside GPUI's update), transparent, at most 60 frames a second, on
    /// a device with GPU timestamps when the adapter has them.
    pub fn open(
        window: &mut Window,
        choice: Choice,
        look: StrandScene,
    ) -> Result<StrandsView, Surface3dError> {
        let link = Arc::new(Link::new(choice));
        let scene_link = link.clone();
        let options = Options {
            max_fps: Some(60.0),
            name: format!("strands {}", look.style.word()),
            transparent: true,
            device: wish(),
            ..Options::default()
        };
        let surface = View3d::open_with_options(window, options, move |gpu, format| {
            Weave::new(gpu, format, scene_link, look)
        })?;
        Ok(StrandsView {
            surface,
            link,
            style: look.style,
        })
    }

    pub fn style(&self) -> Fiber {
        self.style
    }

    pub fn link(&self) -> &Arc<Link> {
        &self.link
    }

    /// The voice speaks from speech now; the strands wake.
    pub fn speak(&self, speech: Speech) {
        self.link.voice.speak(speech);
        self.surface.request_frame();
    }

    /// The voice stops now; the strands settle, then rest.
    pub fn hush(&self) {
        self.link.voice.hush();
        self.surface.request_frame();
    }

    pub fn set_choice(&self, choice: Choice) {
        self.link.set_choice(choice);
        self.surface.request_frame();
    }

    /// The glow switch (on by default); a frame tones the picture again, at rest too.
    pub fn set_glow(&self, on: bool) {
        self.link.set_glow(on);
        self.surface.request_frame();
    }

    pub fn set_power_override(&self, power: Option<Power>) {
        self.link.set_power_override(power);
    }

    pub fn readout(&self) -> Reading {
        self.link.readout.read()
    }

    pub fn stats(&self) -> &Stats {
        &self.link.stats
    }

    pub fn surface_stats(&self) -> vulpine_gpui_surface::Stats {
        self.surface.stats()
    }

    /// The element the picture follows (a labeled image node).
    pub fn element(&self, id: impl Into<ElementId>, name: impl Into<Name>) -> Node {
        self.surface.element(id, name)
    }

    /// The Metal device under the view, as an address.
    pub fn device_ptr(&self) -> usize {
        self.surface.gpu().device_id.ptr
    }

    /// Stops the scene and takes its surface out of the window.
    pub fn remove(self, window: &mut Window) {
        self.surface.remove(window);
    }
}

//! Signal filaments: the voice as matter (after the reference board's Marathon fibre
//! portraits). Particles advected by a curl-noise field and held to a fox head's silhouette (a 2D signed distance),
//! drawn as 1 px lines from where each was to where it is into a trail that fades a little every frame, toned in signal
//! blue, acid green and white. The voice's level flares the strands outward and speeds them up; silence lets them
//! settle and stop.
//!
//! - **The ladder first** ([`RUNGS`], [`TIERS`], [`vulpine_gpui_components::view3d::quality`]): three rungs (full, medium, low) by particle
//!   count and trail resolution, each with a GPU budget a frame; on `auto` the frame's GPU time (timestamp queries)
//!   moves the ladder, and the low-power rule (battery, Low Power Mode, the thermal state) lowers it or stops the scene.
//! - **The voice** ([`Voice`], [`Speech`]): a playback level recorded to a `vulpine.level.v1` fixture ([`LevelTrack`]: the
//!   Glyph player's own level formula, sixty samples a second) or, where no level reaches the window, the presence's
//!   speaking phase as a stand-in envelope ([`presence_level`]); nothing is ever heard or captured here.
//! - **At rest, nothing** (the kit's rule): it grows for [`GROW_S`] when it opens, moves while the voice speaks and for
//!   [`AFTER_S`] after, then answers [`Wake::Idle`]: the trail and the last picture stay; nothing is stepped or drawn.
//!   Stopped by the low-power rule it draws nothing either, and looks again every [`STOPPED_RECHECK_S`] while the voice
//!   speaks (never at rest). Under Reduce Motion it draws one still (the strands grown, [`STILL_STEPS`] steps in one
//!   frame) and never moves.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{ElementId, Window};

use vulpine_gpui_components::a11y::{Name, Node};
use vulpine_gpui_components::view3d::quality::{
    read_power, Choice, Governor, LadderState, Power, Rung, Verdict,
};
use vulpine_gpui_components::view3d::View3d;
use vulpine_gpui_surface::gpu_timer::{GpuTimer, Stamp};
use vulpine_gpui_surface::profile::Profiled;
use vulpine_gpui_surface::{wgpu, DeviceWish, Frame, Gpu, Options, Scene3d, Surface3dError, Wake};

// The look (its tone, the glow's defaults, the shader under it) and the level track, split out so this file keeps under
// its ceiling; every name is re-exported here as before.
mod levels;
mod look;
pub use levels::{presence_level, LevelTrack};
use look::shader;
pub use look::{shader_for, FilamentScene, DEFAULT_GLOW, GLOW_EXPOSURE};

/// The ladder, from the richest to the cheapest: GPU budgets in ms a frame.
pub const RUNGS: [Rung; 3] = [
    Rung::new("full", 2.0),
    Rung::new("medium", 1.0),
    Rung::new("low", 0.5),
];

/// What each rung draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleBudget {
    pub particles: u32,
    /// The trail texture's side against the drawable's (1: full resolution, 0.5: a quarter of the pixels).
    pub trail_scale: f32,
}

pub const TIERS: [ParticleBudget; 3] = [
    ParticleBudget {
        particles: 24_576,
        trail_scale: 1.0,
    },
    ParticleBudget {
        particles: 12_288,
        trail_scale: 0.5,
    },
    ParticleBudget {
        particles: 4_096,
        trail_scale: 0.5,
    },
];

/// The particle buffer's size (the richest rung's count); a cheaper rung steps and draws the first `particles`.
pub const MAX_PARTICLES: u32 = 24_576;
/// The growth when the view opens, seconds.
pub const GROW_S: f64 = 2.2;
/// How long the strands keep moving after the voice stops, seconds.
pub const AFTER_S: f64 = 1.6;
/// While the low-power rule has stopped it and the voice still speaks: how often it looks at the power again.
pub const STOPPED_RECHECK_S: f64 = 2.0;
/// The still's steps (Reduce Motion, or stopped before anything was drawn): about 1.6 s of growth in one frame.
pub const STILL_STEPS: usize = 48;
/// The schema of a level fixture's first line.
pub const LEVEL_SCHEMA: &str = "vulpine.level.v1";

const TRAIL: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const UNIFORM_FLOATS: usize = 8;
/// The trail's fade a 60 Hz step (the drawn frame's own is [`fade_for`] its time).
pub const FADE: f32 = 0.06;

/// The fade a frame `dt` seconds long lays over the trail: the trail keeps `(1 - FADE)` of itself every 1/60 s whatever
/// the display's rate, so a strand's tail is as long in seconds at 120 Hz as at 60 (after speedball's
/// `1-(1-FADE)^(dt*60)`; a fixed `FADE` a frame left the trail half as long at 120 Hz).
pub fn fade_for(dt: f32) -> f32 {
    if dt <= 0.0 {
        return 0.0;
    }
    1.0 - (1.0 - FADE).powf(dt * 60.0)
}

/// What the voice speaks from.
#[derive(Clone, Debug)]
pub enum Speech {
    /// A recorded level track; `looping` holds it for as long as the speech lasts (the presence still speaking),
    /// otherwise it ends with its track.
    Levels {
        levels: Arc<LevelTrack>,
        looping: bool,
    },
    /// The presence's stand-in envelope ([`presence_level`]) until [`Voice::hush`].
    Presence,
}

impl Speech {
    pub fn word(&self) -> &'static str {
        match self {
            Speech::Levels { .. } => "level",
            Speech::Presence => "presence",
        }
    }
}

/// The voice the scene follows, set from the window's thread.
#[derive(Debug, Default)]
pub struct Voice {
    inner: Mutex<VoiceState>,
}

#[derive(Debug, Default)]
struct VoiceState {
    speech: Option<(Speech, Instant)>,
    hushed: Option<Instant>,
}

/// The voice at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub level: f32,
    pub speaking: bool,
    /// Still moving after the voice stopped ([`AFTER_S`]).
    pub settling: bool,
}

impl Voice {
    pub fn speak(&self, speech: Speech) {
        self.speak_at(speech, Instant::now());
    }

    pub fn speak_at(&self, speech: Speech, at: Instant) {
        if let Ok(mut s) = self.inner.lock() {
            s.speech = Some((speech, at));
            s.hushed = None;
        }
    }

    /// The voice stops now (if it spoke): the strands settle for [`AFTER_S`], then rest.
    pub fn hush(&self) {
        self.hush_at(Instant::now());
    }

    pub fn hush_at(&self, at: Instant) {
        let Ok(mut s) = self.inner.lock() else {
            return;
        };
        if s.speech.take().is_some() {
            s.hushed = Some(at);
        }
    }

    /// What it speaks from now, or nothing.
    pub fn source(&self) -> Option<&'static str> {
        let s = self.inner.lock().ok()?;
        s.speech.as_ref().map(|(speech, _)| speech.word())
    }

    pub fn heard(&self, now: Instant) -> Heard {
        let Ok(mut s) = self.inner.lock() else {
            return Heard {
                level: 0.0,
                speaking: false,
                settling: false,
            };
        };
        let mut level = None;
        if let Some((speech, since)) = &s.speech {
            let t = now.saturating_duration_since(*since).as_secs_f64();
            match speech {
                Speech::Presence => level = Some(presence_level(t)),
                Speech::Levels { levels, looping } => {
                    let len = levels.seconds();
                    if *looping {
                        level = Some(levels.at(t % len));
                    } else if t < len {
                        level = Some(levels.at(t));
                    } else {
                        // the track ended: the voice stopped then
                        let end = *since + Duration::from_secs_f64(len);
                        s.speech = None;
                        s.hushed = Some(end);
                    }
                }
            }
        }
        let settling = level.is_none()
            && s.hushed
                .is_some_and(|h| now < h + Duration::from_secs_f64(AFTER_S));
        Heard {
            level: level.unwrap_or(0.0),
            speaking: level.is_some(),
            settling,
        }
    }
}

/// The scene's counters, from any thread.
#[derive(Debug, Default)]
pub struct Stats {
    /// Frames drawn (each presented).
    pub frames: AtomicU64,
    /// Frames that stepped the strands.
    pub moving: AtomicU64,
    /// Times it came to rest.
    pub rests: AtomicU64,
    pub at_rest: AtomicBool,
    /// Stills drawn (Reduce Motion, or stopped with nothing drawn yet).
    pub stills: AtomicU64,
}

/// The window's half and the scene's, shared.
#[derive(Debug)]
pub struct Link {
    pub voice: Voice,
    pub readout: LadderState,
    pub stats: Stats,
    /// The person's choice: 255 auto, else the rung.
    choice: AtomicU8,
    /// The power the rule reads instead of the machine's (a test, the receipt's `--power`).
    power: Mutex<Option<Power>>,
    /// The wall-clock instant of the scene's clock zero, set at its first draw: the voice is heard at the frame's
    /// time on it, so an off-screen run on a scripted clock hears the same voice every time.
    epoch: Mutex<Option<Instant>>,
    /// The tone is the look's glow resolve (on), else the per-channel curve; the person's switch.
    glow: AtomicBool,
}

const AUTO: u8 = 255;

impl Link {
    pub fn new(choice: Choice) -> Link {
        let link = Link {
            voice: Voice::default(),
            readout: LadderState::default(),
            stats: Stats::default(),
            choice: AtomicU8::new(AUTO),
            power: Mutex::new(None),
            epoch: Mutex::new(None),
            glow: AtomicBool::new(true),
        };
        link.set_choice(choice);
        link
    }

    pub fn choice(&self) -> Choice {
        match self.choice.load(Relaxed) {
            AUTO => Choice::Auto,
            n => Choice::Fixed(usize::from(n)),
        }
    }

    /// Whether the tone is the look's glow resolve (on by default) or the per-channel curve.
    pub fn glow(&self) -> bool {
        self.glow.load(Relaxed)
    }

    pub fn set_glow(&self, on: bool) {
        self.glow.store(on, Relaxed);
    }

    pub fn set_choice(&self, choice: Choice) {
        let raw = match choice {
            Choice::Auto => AUTO,
            Choice::Fixed(n) => n.min(RUNGS.len() - 1) as u8,
        };
        self.choice.store(raw, Relaxed);
    }

    /// The power the rule reads: the override, else the machine's.
    pub fn power(&self) -> Power {
        self.power
            .lock()
            .ok()
            .and_then(|p| *p)
            .unwrap_or_else(read_power)
    }

    pub fn set_power_override(&self, power: Option<Power>) {
        if let Ok(mut p) = self.power.lock() {
            *p = power;
        }
    }

    /// Start a track at this frame's scene time. Bind the same epoch the renderer uses
    /// even if shader compilation separates the first cue from the first draw.
    pub fn speak_on_frame(&self, speech: Speech, now: f64) {
        self.voice.speak_at(speech, self.at(now));
    }

    /// The instant of the scene's clock zero after its first draw or scripted cue.
    pub fn epoch(&self) -> Option<Instant> {
        self.epoch.lock().ok().and_then(|e| *e)
    }

    /// The wall-clock instant of the scene's `now` (the epoch set on the first call).
    pub(super) fn at(&self, now: f64) -> Instant {
        let since = Duration::from_secs_f64(now.max(0.0));
        let Ok(mut epoch) = self.epoch.lock() else {
            return Instant::now();
        };
        let zero = *epoch.get_or_insert_with(|| {
            let wall = Instant::now();
            wall.checked_sub(since).unwrap_or(wall)
        });
        zero + since
    }
}

struct Step {
    uniforms: wgpu::Buffer,
    step_bind: wgpu::BindGroup,
    lines_bind: wgpu::BindGroup,
    fade_bind: wgpu::BindGroup,
}

struct Trail {
    size: (u32, u32),
    view: wgpu::TextureView,
    tone_bind: wgpu::BindGroup,
    tone_cut_bind: Option<wgpu::BindGroup>,
    cleared: bool,
}

/// The scene ([`Scene3d`]).
pub struct Filaments {
    link: Arc<Link>,
    look: FilamentScene,
    step: wgpu::ComputePipeline,
    lines: wgpu::RenderPipeline,
    fade: wgpu::RenderPipeline,
    tone: wgpu::RenderPipeline,
    tone_cut: Option<wgpu::RenderPipeline>,
    particles: wgpu::Buffer,
    steps: Vec<Step>,
    sampler: wgpu::Sampler,
    trail: Option<Trail>,
    governor: Governor,
    timer: Option<GpuTimer>,
    started: Option<f64>,
    last: Option<f64>,
    power_at: Option<f64>,
    /// Something was stepped since the view opened (a still or a moving frame).
    drawn: bool,
}

/// The device wish a filaments view opens with: GPU timestamps for the ladder.
pub fn wish() -> DeviceWish {
    DeviceWish {
        features: wgpu::Features::TIMESTAMP_QUERY,
        ..DeviceWish::default()
    }
}

impl Filaments {
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        link: Arc<Link>,
        look: FilamentScene,
    ) -> Filaments {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("filaments"),
            source: wgpu::ShaderSource::Wgsl(shader_for(&look).into()),
        });
        let step = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("filaments step"),
            layout: None,
            module: &module,
            entry_point: Some("cs_step"),
            compilation_options: Default::default(),
            cache: None,
        });
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        let lines = pipeline(
            device,
            &module,
            ("vs_line", "fs_line"),
            TRAIL,
            Some(additive),
            wgpu::PrimitiveTopology::LineList,
        );
        // dst * (1 - a): the trail fades by the fragment's alpha
        let fade_component = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let fade_blend = wgpu::BlendState {
            color: fade_component,
            alpha: fade_component,
        };
        let full = wgpu::PrimitiveTopology::TriangleList;
        let fade = pipeline(
            device,
            &module,
            ("vs_full", "fs_fade"),
            TRAIL,
            Some(fade_blend),
            full,
        );
        let tone = pipeline(
            device,
            &module,
            ("vs_full", "fs_tone"),
            format,
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            full,
        );
        // With a glow, the per-channel curve's tone beside it, for the person's switch (`Link::set_glow`)
        let tone_cut = (look.glow.is_some() && look.light.is_none()).then(|| {
            let cut = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("filaments cut"),
                source: wgpu::ShaderSource::Wgsl(shader().into()),
            });
            pipeline(
                device,
                &cut,
                ("vs_full", "fs_tone"),
                format,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                full,
            )
        });
        let particles = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("filament particles"),
            size: u64::from(MAX_PARTICLES) * 32,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("filament trail"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let mut scene = Filaments {
            governor: Governor::new(&RUNGS, link.choice()),
            link,
            look,
            step,
            lines,
            fade,
            tone,
            tone_cut,
            particles,
            steps: Vec::new(),
            sampler,
            trail: None,
            timer: GpuTimer::new(gpu),
            started: None,
            last: None,
            power_at: None,
            drawn: false,
        };
        scene.ensure_steps(device, 1);
        scene
    }

    /// Whether the device gave it GPU timestamps (without them `auto` holds its rung).
    pub fn measures(&self) -> bool {
        self.timer.is_some()
    }

    /// Frames read back without a time, by the span that wrote none (the compute pass; the trail to the tone).
    pub fn unreadable(&self) -> [u64; vulpine_gpui_surface::gpu_timer::PASSES] {
        self.timer.as_ref().map_or([0; 3], |t| t.unreadable)
    }

    fn ensure_steps(&mut self, device: &wgpu::Device, n: usize) {
        while self.steps.len() < n {
            let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("filament uniforms"),
                size: (UNIFORM_FLOATS * 4) as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let u = uniforms.as_entire_binding();
            let p = self.particles.as_entire_binding();
            let step_bind = bind(device, &self.step, 0, &[(0, u.clone()), (1, p.clone())]);
            let lines_bind = bind_render(device, &self.lines, &[(0, u.clone()), (2, p)]);
            let fade_bind = bind_render(device, &self.fade, &[(0, u)]);
            self.steps.push(Step {
                uniforms,
                step_bind,
                lines_bind,
                fade_bind,
            });
        }
    }

    fn trail(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        if self.trail.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("filament trail"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TRAIL,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let tone_bind = bind_render(
            device,
            &self.tone,
            &[
                (3, wgpu::BindingResource::TextureView(&view)),
                (4, wgpu::BindingResource::Sampler(&self.sampler)),
            ],
        );
        let tone_cut_bind = self.tone_cut.as_ref().map(|cut| {
            bind_render(
                device,
                cut,
                &[
                    (3, wgpu::BindingResource::TextureView(&view)),
                    (4, wgpu::BindingResource::Sampler(&self.sampler)),
                ],
            )
        });
        self.trail = Some(Trail {
            size,
            view,
            tone_bind,
            tone_cut_bind,
            cleared: false,
        });
    }

    /// The power read when a burst starts and once a second while it draws (never at rest).
    fn read_power(&mut self, now: f64) {
        let due = match (self.last, self.power_at) {
            (None, _) | (_, None) => true,
            (Some(_), Some(at)) => {
                now - at >= vulpine_gpui_components::view3d::quality::POWER_EVERY_S
            }
        };
        if due {
            self.governor.set_power(self.link.power());
            self.power_at = Some(now);
        }
    }

    fn uniforms(
        tier: ParticleBudget,
        trail: (u32, u32),
        time: f32,
        level: f32,
        dt: f32,
        fade: f32,
    ) -> [f32; 8] {
        let gain = (MAX_PARTICLES as f32 / tier.particles as f32).sqrt() * tier.trail_scale.sqrt();
        [
            trail.0 as f32,
            trail.1 as f32,
            time,
            level,
            dt,
            fade,
            tier.particles as f32,
            gain,
        ]
    }

    /// One step of the strands into the trail: the compute pass, the fade, the lines.
    fn encode_step(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        at: usize,
        tier: ParticleBudget,
        stamp: Option<Stamp>,
    ) {
        let Some(trail) = self.trail.as_ref() else {
            return;
        };
        let step = &self.steps[at];
        {
            let writes =
                stamp
                    .zip(self.timer.as_ref())
                    .map(|(s, t)| wgpu::ComputePassTimestampWrites {
                        query_set: t.query_set(),
                        beginning_of_pass_write_index: Some(s.begin(0)),
                        end_of_pass_write_index: Some(s.end(0)),
                    });
            let mut pass = encoder.profiled_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("filaments"),
                timestamp_writes: writes,
            });
            pass.set_pipeline(&self.step);
            pass.set_bind_group(0, &step.step_bind, &[]);
            pass.dispatch_workgroups(tier.particles.div_ceil(64), 1, 1);
        }
        let clear = (!trail.cleared).then_some(wgpu::Color::TRANSPARENT);
        let writes = stamp
            .zip(self.timer.as_ref())
            .map(|(s, t)| wgpu::RenderPassTimestampWrites {
                query_set: t.query_set(),
                beginning_of_pass_write_index: Some(s.begin(1)),
                end_of_pass_write_index: None,
            });
        let mut pass = render_pass(encoder, "filament trail", &trail.view, clear, writes);
        pass.set_pipeline(&self.fade);
        pass.set_bind_group(0, &step.fade_bind, &[]);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&self.lines);
        pass.set_bind_group(0, &step.lines_bind, &[]);
        pass.draw(0..tier.particles * 2, 0..1);
    }

    /// The trail toned into the drawable over the ground (every frame drawn, moving or not).
    fn encode_tone(&self, f: &mut Frame<'_>, stamp: Option<Stamp>) {
        let Some(trail) = self.trail.as_ref() else {
            return;
        };
        let [r, g, b, a] = self.look.ground;
        let writes = stamp
            .zip(self.timer.as_ref())
            .map(|(s, t)| wgpu::RenderPassTimestampWrites {
                query_set: t.query_set(),
                beginning_of_pass_write_index: None,
                end_of_pass_write_index: Some(s.end(1)),
            });
        let mut pass = render_pass(
            f.encoder,
            "filament tone",
            f.target,
            Some(wgpu::Color { r, g, b, a }),
            writes,
        );
        match (&self.tone_cut, &trail.tone_cut_bind) {
            (Some(cut), Some(bind)) if !self.link.glow() => {
                pass.set_pipeline(cut);
                pass.set_bind_group(0, bind, &[]);
            }
            _ => {
                pass.set_pipeline(&self.tone);
                pass.set_bind_group(0, &trail.tone_bind, &[]);
            }
        }
        pass.draw(0..3, 0..1);
    }

    /// The still: [`STILL_STEPS`] steps at the cheapest-cost-free rung in one frame, no flare.
    fn draw_still(&mut self, f: &mut Frame<'_>, rung: usize) {
        let device = f.gpu.device.clone();
        self.ensure_steps(&device, STILL_STEPS);
        let tier = TIERS[rung];
        let trail = scaled(f.size, tier.trail_scale);
        self.trail(&device, trail);
        for k in 0..STILL_STEPS {
            // the still is a composition, not a clock: `FADE` a step, as its baselines were drawn
            let u = Self::uniforms(tier, trail, k as f32 / 30.0, 0.0, 1.0 / 30.0, FADE);
            f.gpu
                .queue
                .write_buffer(&self.steps[k].uniforms, 0, &bytes(&u));
            self.encode_step(f.encoder, k, tier, None);
            if let Some(t) = self.trail.as_mut() {
                t.cleared = true;
            }
        }
        self.encode_tone(f, None);
        self.drawn = true;
        self.link.stats.stills.fetch_add(1, Relaxed);
    }

    fn rest(&mut self) -> Wake {
        self.last = None;
        if !self.link.stats.at_rest.swap(true, Relaxed) {
            self.link.stats.rests.fetch_add(1, Relaxed);
        }
        Wake::Idle
    }
}

impl Scene3d for Filaments {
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
        let voice = heard.speaking || heard.settling;
        let busy = now < started + GROW_S || voice;
        self.read_power(now);
        let verdict = self.governor.verdict();
        self.link.readout.store(&self.governor, verdict);
        let rung = match verdict {
            Verdict::Run(rung) if !self.look.reduce_motion => rung,
            Verdict::Run(rung) => {
                // Reduce Motion: one still, then nothing
                if !self.drawn {
                    self.draw_still(f, rung);
                } else {
                    self.encode_tone(f, None);
                }
                return self.rest();
            }
            Verdict::Stopped(_) => {
                if !self.drawn {
                    self.draw_still(f, RUNGS.len() - 1);
                } else {
                    self.encode_tone(f, None);
                }
                let _ = self.rest();
                self.power_at = None;
                // stopped, the growth is skipped: only a voice brings a look at the power again
                return if voice {
                    Wake::At(now + STOPPED_RECHECK_S)
                } else {
                    Wake::Idle
                };
            }
        };
        let tier = TIERS[rung];
        let device = f.gpu.device.clone();
        let trail = scaled(f.size, tier.trail_scale);
        self.trail(&device, trail);
        let dt = self.last.map_or(1.0 / 60.0, |l| (now - l).clamp(0.0, 0.05));
        let u = Self::uniforms(
            tier,
            trail,
            now as f32,
            heard.level,
            dt as f32,
            fade_for(dt as f32),
        );
        f.gpu
            .queue
            .write_buffer(&self.steps[0].uniforms, 0, &bytes(&u));
        if !busy {
            // a frame at rest (a resize): the last picture again
            self.encode_tone(f, None);
            return self.rest();
        }
        self.link.stats.at_rest.store(false, Relaxed);
        self.link.stats.moving.fetch_add(1, Relaxed);
        self.last = Some(now);
        // two spans: the compute pass, and the trail pass's start to the tone pass's end (the gap between them counted)
        let stamp = vulpine_gpui_surface::profile::unless_profiled(
            self.timer.as_ref().and_then(|t| t.begin(2)),
        );
        self.encode_step(f.encoder, 0, tier, stamp);
        if let Some(t) = self.trail.as_mut() {
            t.cleared = true;
        }
        self.encode_tone(f, stamp);
        if let (Some(stamp), Some(timer)) = (stamp, self.timer.as_mut()) {
            timer.finish(stamp, rung);
        }
        self.drawn = true;
        Wake::Frame
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        let fresh = Filaments::new(gpu, format, self.link.clone(), self.look);
        let governor = self.governor.clone();
        *self = fresh;
        self.governor = governor;
        true
    }
}

/// The filaments in a window: the surface and the link to its scene. The window's thread speaks through
/// [`FilamentsView::voice`], picks a rung with [`FilamentsView::set_choice`] and reads [`FilamentsView::readout`].
pub struct FilamentsView {
    surface: View3d,
    link: Arc<Link>,
}

impl FilamentsView {
    /// Opens the filaments in `window` (main thread, inside GPUI's update), transparent, at most 60 frames a second,
    /// on a device with GPU timestamps when the adapter has them.
    pub fn open(
        window: &mut Window,
        choice: Choice,
        look: FilamentScene,
    ) -> Result<FilamentsView, Surface3dError> {
        let link = Arc::new(Link::new(choice));
        let scene_link = link.clone();
        let options = Options {
            max_fps: Some(60.0),
            name: "filaments".into(),
            transparent: true,
            device: wish(),
            ..Options::default()
        };
        let surface = View3d::open_with_options(window, options, move |gpu, format| {
            Filaments::new(gpu, format, scene_link, look)
        })?;
        Ok(FilamentsView { surface, link })
    }

    pub fn link(&self) -> &Arc<Link> {
        &self.link
    }

    /// The voice speaks from `speech` now; the strands wake.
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

    /// The glow switch (on by default); a frame tones the held trail again, at rest too.
    pub fn set_glow(&self, on: bool) {
        self.link.set_glow(on);
        self.surface.request_frame();
    }

    pub fn set_power_override(&self, power: Option<Power>) {
        self.link.set_power_override(power);
    }

    pub fn readout(&self) -> vulpine_gpui_components::view3d::quality::Reading {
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

    pub fn alignment(&self) -> Option<vulpine_gpui_surface::Alignment> {
        self.surface.alignment()
    }

    /// The Metal device under the view, as an address (the receipt reads its `currentAllocatedSize`).
    pub fn device_ptr(&self) -> usize {
        self.surface.gpu().device_id.ptr
    }

    /// Stops the scene and takes its surface out of the window.
    pub fn remove(self, window: &mut Window) {
        self.surface.remove(window);
    }
}

fn scaled(size: (u32, u32), scale: f32) -> (u32, u32) {
    let side = |n: u32| ((n as f32 * scale).round() as u32).max(1);
    (side(size.0), side(size.1))
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_ne_bytes()).collect()
}

fn pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    (vs, fs): (&str, &str),
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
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
                blend,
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

fn entries<'a>(pairs: &[(u32, wgpu::BindingResource<'a>)]) -> Vec<wgpu::BindGroupEntry<'a>> {
    pairs
        .iter()
        .map(|(binding, resource)| wgpu::BindGroupEntry {
            binding: *binding,
            resource: resource.clone(),
        })
        .collect()
}

fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::ComputePipeline,
    group: u32,
    pairs: &[(u32, wgpu::BindingResource<'_>)],
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(group),
        entries: &entries(pairs),
    })
}

fn bind_render(
    device: &wgpu::Device,
    pipeline: &wgpu::RenderPipeline,
    pairs: &[(u32, wgpu::BindingResource<'_>)],
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries(pairs),
    })
}

fn render_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    clear: Option<wgpu::Color>,
    timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
) -> wgpu::RenderPass<'e> {
    encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

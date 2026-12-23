//! The Iris's face: the Glyph's `OrbIris.tsx` drive ported onto vulpine-gpui-motion, plus the native face's
//! micro-animations. It is the third half of [`super::OrbFace`] beside the classic disc's drive and the registry's
//! driver; a host never steps it directly. Every param of the registry's `iris` style is pinned each frame.
//!
//! The page's drive: a pose per phase (`irisPose`: the opening, the core's glow, the halo, which level feeds them and by
//! how much, the blade ring's turn, the thinking breath, the mic-off grey), eased in two stages so a phase change is an
//! S-curve (here two critically damped springs in series), the live level on top.
//!
//! The micro-animations ([`MOVES`]) are bound to the voice state: each starts on a change of phase (or on the speaking
//! level), lasts 120 to 400 ms a segment on a named easing, and ends; nothing but the ember ([`ember`], the fire behind
//! the blades, alive while a session is live) loops without a signal driving it, the face at idle rests (0 frames), and
//! under Reduce Motion every one lands at once (the face is then a pure function of its inputs, like every style's).

use vulpine_gpui_motion::Easing;

use super::classic::{approach, level as level_of, Level, Sprung};
use super::{muted, FaceInputs, Phase};
use crate::{hex_rgb, OrbState, Uniforms, IRIS};

/// The thinking reticle as a target lock: the Reticulating splines' gliding head, its laps and its tail.
#[path = "iris_reticle.rs"]
pub mod reticle;

/// The fire behind the blades: it burns while a session is live and is banked at rest.
#[path = "iris_ember.rs"]
pub mod ember;

/// `easeOutCubic` (easings.net), as CSS: fast, then settling.
pub const EASE_OUT_CUBIC: Easing = Easing::CubicBezier(0.33, 1.0, 0.68, 1.0);
/// `easeInOutSine`: a breath's curve.
pub const EASE_IN_OUT_SINE: Easing = Easing::CubicBezier(0.37, 0.0, 0.63, 1.0);
/// `easeInOutCubic`: a deliberate change (the mic-off fade).
pub const EASE_IN_OUT_CUBIC: Easing = Easing::CubicBezier(0.65, 0.0, 0.35, 1.0);
/// `easeOutBack`: past the mark and back, a snap (the reticle's lock).
pub const EASE_OUT_BACK: Easing = Easing::CubicBezier(0.34, 1.56, 0.64, 1.0);

/// The micro-animations' table ([`Move`], [`MOVES`]).
#[path = "iris_moves.rs"]
mod moves;
pub use moves::{Move, MOVES};

/// The pose for a phase (`irisPose`), with the native face's glance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub open: f64,
    pub open_gain: f64,
    pub glow: f64,
    pub glow_gain: f64,
    pub halo: f64,
    pub halo_gain: f64,
    pub(crate) level: Level,
    pub spin: f64,
    pub breathe: bool,
    pub grey: f64,
    /// The resting glance, face units (y down): the centre in every phase (thinking wanders, [`wander`]).
    pub gaze: [f64; 2],
    /// The reticle: searching (thinking), tightening on the speaker (listening), locked (speaking).
    pub search: bool,
    pub tighten: bool,
    pub lock: bool,
}

fn base(open: f64, glow: f64) -> Pose {
    Pose {
        open,
        open_gain: 0.0,
        glow,
        glow_gain: 0.0,
        halo: 0.0,
        halo_gain: 0.0,
        level: Level::None,
        spin: 0.0,
        breathe: false,
        grey: 0.0,
        gaze: [0.0, 0.0],
        search: false,
        tighten: false,
        lock: false,
    }
}

/// `irisPose(session, audioEnabled, reducedMotion)`.
pub fn pose(phase: Phase, audio_enabled: bool, reduced_motion: bool) -> Pose {
    if !audio_enabled {
        return Pose {
            grey: 1.0,
            ..base(0.24, 0.16)
        };
    }
    let still = |p: Pose| {
        if reduced_motion {
            Pose {
                open_gain: 0.0,
                glow_gain: 0.0,
                halo_gain: 0.0,
                level: Level::None,
                spin: 0.0,
                breathe: false,
                search: false,
                tighten: false,
                ..p
            }
        } else {
            p
        }
    };
    match phase {
        Phase::Listening => still(Pose {
            open_gain: 0.32,
            glow_gain: 0.5,
            halo: 0.12,
            halo_gain: 0.7,
            level: Level::Mic,
            tighten: true,
            ..base(0.56, 0.6)
        }),
        Phase::Armed => still(Pose {
            open_gain: 0.3,
            glow_gain: 0.45,
            halo: 0.3,
            halo_gain: 0.6,
            level: Level::Mic,
            tighten: true,
            ..base(0.64, 0.74)
        }),
        Phase::Thinking => still(Pose {
            halo: 0.12,
            spin: 0.55,
            // No whole-surface pulse (the page's thinking breath); the reticle searches instead.
            search: true,
            // The page's 0.09 hides the core's fibres, and the reticle searches along them. 0.32, not the 0.2: at the
            // Glyph's size the target lock needs the room to read; still the narrowest pose, so thinking reads as
            // focus.
            ..base(0.32, 0.85)
        }),
        Phase::Speaking => still(Pose {
            open_gain: 0.2,
            glow_gain: 0.55,
            halo: 0.28,
            halo_gain: 0.7,
            level: Level::Voice,
            lock: true,
            ..base(0.8, 0.85)
        }),
        Phase::Idle => base(0.5, 0.55),
    }
}

/// The thinking wander's fixations, face units (y down): far enough apart to read as looking around (6 to 8 units of
/// the 148-unit face; the first render's 3 units read as merely off-centre at the Glyph's size).
const FIXATIONS: [[f64; 2]; 6] = [
    [-7.0, -5.0],
    [6.5, -4.5],
    [1.8, 6.0],
    [-6.0, 3.2],
    [6.8, 3.6],
    [-1.4, -6.8],
];
/// A saccade's length and a fixation's hold, seconds.
const SACCADE_S: f64 = 0.12;
const FIXATION_S: f64 = 0.85;

/// The thinking wander `t` seconds in, starting from `origin`: a saccade to each fixation in turn (easeOutCubic,
/// 120 ms), held 0.85 s, with a small slow drift (a Lissajous under half a unit) so a hold is alive, not frozen.
pub fn wander(t: f64, origin: [f64; 2]) -> [f64; 2] {
    let t = t.max(0.0);
    let step = SACCADE_S + FIXATION_S;
    let k = (t / step).floor() as usize;
    let into = t - k as f64 * step;
    let from = if k == 0 {
        origin
    } else {
        FIXATIONS[(k - 1) % FIXATIONS.len()]
    };
    let to = FIXATIONS[k % FIXATIONS.len()];
    let e = EASE_OUT_CUBIC.apply((into / SACCADE_S).min(1.0));
    let drift = [
        0.45 * (t * 1.9).sin() * (t / 0.6).min(1.0),
        0.35 * (t * 2.6 + 0.7).sin() * (t / 0.6).min(1.0),
    ];
    [
        from[0] + (to[0] - from[0]) * e + drift[0],
        from[1] + (to[1] - from[1]) * e + drift[1],
    ]
}

/// A value moving from where it is to a target over a fixed time on a named curve; retargeting starts from the value
/// it has then, so nothing jumps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tween {
    from: f64,
    to: f64,
    start: f64,
    seconds: f64,
    easing: Easing,
}

impl Tween {
    pub(crate) fn at(value: f64, seconds: f64, easing: Easing) -> Tween {
        Tween {
            from: value,
            to: value,
            // Long ago: the first change is never held back as too soon after the last.
            start: f64::NEG_INFINITY,
            seconds,
            easing,
        }
    }

    pub(crate) fn value(&self, now: f64) -> f64 {
        let p = ((now - self.start) / self.seconds).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * self.easing.apply(p)
    }

    pub(crate) fn done(&self, now: f64) -> bool {
        self.from == self.to || now - self.start >= self.seconds
    }

    /// Heads for `to` over `seconds` on `easing` from now (the next `toward` keeps them).
    pub(crate) fn toward_with(&mut self, to: f64, now: f64, seconds: f64, easing: Easing) {
        if to != self.to {
            (self.seconds, self.easing) = (seconds, easing);
            self.toward(to, now);
        }
    }

    pub(crate) fn toward(&mut self, to: f64, now: f64) {
        if to != self.to {
            self.from = self.value(now);
            self.to = to;
            self.start = now;
        }
    }

    pub(crate) fn land(&mut self, to: f64) {
        (self.from, self.to) = (to, to);
    }
}

/// A one-shot offset: held at `from` for `hold` seconds (reached over the first `lead.0` of them from `lead.1`, the
/// value a shot it replaces had, so it never jumps in; a `lead.0` of 0 holds it from the start), then to `peak` over
/// `rise`, then back to 0 over `fall`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shot {
    pub(crate) start: f64,
    pub(crate) hold: f64,
    pub(crate) lead: (f64, f64),
    pub(crate) from: f64,
    pub(crate) peak: f64,
    pub(crate) rise: (f64, Easing),
    pub(crate) fall: (f64, Easing),
}

impl Shot {
    pub(crate) fn value(&self, now: f64) -> f64 {
        let t = now - self.start;
        if t < self.hold {
            let (seconds, base) = self.lead;
            if seconds > 0.0 {
                return base + (self.from - base) * EASE_OUT_CUBIC.apply((t / seconds).min(1.0));
            }
            return self.from;
        }
        let t = t - self.hold;
        if t < self.rise.0 {
            return self.from + (self.peak - self.from) * self.rise.1.apply(t / self.rise.0);
        }
        let t = t - self.rise.0;
        if t < self.fall.0 {
            return self.peak * (1.0 - self.fall.1.apply(t / self.fall.0));
        }
        0.0
    }

    pub(crate) fn done(&self, now: f64) -> bool {
        now - self.start >= self.hold + self.rise.0 + self.fall.0
    }
}

fn shot_value(s: &Option<Shot>, now: f64) -> f64 {
    s.as_ref().map_or(0.0, |s| s.value(now))
}

/// The pose's ease toward its targets and the value's follow of it (the page's two exponential stages, as springs).
const EASE: (f64, f64) = (0.2, 0.002);
const FOLLOW: (f64, f64) = (0.06, 0.002);
/// The specular sweep's two halves.
const SWEEP_S: f64 = 0.6;
/// The tightening ring's close, seconds.
const TIGHTEN_S: f64 = 0.3;
/// The speaking pulse: a 30 ms rise to the onset's strength, then out over 300 ms on easeOutCubic.
const PULSE_RISE_S: f64 = 0.03;
const PULSE_FALL_S: f64 = 0.3;
/// The mood tint's ease (the mic-off fade's length and curve).
const TINT_S: f64 = 0.3;

/// A light that may change direction only every `FLASH_GAP_S / 2` (the search's fade, the lock): a change asked for
/// sooner waits, so a phase flickering faster than that never strobes the light.
fn gated(t: &mut Tween, to: f64, now: f64, seconds: f64, easing: Easing) {
    if to != t.to && now - t.start >= reticle::FLASH_GAP_S / 2.0 {
        (t.seconds, t.easing) = (seconds, easing);
        t.toward(to, now);
    }
}

/// The Iris's motion, apart from the GPU: what one frame steps and whether it rests.
#[derive(Debug, Default)]
pub struct EyeMotion {
    state: Option<State>,
    last: Option<f64>,
    /// A wake asked for (`OrbFace::wake`): when, and how long the pupil stays wide first.
    wake: Option<(f64, f64)>,
    /// Whether the light and the ember follow the host's tint pair (`FaceInputs::colors`): a host that sends a mood's
    /// pair turns it on ([`EyeMotion::tint_follows`]); off, the Iris wears its own steady palette.
    follow_tint: bool,
    /// All that still moves is the ember (a quiet room: the pose, the gaze and every one-shot have landed).
    paced: bool,
}

/// The mood tint on its way: the light and the ember it eases from, and to.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tint {
    from: [[f32; 3]; 2],
    to: [[f32; 3]; 2],
    start: f64,
}

impl Tint {
    fn value(&self, now: f64) -> [[f32; 3]; 2] {
        let k = EASE_IN_OUT_CUBIC.apply(((now - self.start) / TINT_S).clamp(0.0, 1.0)) as f32;
        std::array::from_fn(|c| {
            std::array::from_fn(|j| self.from[c][j] + (self.to[c][j] - self.from[c][j]) * k)
        })
    }

    fn done(&self, now: f64) -> bool {
        self.from == self.to || now - self.start >= TINT_S
    }
}

/// The light and the ember a host's `[tint, deep]` pair names (display values). The pair is what the Glyph sends for a
/// mood (OrbUI's `orbFamilyColors`: the tint 88 % the mood's ink, the deep 90 % its ink and ember mixed 0.55), so the
/// light is the tint and the ember is the deep with the ink's share taken back out.
pub fn tint_palette(colors: [[u8; 3]; 2]) -> [[f32; 3]; 2] {
    let [tint, deep] = colors.map(|c| c.map(|b| f32::from(b) / 255.0));
    let ember = std::array::from_fn(|i| ((deep[i] - 0.45 * tint[i]) / 0.55).clamp(0.0, 1.0));
    [tint, ember]
}

#[derive(Clone, Copy, Debug)]
struct State {
    phase: Phase,
    audio: bool,
    level: f64,
    open_ease: Sprung,
    open: Sprung,
    glow_ease: Sprung,
    glow: Sprung,
    halo_ease: Sprung,
    halo: Sprung,
    spin: f64,
    rotation: f64,
    breath: f64,
    grey: Tween,
    gaze: [Tween; 2],
    search: Tween,
    /// The search's clock (the arcs' surge and the splines' head), running while the search shows.
    search_t: f64,
    tools: reticle::Sweep,
    lock: Tween,
    ring: Option<f64>,
    /// When the last tightening ring, lock flash and speaking pulse started (the flash bound).
    ring_last: f64,
    flash: Option<Shot>,
    flash_last: f64,
    fast_in: f64,
    slow_in: f64,
    /// The thinking wander: when it started and where the eye was then; the last glance drawn.
    think: Option<(f64, [f64; 2])>,
    last_gaze: [f64; 2],
    fast: f64,
    slow: f64,
    pulse: Option<Shot>,
    pulse_last: f64,
    onset_was: f64,
    perk: Option<Shot>,
    sigh: Option<Shot>,
    reflex: Option<Shot>,
    sweep: Option<f64>,
    /// The palette drawn: the style's own, or the host's tint pair easing in.
    tint: Tint,
    /// The springs' clock, the sum of the steps' `dt` (the classic drive's convention).
    clock: f64,
    /// The fire behind the blades.
    ember: ember::Ember,
}

impl State {
    fn new(inputs: &FaceInputs, p: &Pose, palette: [[f32; 3]; 2]) -> State {
        State {
            phase: inputs.phase,
            audio: inputs.audio_enabled,
            level: 0.0,
            open_ease: Sprung::at(p.open, EASE),
            open: Sprung::at(p.open, FOLLOW),
            glow_ease: Sprung::at(p.glow, EASE),
            glow: Sprung::at(p.glow, FOLLOW),
            halo_ease: Sprung::at(p.halo, EASE),
            halo: Sprung::at(p.halo, FOLLOW),
            spin: 0.0,
            rotation: 0.35,
            breath: 0.0,
            grey: Tween::at(p.grey, 0.3, EASE_IN_OUT_CUBIC),
            gaze: [
                Tween::at(p.gaze[0], 0.32, EASE_OUT_CUBIC),
                Tween::at(p.gaze[1], 0.32, EASE_OUT_CUBIC),
            ],
            search: Tween::at(0.0, 0.24, EASE_OUT_CUBIC),
            search_t: 0.0,
            tools: Default::default(),
            lock: Tween::at(if p.lock { 1.0 } else { 0.0 }, 0.16, EASE_OUT_BACK),
            ring: None,
            ring_last: f64::NEG_INFINITY,
            flash: None,
            flash_last: f64::NEG_INFINITY,
            fast_in: 0.0,
            slow_in: 0.0,
            think: None,
            last_gaze: p.gaze,
            fast: 0.0,
            slow: 0.0,
            pulse: None,
            pulse_last: f64::NEG_INFINITY,
            onset_was: 0.0,
            perk: None,
            sigh: None,
            reflex: None,
            sweep: None,
            tint: Tint {
                from: palette,
                to: palette,
                start: f64::NEG_INFINITY,
            },
            clock: 0.0,
            ember: ember::Ember::banked(),
        }
    }
}

fn set(u: &mut Uniforms, key: &str, value: f64) {
    if let Some(i) = IRIS.param_index(key) {
        u.set_param(i, value as f32);
    }
}

/// The style's own colour (its schema default), as display values.
fn own(key: &str) -> [f32; 3] {
    IRIS.color_target(OrbState::Idle, key)
        .and_then(hex_rgb)
        .unwrap_or([1.0; 3])
}

impl EyeMotion {
    /// The pupil held wide for `hold` seconds from `now`, then the light reflex (see [`MOVES`]). A face under Reduce
    /// Motion ignores it.
    pub fn wake(&mut self, now: f64, hold: f64) {
        self.wake = Some((now, hold.max(0.0)));
    }

    /// Whether all that moved in the last step was the ember: the face then reads the same drawn every
    /// [`ember::STEP_S`] as drawn every display frame.
    pub fn paced(&self) -> bool {
        self.paced
    }

    /// Lets the light and the ember follow the host's tint pair ([`tint_palette`] of `FaceInputs::colors`), easing
    /// over 300 ms on each change; off, they ease back to the Iris's own.
    pub fn tint_follows(&mut self, on: bool) {
        self.follow_tint = on;
    }

    /// The palette the face draws in under `inputs`: the mood's own ink and ember when the host names one (the
    /// page's `moodPalette`, which the Iris wore from the start), else the host's pair when it follows it, else the
    /// style's own.
    fn palette(&self, inputs: &FaceInputs) -> [[f32; 3]; 2] {
        if let Some(mood) = inputs.mood {
            return [mood.ink, mood.ember].map(|c| c.map(|b| f32::from(b) / 255.0));
        }
        if self.follow_tint {
            tint_palette(inputs.colors)
        } else {
            [own("ink"), own("ember")]
        }
    }

    /// Steps the face to `now` (seconds) under `inputs`; returns the uniforms and whether the face is at rest.
    pub fn step(&mut self, inputs: &FaceInputs, now: f64, res: [f32; 2]) -> (Uniforms, bool) {
        let mut p = pose(inputs.phase, inputs.audio_enabled, inputs.reduced_motion);
        if let Some(look) = inputs.look
            && p.grey < 1.0
        {
            p.open_gain *= look.level_gain;
            p.glow_gain *= look.level_gain;
            p.halo_gain *= look.level_gain;
            p.spin *= look.spin_scale;
        }
        let since = match self.last {
            // Reversing the shutter can redraw at the same instant. Don't
            // advance the eye a whole frame under a stationary shutter.
            Some(last) if now >= last => now - last,
            _ => 1.0 / 60.0,
        };
        let dt = since.min(0.05);
        // The ember's clock keeps real time on its own slow step (a host that draws it twelve times a second).
        let ember_dt = since.min(ember::LONGEST_S);
        self.last = Some(now);
        let palette = self.palette(inputs);
        let fresh = self.state.is_none();
        let s = self
            .state
            .get_or_insert_with(|| State::new(inputs, &p, palette));
        s.clock += dt;
        let at = s.clock;
        let target = level_of(p.level, inputs.input, inputs.output);
        let wake = self.wake.take();

        if inputs.reduced_motion {
            // Everything lands: the pose, the glance, the grey, the lock, the tint; no shot, no search, no pulse, no
            // flash, the blades at rest.
            for (spring, v) in [
                (&mut s.open_ease, p.open),
                (&mut s.open, p.open),
                (&mut s.glow_ease, p.glow),
                (&mut s.glow, p.glow),
                (&mut s.halo_ease, p.halo),
                (&mut s.halo, p.halo),
            ] {
                spring.snap(v, at);
            }
            s.grey.land(p.grey);
            s.gaze[0].land(p.gaze[0]);
            s.gaze[1].land(p.gaze[1]);
            (s.think, s.last_gaze) = (None, p.gaze);
            s.search.land(0.0);
            s.tools.park(inputs.tools);
            s.lock.land(if p.lock { 1.0 } else { 0.0 });
            (s.level, s.spin, s.rotation, s.breath) = (0.0, 0.0, 0.35, 0.0);
            (s.search_t, s.fast, s.slow, s.onset_was) = (0.0, 0.0, 0.0, 0.0);
            (s.ring, s.fast_in, s.slow_in) = (None, 0.0, 0.0);
            (s.perk, s.sigh, s.reflex, s.sweep) = (None, None, None, None);
            (s.pulse, s.flash) = (None, None);
            s.ember.land();
            s.tint = Tint {
                from: palette,
                to: palette,
                start: at,
            };
            (s.phase, s.audio) = (inputs.phase, inputs.audio_enabled);
            let u = uniforms(s, inputs.small, at, res);
            self.last = None;
            self.paced = false;
            return (u, true);
        }

        let speaking = inputs.phase == Phase::Speaking;
        let mut lock = None;
        if inputs.audio_enabled && (p.search || speaking) {
            lock = s.tools.step(inputs.tools, s.search_t, at, dt, speaking);
        } else {
            s.tools.park(inputs.tools);
        }
        // A change of phase or of the mic switch starts the moves it drives.
        if !fresh && (s.phase != inputs.phase || s.audio != inputs.audio_enabled) {
            let was = s.phase;
            if inputs.audio_enabled {
                // One glint per change; a change while one crosses lets it finish (never a restart mid-arc).
                if s.sweep.is_none() {
                    s.sweep = Some(at);
                }
                let entering_listen = matches!(inputs.phase, Phase::Listening | Phase::Armed)
                    && !matches!(was, Phase::Listening | Phase::Armed);
                if entering_listen {
                    if at - s.ring_last >= reticle::FLASH_GAP_S {
                        (s.ring, s.ring_last) = (Some(at), at);
                    }
                    // From where a perk still in flight is, so a fast return never drops the pupil.
                    s.perk = Some(Shot {
                        start: at,
                        hold: 0.0,
                        lead: (0.0, 0.0),
                        from: shot_value(&s.perk, at),
                        peak: 0.09,
                        rise: (0.14, EASE_OUT_CUBIC),
                        fall: (0.26, EASE_IN_OUT_SINE),
                    });
                }
                if inputs.phase == Phase::Idle && was != Phase::Idle && s.audio {
                    s.sigh = Some(Shot {
                        start: at,
                        hold: 0.0,
                        lead: (0.0, 0.0),
                        from: shot_value(&s.sigh, at),
                        peak: 0.07,
                        rise: (0.36, EASE_IN_OUT_SINE),
                        fall: (0.40, EASE_IN_OUT_SINE),
                    });
                }
                // The ordinary search locks on speech. A tool search locks
                // on its last result instead, never again on speech.
                if speaking
                    && was == Phase::Thinking
                    && s.search.value(at) > 0.5
                    && !s.tools.active()
                {
                    lock = Some(1.);
                }
            }
            (s.phase, s.audio) = (inputs.phase, inputs.audio_enabled);
        }
        if let Some(peak) = lock
            && at - s.flash_last >= reticle::FLASH_GAP_S
        {
            s.flash_last = at;
            s.flash = Some(Shot {
                start: at,
                hold: 0.0,
                lead: (0.0, 0.0),
                from: shot_value(&s.flash, at),
                peak,
                rise: (reticle::FLASH_RISE_S, EASE_OUT_CUBIC),
                fall: (reticle::FLASH_FALL_S, EASE_IN_OUT_SINE),
            });
        }
        // The wake reflex: the pupil dilates in the dark (120 ms), holds wide until the last ring opens, then
        // constricts. A wake whose last ring is about open already (the shutter turned back late) needs no reflex.
        if let Some((_, hold)) = wake
            && hold >= 0.12
        {
            s.reflex = Some(Shot {
                start: at,
                hold,
                lead: (0.12, shot_value(&s.reflex, at)),
                from: (1.0 - p.open).max(0.0),
                peak: -0.1,
                rise: (0.18, EASE_OUT_CUBIC),
                fall: (0.22, EASE_IN_OUT_SINE),
            });
        }

        s.level = approach(
            s.level,
            target,
            dt,
            if target > s.level { 0.1 } else { 0.24 },
        );
        let (open_ease, e1) = s.open_ease.to(p.open, at);
        let (glow_ease, e2) = s.glow_ease.to(p.glow, at);
        let (halo_ease, e3) = s.halo_ease.to(p.halo, at);
        let (_, f1) = s.open.to(open_ease + p.open_gain * s.level, at);
        let (_, f2) = s.glow.to(glow_ease + p.glow_gain * s.level, at);
        let (_, f3) = s.halo.to(halo_ease + p.halo_gain * s.level, at);
        s.spin = approach(s.spin, p.spin, dt, 0.6);
        if p.spin == 0.0 && s.spin < 0.004 {
            s.spin = 0.0;
        }
        s.rotation = (s.rotation + s.spin * dt) % std::f64::consts::TAU;
        if p.breathe || s.breath != 0.0 {
            s.breath += dt * (std::f64::consts::TAU / 2.6);
            if !p.breathe && s.breath.cos() > 0.995 {
                s.breath = 0.0;
            } else if s.breath > std::f64::consts::TAU {
                s.breath -= std::f64::consts::TAU;
            }
        }
        s.grey.toward(p.grey, at);
        // The ember burns while the session is live (any phase but idle, the mic on) and the phase's voice draws it.
        let live = inputs.audio_enabled && inputs.phase != Phase::Idle;
        s.ember.step(live, inputs.phase, target, ember_dt, at);
        // The tint: a new pair eases in from the palette drawn now.
        if palette != s.tint.to {
            s.tint = Tint {
                from: s.tint.value(at),
                to: palette,
                start: at,
            };
        }
        // Thinking wanders from where the eye is; leaving it, the eye returns to centre from where the wander left it.
        match (p.search, s.think) {
            (true, None) => s.think = Some((at, s.last_gaze)),
            (false, Some(_)) => {
                s.think = None;
                for (i, g) in s.gaze.iter_mut().enumerate() {
                    g.land(s.last_gaze[i]);
                }
            }
            _ => {}
        }
        s.gaze[0].toward(p.gaze[0], at);
        s.gaze[1].toward(p.gaze[1], at);
        s.last_gaze = match s.think {
            Some((start, origin)) => wander(at - start, origin),
            None => [s.gaze[0].value(at), s.gaze[1].value(at)],
        };
        // The reticle. Searching fades in with thinking and moves while it shows; each search starts at its first arc
        // and its slow acquiring lap. The fade changes direction at most every FLASH_GAP_S / 2.
        if p.search && s.search.value(at) == 0.0 && s.search.to == 0.0 {
            s.search_t = 0.0;
        }
        gated(
            &mut s.search,
            if p.search { 1.0 } else { 0.0 },
            at,
            0.24,
            EASE_OUT_CUBIC,
        );
        if s.search.value(at) > 0.0 || !s.search.done(at) {
            s.search_t += dt;
        }
        // Tightening: a ring closes in on entering listening and at each onset of the speaker's level, a ring at most
        // every FLASH_GAP_S (one has closed before the next starts).
        let mic = if p.tighten { target } else { 0.0 };
        s.fast_in = approach(s.fast_in, mic, dt, 0.03);
        s.slow_in = approach(s.slow_in, mic, dt, 0.16);
        let mic_onset = s.fast_in - s.slow_in > 0.08;
        if p.tighten && mic_onset && at - s.ring_last >= reticle::FLASH_GAP_S {
            (s.ring, s.ring_last) = (Some(at), at);
        }
        if s.ring.is_some_and(|start| at - start >= TIGHTEN_S) {
            s.ring = None;
        }
        if mic == 0.0 && s.fast_in < 0.002 {
            (s.fast_in, s.slow_in) = (0.0, 0.0);
        }
        // Locked while speaking: in with a snap, out over 240 ms, a change of direction at most every FLASH_GAP_S / 2.
        let (to, seconds, easing) = if p.lock {
            (1.0, 0.16, EASE_OUT_BACK)
        } else {
            (0.0, 0.24, EASE_OUT_CUBIC)
        };
        gated(&mut s.lock, to, at, seconds, easing);
        // The speaking pulse: an onset of the output level (a fast follower above a slow one) lights the limbus, at
        // most every FLASH_GAP_S.
        let voice = if p.level == Level::Voice { target } else { 0.0 };
        s.fast = approach(s.fast, voice, dt, 0.03);
        s.slow = approach(s.slow, voice, dt, 0.16);
        let onset = ((s.fast - s.slow) * 4.0).clamp(0.0, 1.0);
        if onset > 0.25 && s.onset_was <= 0.25 && at - s.pulse_last >= reticle::FLASH_GAP_S {
            s.pulse_last = at;
            s.pulse = Some(Shot {
                start: at,
                hold: 0.0,
                lead: (0.0, 0.0),
                from: shot_value(&s.pulse, at),
                peak: (0.45 + 0.55 * voice).min(1.0),
                rise: (PULSE_RISE_S, EASE_OUT_CUBIC),
                fall: (PULSE_FALL_S, EASE_OUT_CUBIC),
            });
        }
        s.onset_was = onset;
        if voice == 0.0 && s.fast < 0.002 {
            (s.fast, s.slow, s.onset_was) = (0.0, 0.0, 0.0);
        }
        for shot in [
            &mut s.perk,
            &mut s.sigh,
            &mut s.reflex,
            &mut s.pulse,
            &mut s.flash,
        ] {
            if shot.is_some_and(|x| x.done(at)) {
                *shot = None;
            }
        }
        if s.sweep.is_some_and(|start| at - start >= SWEEP_S) {
            s.sweep = None;
        }

        let u = uniforms(s, inputs.small, at, res);
        let settled = (s.level - target).abs() < 0.002
            && e1
            && e2
            && e3
            && f1
            && f2
            && f3
            && s.spin == 0.0
            && !p.breathe
            && s.breath == 0.0
            && s.grey.done(at)
            && s.tint.done(at)
            && s.gaze.iter().all(|g| g.done(at))
            && s.think.is_none()
            && s.search.done(at)
            && s.search.to == 0.0
            && s.lock.done(at)
            && s.lock.to == if p.lock { 1.0 } else { 0.0 }
            && s.ring.is_none()
            && s.fast_in == 0.0
            && s.fast == 0.0
            && s.pulse.is_none()
            && s.flash.is_none()
            && s.perk.is_none()
            && s.sigh.is_none()
            && s.reflex.is_none()
            && s.sweep.is_none();
        // With everything else landed, a burning ember is all that moves: the face is not at rest, but a host may draw
        // it on the ember's own slow step ([`EyeMotion::paced`]).
        let banked = s.ember.at_rest(at);
        self.paced = settled && !banked;
        let settled = settled && banked;
        if settled {
            self.last = None;
        }
        (u, settled)
    }
}

/// One frame's uniforms from the motion, as the registry's `iris` style reads them: every param pinned, the two
/// colours (the style's own or the host's tint) faded toward the shared grey by the mic-off fade.
fn uniforms(s: &State, small: bool, at: f64, res: [f32; 2]) -> Uniforms {
    let mut u = Uniforms::default();
    u.set_resolution(res);
    let breath = if s.breath != 0.0 {
        0.5 - 0.5 * s.breath.cos()
    } else {
        0.0
    };
    let offsets = shot_value(&s.perk, at) + shot_value(&s.sigh, at) + shot_value(&s.reflex, at);
    let open = (s.open.position(at).max(0.0) + offsets).clamp(0.0, 1.15);
    let grey = s.grey.value(at).clamp(0.0, 1.0);
    // The core no longer pulses as a whole (the speaking pulse lights the limbus alone).
    let glow = s.glow.position(at) * (1.0 - 0.3 * breath) + 0.15 * breath;
    set(&mut u, "open", open);
    set(&mut u, "rotation", s.rotation);
    set(&mut u, "glow", glow.max(0.0));
    set(&mut u, "halo", s.halo.position(at).max(0.0));
    set(&mut u, "grey", grey);
    set(&mut u, "look_x", s.last_gaze[0]);
    set(&mut u, "look_y", s.last_gaze[1]);
    set(&mut u, "ret_search", s.search.value(at).clamp(0.0, 1.0));
    // The arcs surge and ease round the core, never holding.
    set(
        &mut u,
        "ret_angle",
        reticle::arcs(s.search_t).fract() * std::f64::consts::TAU,
    );
    // The splines' head, fibres round the core (wrapped: the fragment's sixty), and its tail.
    set(
        &mut u,
        "ret_head",
        s.tools.position(s.search_t).rem_euclid(reticle::FIBRES),
    );
    if s.tools.light() > 0. {
        set(&mut u, "ret_style", 1.);
        set(&mut u, "ret_work", s.tools.light());
        set(&mut u, "ret_range", s.tools.range());
        set(&mut u, "ret_pull", s.tools.pull(at));
    }
    set(&mut u, "ret_tail", reticle::tail(s.search_t));
    set(
        &mut u,
        "ret_flash",
        shot_value(&s.flash, at).clamp(0.0, 1.0),
    );
    let (ring_at, ring_amt) = s.ring.map_or((0.0, 0.0), |start| {
        let t = ((at - start) / TIGHTEN_S).clamp(0.0, 1.0);
        (EASE_OUT_CUBIC.apply(t), (std::f64::consts::PI * t).sin())
    });
    set(&mut u, "ret_ring", ring_at);
    set(&mut u, "ret_ring_amt", ring_amt);
    set(&mut u, "ret_lock", s.lock.value(at));
    let (sweep, amount) = s.sweep.map_or((0.0, 0.0), |start| {
        let t = ((at - start) / SWEEP_S).clamp(0.0, 1.0);
        (EASE_IN_OUT_SINE.apply(t), (std::f64::consts::PI * t).sin())
    });
    set(&mut u, "sweep", sweep);
    set(&mut u, "sweep_amt", amount);
    set(&mut u, "pulse", shot_value(&s.pulse, at).clamp(0.0, 1.0));
    set(&mut u, "fringe", 1.0);
    set(&mut u, "catch", 1.0 - 0.6 * grey);
    set(&mut u, "small", if small { 1.0 } else { 0.0 });
    // The lab's params rest at their schema defaults (the Iris lab's host overrides them).
    set(&mut u, "glimmer", 1.0);
    let [fire, fire_t] = s.ember.params(at);
    set(&mut u, "fire", fire);
    set(&mut u, "fire_t", fire_t);
    let [ink, ember] = s.tint.value(at);
    for (i, c) in [ink, ember, own("lock")].into_iter().enumerate() {
        let m = muted(c);
        let g = grey as f32;
        u.set_color(i, std::array::from_fn(|j| c[j] + (m[j] - c[j]) * g));
    }
    u
}

#[cfg(test)]
#[path = "iris_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "iris_flow_tests.rs"]
mod flow_tests;

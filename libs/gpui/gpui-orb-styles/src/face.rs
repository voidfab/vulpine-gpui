//! The face: the one way every host draws an orb, so every orb renders the same way whatever its type, with no
//! separate render path per kind of orb.
//!
//! A host hands [`OrbFace`] what the face shows ([`FaceInputs`]: the phase, the mic switch, Reduce Motion, the two
//! levels, the tint pair, the look's pose scales, drawn small, the style) and gets one frame's [`Uniforms`] and whether
//! the face is at rest ([`FrameOut`]); [`crate::render::StyleRenderer`] draws them. The overlay orb's window, the
//! showcase's tile and the stills a picker shows all step this one type, so a style looks the same in each.
//!
//! Which drive runs is the library's choice, never a host's:
//!
//! - the classic disc runs its port of the Glyph's own drive ([`classic`]): every param pinned each frame, the tint
//!   pair eased over 0.3 s, the look's pose scales;
//! - the Iris runs its port of the Glyph's `OrbIris.tsx` drive with the native face's micro-animations ([`iris`]):
//!   every param pinned each frame; [`OrbFace::wake`] gives it the shutter's light reflex;
//! - every other style runs on the registry's [`OrbDriver`]: the phase picks its state, the mic level feeds the input
//!   signal while the user speaks and the voice level the output signal while the agent speaks.
//!
//! What a face means is the same for every style: idle rests (0 frames), the mic off reads as idle and fades the
//! style's palette toward the same warm grey the classic disc fades to (× 0.88, in linear light), and the look's level
//! gain scales the signals a style reads as it scales the disc's level gains.

use crate::bands::{self, BANDS};
use crate::beckon::Beckon;
use crate::burst::{BurstKind, Bursts, BURST_FLOATS};
use crate::delight::Delight;
use crate::driver::FrameOut;
use crate::ring::Ring;
use crate::tint::{self, Triad};
use crate::trail::{self, Rings, Strip};
use crate::voice_shape::{self, Heard, VoiceShape};
use crate::wave::Wave;
use crate::{hex_rgb, OrbDriver, OrbState, OrbStyle, Signals, Step, CLASSIC, IRIS};
use vulpine_gpui_motion::onsets::level::Kick;

/// The param a style whose colours live in its WGSL declares to take the mic-off fade (1 while the mic is off, gliding
/// on the driver's spring); a style with schema colours fades them instead.
pub const MUTE: &str = "mute";

/// The param a style declares to draw the wake apart from listening (1 while the wake word has been heard and the turn
/// is about to open, gliding on the driver's spring; 0 otherwise). The registry's states stay four: a style that does
/// not declare it draws armed as listening, as before.
pub const ARMED: &str = "armed";

/// The param a style declares to receive the voice's onset envelope (0..1, `vulpine_gpui_motion::onsets::level`),
/// pinned by the face each frame, so a style answers each syllable and the wake with a motion of its own (a ring, a
/// strike, a ping) instead of only scaling with the level.
pub const KICK: &str = "kick";

pub mod classic;
pub mod iris;

pub use classic::{
    apply_look, display, linear, petal_offsets, pose, splitmix32, PoseScales, WARM_GREY,
};

/// What the face is doing: the four registry states plus `Armed` (the wake word heard, the turn about to open), which
/// the classic disc draws apart and every other style draws as listening. The words are the Glyph page's `CastPhase`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Phase {
    Idle,
    Listening,
    Armed,
    Thinking,
    Speaking,
}

impl Phase {
    pub const ALL: [Phase; 5] = [
        Phase::Idle,
        Phase::Listening,
        Phase::Armed,
        Phase::Thinking,
        Phase::Speaking,
    ];

    pub fn parse(word: &str) -> Option<Phase> {
        Phase::ALL.into_iter().find(|p| p.word() == word)
    }

    pub fn word(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Listening => "listening",
            Phase::Armed => "armed",
            Phase::Thinking => "thinking",
            Phase::Speaking => "speaking",
        }
    }
}

/// What the face draws from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceInputs {
    pub phase: Phase,
    /// Work observed during this turn, without names, arguments or results.
    pub tools: iris::reticle::ToolLaps,
    pub audio_enabled: bool,
    pub reduced_motion: bool,
    /// The user's speech level, 0..1.
    pub input: f64,
    /// The agent's voice level, 0..1.
    pub output: f64,
    /// The `[tint, deep]` pair, sRGB (the classic disc's colours).
    pub colors: [[u8; 3]; 2],
    pub look: Option<PoseScales>,
    pub small: bool,
    pub style: &'static OrbStyle,
    /// How many times the host has asked the face to beckon (raise a hand: see [`crate::beckon`]). A count, so a face
    /// that rests on the same count is not asked again; a host bumps it for each thing it has for the person.
    pub beckon: u64,
    /// How many times the host has asked the face for a delight beat (a chuckle back: see [`crate::delight`]). A count,
    /// like the beckon's; a beckon asked at the same moment wins.
    pub delight: u64,
    /// The pitch of the reply audio as it plays, Hz (`f0::estimate` on the played samples; `None` unvoiced or silent).
    /// A host hands it to [`OrbFace::set_pitch`] each frame; only the sand look reads it.
    pub pitch: Option<f64>,
    /// The band energies of the reply audio as it plays (`bands::estimate` on the played samples, 0..1 each, low band
    /// first; `None` when no reply is playing or the host has no tap). A host hands it to [`OrbFace::set_bands`] each
    /// frame; only the Spectrogram look reads it.
    pub bands: Option<[f32; BANDS]>,
    /// The real samples of the reply audio as it plays, edge-triggered (`wave::capture`; `None` when no reply is
    /// playing or the host has no tap). A host hands it to `StyleRenderer::set_wave` each frame; only the Scope look
    /// reads it. It is not part of the rest key: it arrives only while the voice moves the face.
    pub wave: Option<Wave>,
    /// The voice's mood as a palette (the host's table maps a mood word to one; none is the steady mood). A face
    /// that is not an orb wears it by [`crate::tint`]'s rule; the classic disc and the Iris follow the `colors` pair
    /// the host derives from it, and every registry style wears its own palette.
    pub mood: Option<Triad>,
    /// The ring light on a face that is not an orb ([`crate::ring`]; the page's Look switch and its voice-activity
    /// progress). An orb draws its own ring and ignores it.
    pub ring: Option<Ring>,
}

impl Default for FaceInputs {
    /// The Glyph's fallback look at rest (`ORB_FALLBACK_COLORS.listening`), the classic disc.
    fn default() -> Self {
        FaceInputs {
            phase: Phase::Idle,
            tools: Default::default(),
            audio_enabled: true,
            reduced_motion: false,
            input: 0.0,
            output: 0.0,
            // Vulpi blue (the brand's accent on dark over its accent on light), the classic disc's own pair.
            colors: [[0x5f, 0xd6, 0xff], [0x12, 0x57, 0xc2]],
            look: None,
            small: false,
            style: CLASSIC,
            beckon: 0,
            delight: 0,
            pitch: None,
            bands: None,
            wave: None,
            mood: None,
            ring: None,
        }
    }
}

/// Everything a settled face depends on (the Glyph page's `restKey`): the same key needs no frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestKey(String);

impl FaceInputs {
    pub fn rest_key(&self) -> RestKey {
        let p = pose(self.phase, self.audio_enabled, self.reduced_motion);
        let look = self.look.map(|l| {
            format!(
                "{:.3},{:.3},{:.3},{:.3},{:.3},{:.3}",
                l.energy_scale,
                l.swell_scale,
                l.core_scale,
                l.flow_scale,
                l.spin_scale,
                l.level_gain
            )
        });
        RestKey(format!(
            "{}|{}|{}|{}|{:?}|{:.3}|{}|{:?}|{}|{}|{:?}|{:?}|{:?}|{:?}",
            self.style.id,
            self.phase.word(),
            self.audio_enabled,
            self.reduced_motion,
            self.colors,
            classic::level(p.level, self.input, self.output),
            self.small,
            look,
            self.beckon,
            self.delight,
            self.pitch.map(f64::round),
            self.bands.map(|b| trail::quant_bands(&b)),
            self.mood,
            self.ring.map(|r| (r.vad * 20.0).round() as i32)
        ))
    }

    /// The registry's state for the face: the phase, idle with the mic off.
    pub fn state(&self) -> OrbState {
        if !self.audio_enabled {
            return OrbState::Idle;
        }
        match self.phase {
            Phase::Idle => OrbState::Idle,
            Phase::Listening | Phase::Armed => OrbState::Listening,
            Phase::Thinking => OrbState::Thinking,
            Phase::Speaking => OrbState::Speaking,
        }
    }

    /// The two signals for a registry style: the mic while the user speaks, the voice (and the mic, for a barge-in)
    /// while the agent speaks, each scaled by the look's level gain; otherwise the state's own (orbkit's synthesized
    /// levels: a still idle, a wandering think).
    pub fn signals(&self) -> Signals {
        let gain = self.look.map_or(1.0, |l| l.level_gain);
        let level = |v: f64| {
            let v = v * gain;
            Some(if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            } as f32)
        };
        match self.state() {
            OrbState::Listening => Signals {
                input: level(self.input),
                output: None,
            },
            OrbState::Speaking => Signals {
                input: level(self.input),
                output: level(self.output),
            },
            OrbState::Idle | OrbState::Thinking => Signals::default(),
        }
    }
}

/// The mic-off fade every style shares: a display colour mixed toward [`WARM_GREY`] by 0.88 in linear light, as the
/// classic disc greys its tint pair.
pub fn muted(rgb: [f32; 3]) -> [f32; 3] {
    let grey = linear(WARM_GREY);
    let lin = |c: f32| {
        let c = f64::from(c.clamp(0.0, 1.0));
        (if c < 0.04045 {
            c * 0.0773993808
        } else {
            (c * 0.9478672986 + 0.0521327014).powf(2.4)
        }) as f32
    };
    let mixed: [f32; 3] = std::array::from_fn(|i| {
        let l = lin(rgb[i]);
        l + (grey[i] - l) * 0.88
    });
    display(mixed)
}

/// A registry style on its driver, with the face's shared meanings laid over it.
#[derive(Debug)]
struct Styled {
    driver: OrbDriver,
    /// The mic-off fade the driver's colour targets carry now (so a frame does not rebuild them).
    muted: bool,
    /// The mood's palette the face's colour targets wear now (a face that is not an orb; see [`tint`]).
    tint: Option<Triad>,
    theme: Option<([[u8; 3]; 2], OrbState)>,
    /// The voice's onsets, pinned into a style that declares [`KICK`].
    onsets: Kick,
    /// Whether the style's [`ARMED`] target is up.
    armed: bool,
    /// The pitch of the voice the host hears (Hz), if it hears one, and where the face's eased copy of it sits.
    pitch: Pitch,
    /// The voice's last moments, for a style that declares [`trail::RING_KEYS`] or [`trail::STRIP_KEYS`].
    rings: Rings,
    strip: Strip,
    /// The band energies the host hears now (the played reply's), if it has a tap.
    bands: Option<[f32; BANDS]>,
    /// The clock the trail was last advanced at.
    trail_at: Option<f64>,
    /// The voice's bands, slow level and spectrum, for a style that declares them ([`voice_shape`]), and the clock they
    /// were last advanced at.
    shape: VoiceShape,
    shape_at: Option<f64>,
    /// The hover bend toward the pointer ([`crate::hover`]), for a style that declares it.
    hover: crate::hover::Hover,
}

/// The played reply's pitch, for a style that declares [`PITCH`]. The host reports Hz (or `None` when the voice is
/// unvoiced or silent); the face keeps the last pitch, eased, so the figure it picks glides.
#[derive(Debug, Default)]
struct Pitch {
    hz: Option<f64>,
    /// Where the eased position sits on the 0..1 scale of [`pitch_position`], and the clock it was last eased at.
    at: Option<(f64, f64)>,
}

/// The param a style declares to be told the voice's pitch: 0..1, log-spaced from [`PITCH_HZ`]'s low end to its high
/// end (the span of a speaking voice and its overtones). A host never writes it; it calls [`OrbFace::set_pitch`].
pub const PITCH: &str = "pitch";

/// The pitches [`PITCH`] spans, Hz: the position 0 is the first, 1 the second.
pub const PITCH_HZ: (f64, f64) = (80.0, 2400.0);

/// The 0..1 position of `hz` on [`PITCH`]'s log scale (out of range clamps; a non-number reads as the low end).
pub fn pitch_position(hz: f64) -> f64 {
    let (lo, hi) = PITCH_HZ;
    if !hz.is_finite() {
        return 0.0;
    }
    ((hz.clamp(lo, hi) / lo).ln() / (hi / lo).ln()).clamp(0.0, 1.0)
}

/// How fast the eased pitch closes on the reported one, per second (the figure glides, never snaps).
const PITCH_EASE: f64 = 6.0;

impl Styled {
    fn new(style: &'static OrbStyle, state: OrbState, now: f64) -> Styled {
        Styled {
            driver: OrbDriver::new(style, state, now),
            muted: false,
            tint: None,
            theme: None,
            onsets: Kick::default(),
            armed: false,
            pitch: Pitch::default(),
            rings: Rings::default(),
            strip: Strip::default(),
            bands: None,
            trail_at: None,
            shape: VoiceShape::default(),
            shape_at: None,
            hover: crate::hover::Hover::default(),
        }
    }

    /// Advances the voice's shape and pins it into a style that declares it; whether it is at rest. The played reply's
    /// tap feeds it only while the agent speaks (it is the reply's sound, not the user's).
    fn pin_shape(&mut self, voice: Option<f32>, state: OrbState, now: f64, reduced: bool) -> bool {
        if !voice_shape::declared(self.driver.style()) {
            return true;
        }
        let dt = self
            .shape_at
            .map_or(1.0 / 60.0, |t| (now - t).clamp(0.0, 0.05));
        self.shape_at = Some(now);
        let heard = voice.map(|level| Heard {
            level: f64::from(level),
            tap: self.bands.filter(|_| state == OrbState::Speaking),
        });
        self.shape.step(dt, heard, now, state.rests(), reduced);
        let table = &mut self.driver.overrides_mut().pins;
        for (key, value) in self.shape.pins() {
            match table.get_mut(key) {
                Some(pin) => *pin = value,
                None => {
                    table.insert(key.to_string(), value);
                }
            }
        }
        self.shape.at_rest()
    }

    /// Advances the voice's trail and pins it into a style that declares it; whether it has emptied.
    fn pin_trail(&mut self, kick: f32, voice: Option<f32>, now: f64, reduced: bool) -> bool {
        let style = self.driver.style();
        let rings = style.param_index(trail::RING_KEYS[0]).is_some();
        let strip = style.param_index(trail::STRIP_KEYS[0]).is_some();
        if !rings && !strip {
            return true;
        }
        let dt = self
            .trail_at
            .map_or(1.0 / 60.0, |t| (now - t).clamp(0.0, 0.05));
        self.trail_at = Some(now);
        let level = voice.map_or(0.0, |l| f64::from(l.clamp(0.0, 1.0)));
        // the eased pitch, when a voice is reported (a state's own figure otherwise)
        let pitch = self.pitch.hz.and(self.pitch.at).map(|(p, _)| p);
        let mut pins: Vec<(&str, f32)> = Vec::new();
        let mut rest = true;
        if rings {
            let slots = self
                .rings
                .step(dt, kick, level, pitch.unwrap_or(0.4), reduced);
            pins.extend(trail::RING_KEYS.into_iter().zip(slots));
            rest &= self.rings.at_rest();
        }
        if strip {
            // the host's band tap when it has one, else the voice's level and pitch painted as a voiced spectrum
            let heard = self.bands.unwrap_or_else(|| bands::voiced(level, pitch));
            let (pairs, slide) = self.strip.step(dt, &heard, reduced);
            pins.extend(trail::STRIP_KEYS.into_iter().zip(pairs));
            pins.push((trail::SLIDE, slide));
            rest &= self.strip.at_rest();
        }
        let table = &mut self.driver.overrides_mut().pins;
        for (key, value) in pins {
            match table.get_mut(key) {
                Some(pin) => *pin = value,
                None => {
                    table.insert(key.to_string(), value);
                }
            }
        }
        rest
    }

    /// Eases the reported pitch toward the target and pins it into a style that declares [`PITCH`]; whether it has
    /// arrived (a face is at rest only once it has).
    fn pin_pitch(&mut self, now: f64, reduced: bool) -> bool {
        if self.driver.style().param_index(PITCH).is_none() {
            return true;
        }
        let Some(hz) = self.pitch.hz else {
            // no voice reported: the style's preset (a state's own pitch) governs, as for any param
            self.driver.overrides_mut().pins.remove(PITCH);
            self.pitch.at = None;
            return true;
        };
        let target = pitch_position(hz);
        let eased = match self.pitch.at {
            Some((pos, t0)) if !reduced => {
                let k = 1.0 - (-PITCH_EASE * (now - t0).max(0.0)).exp();
                pos + (target - pos) * k
            }
            _ => target,
        };
        self.pitch.at = Some((eased, now));
        self.driver
            .overrides_mut()
            .pins
            .insert(PITCH.to_string(), eased as f32);
        (target - eased).abs() < 1e-3
    }

    /// The wake heard, for a style that declares [`ARMED`]: its target is 1 while armed and the preset's again after
    /// (the value glides both ways).
    fn arm(&mut self, on: bool) {
        if on == self.armed {
            return;
        }
        self.armed = on;
        if self.driver.style().param_index(ARMED).is_none() {
            return;
        }
        let params = &mut self.driver.overrides_mut().params;
        if on {
            params.insert(ARMED.to_string(), 1.0);
        } else {
            params.remove(ARMED);
        }
    }

    /// The style's colours, faded toward the grey while the mic is off (the targets glide on the driver's spring). A
    /// style whose colours live in its WGSL declares a `mute` param instead, and gets 1 here while the mic is off.
    /// With the mic on, a face wears the mood's palette in its own colour keys ([`tint::overrides`]); the fade wins
    /// over it, so a face asleep is the same grey in every mood.
    fn paint(&mut self, mute: bool, mood: Option<Triad>, theme: Option<([[u8; 3]; 2], OrbState)>) {
        if mute == self.muted && mood == self.tint && theme == self.theme {
            return;
        }
        self.muted = mute;
        self.tint = mood;
        self.theme = theme;
        let style = self.driver.style();
        let overrides = self.driver.overrides_mut();
        if style.param_index(MUTE).is_some() {
            overrides
                .params
                .insert(MUTE.to_string(), if mute { 1.0 } else { 0.0 });
        }
        let colors = &mut overrides.colors;
        colors.clear();
        if mute {
            for c in style.colors {
                let rgb = style
                    .color_target(OrbState::Idle, c.key)
                    .and_then(hex_rgb)
                    .unwrap_or([1.0; 3]);
                colors.insert(c.key.to_string(), muted(rgb));
            }
        } else if let Some((pair, state)) = theme {
            tint::recolor(style, state, pair, colors);
        } else if let Some(palette) = mood {
            for (key, rgb) in tint::overrides(style.id, &palette) {
                colors.insert(key.to_string(), rgb.map(|c| f32::from(c) / 255.0));
            }
        }
    }

    fn set_style(&mut self, style: &'static OrbStyle, state: OrbState, now: f64) {
        self.muted = false;
        self.tint = None;
        self.theme = None;
        self.armed = false;
        let overrides = self.driver.overrides_mut();
        for key in [ARMED, MUTE, "voice_env"] {
            overrides.params.remove(key);
        }
        overrides.colors.clear();
        self.driver.set_style(style, state, now);
    }

    /// One frame on the driver, with the mic-off fade and the onsets laid over it: the envelope follows the mic while
    /// the user speaks and the voice while the agent does, the wake word heard kicks it, and the face is at rest only
    /// once the envelope is.
    fn step(&mut self, inputs: &FaceInputs, now: f64, res: [f32; 2], theme_tint: bool) -> FrameOut {
        let theme = (theme_tint && inputs.audio_enabled).then(|| (inputs.colors, inputs.state()));
        self.paint(!inputs.audio_enabled, inputs.mood, theme);
        let signals = inputs.signals();
        let voice = match inputs.state() {
            OrbState::Listening => signals.input,
            OrbState::Speaking => signals.output,
            OrbState::Idle | OrbState::Thinking => None,
        };
        let armed = inputs.audio_enabled && inputs.phase == Phase::Armed;
        self.arm(armed);
        // Gate the raw voice before the driver's spring. A whisper opens the
        // petals without letting the noise floor flutter their silhouette.
        if self.driver.style().param_index("voice_env").is_some() {
            let raw = if inputs.reduced_motion {
                0.
            } else {
                voice.unwrap_or_default()
            };
            let level = vulpine_gpui_motion::voice_env::shape(raw, 0.035);
            let params = &mut self.driver.overrides_mut().params;
            if let Some(env) = params.get_mut("voice_env") {
                *env = level;
            } else {
                params.insert("voice_env".into(), level);
            }
        }
        let kick = self
            .onsets
            .step(voice.map(f64::from), armed, inputs.reduced_motion, now);
        if self.driver.style().param_index(KICK).is_some() {
            let pins = &mut self.driver.overrides_mut().pins;
            // updated in place after the first frame: no key allocated per frame
            match pins.get_mut(KICK) {
                Some(pin) => *pin = kick,
                None => {
                    pins.insert(KICK.to_string(), kick);
                }
            }
        }
        let pitch_arrived = self.pin_pitch(now, inputs.reduced_motion);
        let trail_rest = self.pin_trail(kick, voice, now, inputs.reduced_motion);
        let shape_rest = self.pin_shape(voice, inputs.state(), now, inputs.reduced_motion);
        // The hover bend, only while no voice moves the face (waiting, thinking), as upstream bends it
        let quiet = matches!(inputs.state(), OrbState::Idle | OrbState::Thinking);
        let style = self.driver.style();
        let hover_rest = crate::hover::pin(
            &mut self.hover,
            style,
            &mut self.driver.overrides_mut().pins,
            now,
            quiet,
            inputs.reduced_motion,
        );
        let mut out = self.driver.step(
            &Step {
                state: inputs.state(),
                signals,
                reduced_motion: inputs.reduced_motion,
                resolution: res,
            },
            now,
        );
        out.settled &=
            self.onsets.at_rest() && pitch_arrived && trail_rest && shape_rest && hover_rest;
        out
    }
}

#[derive(Debug)]
enum Drive {
    Classic(Box<classic::DiscMotion>),
    /// The Iris on its port of the Glyph's `OrbIris.tsx` drive, with the native face's micro-animations.
    Iris(Box<iris::EyeMotion>),
    Style(Box<Styled>),
}

/// Whether a style runs on the registry's driver (every style but the two with drives of their own).
fn on_driver(style: &'static OrbStyle) -> bool {
    !std::ptr::eq(style, CLASSIC) && !std::ptr::eq(style, IRIS)
}

/// The face: one frame's uniforms from [`FaceInputs`], whichever style it wears (see the module docs).
#[derive(Debug)]
pub struct OrbFace {
    theme_tint: bool,
    drive: Drive,
    /// The beckon cue in progress, if any.
    beckon: Beckon,
    /// The delight beat in progress, if any.
    delight: Delight,
    /// The burst accents in progress, if any.
    bursts: Bursts,
    /// The breath at rest, for a style that declares one ([`crate::breath`]).
    breath: crate::breath::IdleBreath,
    /// The last step moved nothing but the look's quiet drift ([`OrbFace::slow_step`]).
    paced: bool,
}

impl OrbFace {
    /// A face for `inputs`' style, at rest on its state at `now` (seconds, the host's clock).
    pub fn new(inputs: &FaceInputs, now: f64) -> OrbFace {
        OrbFace {
            theme_tint: false,
            drive: OrbFace::drive_for(inputs.style, inputs.state(), now),
            beckon: Beckon::new(inputs.beckon),
            delight: Delight::new(inputs.delight),
            bursts: Bursts::default(),
            breath: crate::breath::IdleBreath::default(),
            paced: false,
        }
    }

    fn drive_for(style: &'static OrbStyle, state: OrbState, now: f64) -> Drive {
        if std::ptr::eq(style, CLASSIC) {
            Drive::Classic(Box::default())
        } else if std::ptr::eq(style, IRIS) {
            Drive::Iris(Box::default())
        } else {
            Drive::Style(Box::new(Styled::new(style, state, now)))
        }
    }

    /// The style the face wears now.
    pub fn style(&self) -> &'static OrbStyle {
        match &self.drive {
            Drive::Classic(_) => CLASSIC,
            Drive::Iris(_) => IRIS,
            Drive::Style(s) => s.driver.style(),
        }
    }

    /// Follows a change of style: a registry style to another keeps the driver's clocks (no jump in what they share).
    fn follow(&mut self, style: &'static OrbStyle, state: OrbState, now: f64) {
        if std::ptr::eq(self.style(), style) {
            return;
        }
        match &mut self.drive {
            Drive::Style(s) if on_driver(style) => s.set_style(style, state, now),
            _ => self.drive = OrbFace::drive_for(style, state, now),
        }
    }

    /// The pitch of the voice the host hears, Hz, from the played-reply tap (`None`: unvoiced or silent, the style's
    /// own state pitch governs). Only a style that declares [`PITCH`] reads it (the sand look); the others, the classic
    /// disc and the Iris ignore it. The face eases the value, so a jumpy estimate still glides.
    pub fn set_pitch(&mut self, hz: Option<f64>) {
        if let Drive::Style(s) = &mut self.drive {
            s.pitch.hz = hz;
        }
    }

    /// Where the pointer is over the face, in the stage's own units (the centre 0, the stage's inscribed circle 1, y
    /// up), or `None` when it is off it. A style that declares [`crate::hover::AMOUNT`] (Aura) bends toward it while
    /// the face waits or thinks; the others ignore it. Call it on each pointer move and step the face.
    pub fn set_pointer(&mut self, pointer: Option<[f32; 2]>) {
        if let Drive::Style(s) = &mut self.drive {
            s.hover.point(pointer);
        }
    }

    /// The band energies of the audio the host hears, from the played-reply tap (`bands::estimate`; `None`: no tap or
    /// nothing playing, and the face paints the voice's level and pitch as a voiced spectrum instead). Only the
    /// Spectrogram look reads it; it keeps the loudest of each band across a column of the strip.
    pub fn set_bands(&mut self, bands: Option<[f32; BANDS]>) {
        if let Drive::Style(s) = &mut self.drive {
            s.bands = bands;
        }
    }

    /// Whether the host draws into a float target a P3 window shows (`vulpine_gpui_components::wide_gamut` on, the
    /// scene's format `Rgba16Float`). A style on Opal's palette ([`crate::opal`]) that declares its `wide` param and
    /// its `vulpine` colour gets 1 and the vulpine orange's Display P3 twin pinned, so the orange is the real P3 orange
    /// there and #ff5a00 on an 8-bit surface; the others ignore it. Call it each frame, as `set_pitch`.
    pub fn set_wide_gamut(&mut self, wide: bool) {
        if let Drive::Style(s) = &mut self.drive {
            let style = s.driver.style();
            let overrides = s.driver.overrides_mut();
            if style.param_index(crate::opal::WIDE).is_some() {
                overrides
                    .pins
                    .insert(crate::opal::WIDE.to_string(), if wide { 1.0 } else { 0.0 });
            }
            if style.color_index(crate::opal::ACCENT).is_some() {
                if wide {
                    overrides
                        .color_pins
                        .insert(crate::opal::ACCENT.to_string(), crate::opal::accent(true));
                } else {
                    overrides.color_pins.remove(crate::opal::ACCENT);
                }
            }
        }
    }

    /// The host's Opal coat switch (the Look page's row for the ASCII face). A style that declares
    /// [`crate::opal::COAT`] gets it pinned 1 or 0 at once (no glide); the others ignore it. Call it each frame, as
    /// [`OrbFace::set_wide_gamut`].
    pub fn set_opal_coat(&mut self, on: bool) {
        if let Drive::Style(s) = &mut self.drive {
            let style = s.driver.style();
            if style.param_index(crate::opal::COAT).is_some() {
                s.driver
                    .overrides_mut()
                    .pins
                    .insert(crate::opal::COAT.to_string(), if on { 1.0 } else { 0.0 });
            }
        }
    }

    /// The face wakes behind a shutter (the host composes one, `crate::shutter`): the Iris holds its pupil wide for
    /// `hold` seconds (the shutter's [`crate::shutter::HexShutter::reflex_delay`], until its last ring opens), then
    /// constricts past its pose and settles, a light reflex. The next step starts it; the other styles have no pupil
    /// and ignore it, and so does a face under Reduce Motion.
    pub fn wake(&mut self, now: f64, hold: f64) {
        if let Drive::Iris(motion) = &mut self.drive {
            motion.wake(now, hold);
        }
    }

    /// The Iris's light and ember follow the host's tint pair (`FaceInputs::colors`, a mood's pair) when `on`, easing
    /// over 300 ms under the shared mic-off fade; off (the default), it wears its own steady palette, as the web Iris
    /// does at a steady mood. A host that sends a mood's pair turns it on. The classic disc always draws the pair and
    /// the registry's styles their own palettes, so they ignore it.
    pub fn tint_follows(&mut self, on: bool) {
        if let Drive::Iris(motion) = &mut self.drive {
            motion.tint_follows(on);
        }
    }

    /// Let the current theme pair retouch the registry's colour targets.
    /// Dedicated drivers and baked colours are graded by the optical pass.
    pub fn set_theme_tint(&mut self, on: bool) {
        self.theme_tint = on;
    }

    /// The host's "breathe at rest" switch (off by default). On, a style that declares [`crate::breath::BREATH`]
    /// breathes while the face rests idle with the mic on and no Reduce Motion, one frame a step; the host draws again
    /// at [`OrbFace::next_step`].
    pub fn set_breathing(&mut self, on: bool) {
        self.breath.set(on);
    }

    /// When the face's next breath at rest is due (the host's clock), after a step that rested breathing; `None` when
    /// it asks for nothing (moving, or resting still).
    pub fn next_step(&self) -> Option<f64> {
        self.breath.next()
    }

    /// Fires a burst accent at `now` (a verb landed, an onset worth a flare). The delight beat fires its own. Under
    /// Reduce Motion none is drawn.
    ///
    /// The host must request a frame after firing: a resting face asks for none, so a fired pop is not drawn until the
    /// host's next frame (the delight beat needs no call, its ask already wakes the face).
    pub fn burst(&mut self, kind: BurstKind, now: f64) {
        self.bursts.fire(kind, now);
    }

    /// The burst block to draw over the face after [`OrbFace::step`] at `now` (`crate::render::BurstPass`), or `None`
    /// when no burst is in progress.
    pub fn burst_block(&self, now: f64) -> Option<[f32; BURST_FLOATS]> {
        self.bursts.block(now)
    }

    /// After [`OrbFace::step`], `Some(seconds)` when the face is not at rest but all that moves is slow drift that
    /// reads the same on a slower clock (the Iris's ember, the classic disc's flow, in a quiet room): a host may draw
    /// its next frame that much later (a timer) in place of the next display frame. `None`: every frame, or none at
    /// rest. The step is the look's own ([`crate::quiet`]).
    pub fn slow_step(&self) -> Option<f64> {
        self.paced
            .then(|| crate::quiet::step_for(self.style()))
            .flatten()
    }

    /// Whether all that moved in the last step was the look's quiet drift, whether or not the look declares a quiet
    /// step (a test judges a step it might declare from it).
    pub fn drifting(&self) -> bool {
        self.paced
    }

    /// One frame at `now` (seconds; it should not go backwards) on a `res`-pixel target: the uniforms and whether the
    /// face is at rest (a host then stops asking for frames until its inputs change).
    pub fn step(&mut self, inputs: &FaceInputs, now: f64, res: [f32; 2]) -> FrameOut {
        // A beckon draws the resting face attentive (armed) with its nods as the input level; the host's inputs are not
        // changed, and every other phase and the mic off are drawn as asked.
        let cue = self.beckon.step(
            inputs.beckon,
            inputs.phase,
            inputs.audio_enabled,
            inputs.reduced_motion,
            now,
        );
        // A delight beat draws the face speaking with its bounces as the voice level and the tint pair warmed; a beckon
        // asked at the same moment wins (its tracker is stepped either way, so neither ask is kept for later).
        let beat = self.delight.step(
            inputs.delight,
            inputs.phase,
            inputs.audio_enabled,
            inputs.reduced_motion,
            now,
        );
        let drawn = match (cue, beat) {
            (Some(cue), _) => Some(FaceInputs {
                phase: Phase::Armed,
                input: cue.level,
                ..*inputs
            }),
            (None, Some(beat)) => Some(FaceInputs {
                phase: beat.phase(),
                output: beat.level,
                colors: beat.colors(inputs.colors),
                ..*inputs
            }),
            (None, None) => None,
        };
        let inputs = drawn.as_ref().unwrap_or(inputs);
        self.follow(inputs.style, inputs.state(), now);
        let mut out = self.drive_step(inputs, now, res);
        out.settled &= cue.is_none() && beat.is_none();
        // A delight beat fires the triple burst; the face is not at rest while a burst plays.
        out.settled &= !self.bursts.step(&self.delight, inputs.reduced_motion, now);
        // Nothing but the look's quiet drift moved (no cue, no beat, no burst: each of those clears `settled` above and
        // needs every frame): the Iris's ember, the classic disc's flow.
        self.paced = !out.settled
            && cue.is_none()
            && beat.is_none()
            && self.bursts.block(now).is_none()
            && match &self.drive {
                Drive::Iris(motion) => motion.paced(),
                Drive::Classic(motion) => motion.drifting(),
                Drive::Style(_) => false,
            };
        // Whether the face is a still, the same for every style (a style may draw its still face from it).
        out.uniforms.set_still(inputs.reduced_motion);
        // Classic and Iris already implement their own small-display treatment.
        out.uniforms
            .set_small(inputs.small && on_driver(inputs.style));
        // At rest in the idle state with the mic on, a style that declares a breath breathes on its step.
        let resting = out.settled
            && inputs.audio_enabled
            && !inputs.reduced_motion
            && inputs.state() == OrbState::Idle;
        self.breath
            .after_step(self.style(), &mut out.uniforms, resting, now);
        out
    }

    fn drive_step(&mut self, inputs: &FaceInputs, now: f64, res: [f32; 2]) -> FrameOut {
        match &mut self.drive {
            Drive::Classic(motion) => {
                let (uniforms, settled) = motion.step(inputs, now, res);
                FrameOut { uniforms, settled }
            }
            Drive::Iris(motion) => {
                let (uniforms, settled) = motion.step(inputs, now, res);
                FrameOut { uniforms, settled }
            }
            Drive::Style(s) => s.step(inputs, now, res, self.theme_tint),
        }
    }
}

#[cfg(test)]
#[path = "face_tests.rs"]
mod tests;

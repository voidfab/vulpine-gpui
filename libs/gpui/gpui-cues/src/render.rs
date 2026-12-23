//! Rendering: one cue of a theme, at one emphasis, for one play, to samples. The press and its release (90 ms later)
//! are arranged for the emphasis, bent by the emphasis's shape and the play's strike, each layer swelling in along a
//! straight line and falling away exponentially, then mixed with a faint send into the small shared room, gained up,
//! cut below 40 Hz and soft-clipped (cuelume's src/audio/render.ts and output.ts, plus the strike sound.mjs leaves
//! out).
//!
//! A straight swell is heard from its first moment; an exponential one stays silent for most of its length and then
//! jumps in, heard as a late second hit.

use vulpine_gpui_audio_io::loudness::loudest;

use crate::cue::{Cue, Emphasis};
use crate::dsp::{self, seed_of, Coefficients, Rng, FLAT_Q, ROOM_SECONDS, ROOM_SEEDS};
use crate::theme::{Filter, Layer, Recipe, SoundTheme, Source, Variation};

/// The output stage's gain into the soft clip.
const OUTPUT_GAIN: f64 = 5.8;
/// Where the soft clip starts; no single cue reaches it, however hard it is struck.
pub const CLIP_KNEE: f64 = 0.7;
/// Below this nothing is heard, but deep notes would still spend headroom on it.
const SUBSONIC_HZ: f64 = 40.0;
/// How much of every cue reaches the room: about 22 dB down, felt rather than heard.
const ROOM_SEND: f64 = 0.08;
/// A source sounds this long past its ring.
const SOURCE_STOP_PADDING: f64 = 0.05;
/// A layer's ring is the time it takes to fall this far.
const DECAY_DB: f64 = 60.0;
/// A gesture lets go this long after it presses (cuelume measured 85 to 95 ms on a real switch).
pub const RELEASE_GAP: f64 = 0.09;
/// How long the ear sums a short sound into one loudness: a cue's level is its loudest 100 ms, K-weighted, as cuelume
/// level-matches its themes (`vulpine_gpui_audio_io::loudness::loudest`).
pub const LEVEL_WINDOW_SECONDS: f64 = 0.1;
/// Layers centred at or above this are the bright ones an emphasis leans on.
const BRIGHT_HZ: f64 = 2500.0;
/// Within one strike, each layer's ring length moves by up to this: the same object, a slightly different hit.
pub const DECAY_JITTER: f64 = 0.1;
/// And each tone's pitch by up to this, about 9 cents: an object's modes never sit exactly the same twice.
pub const MODE_JITTER: f64 = 0.005;
/// The cues whose glides run backwards going back, so they fall.
const REVERSIBLE: [Cue; 3] = [Cue::Navigate, Cue::Toggle, Cue::Count];
/// Noise filters glide in steps of this many samples.
const FILTER_STEP: usize = 32;
/// Mixed into a layer's noise position to seed its grain's dither.
const GRAIN_SEED: u32 = 0x9e37_79b9;

/// Which part of a gesture a play sounds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Part {
    Press,
    Release,
    /// The press, then the release RELEASE_GAP later: what one play of a cue is.
    #[default]
    Both,
}

impl Part {
    pub const fn name(self) -> &'static str {
        match self {
            Part::Press => "press",
            Part::Release => "release",
            Part::Both => "both",
        }
    }
}

/// One play of a cue: its emphasis, the part of the gesture, the seed that decides its noise and strike, whether it
/// varies (`exact` renders the recipe as written, the way cuelume's offline renderer does) and whether it goes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Play {
    pub emphasis: Emphasis,
    pub part: Part,
    pub seed: u32,
    pub vary: bool,
    /// Going back: navigate, toggle and count play their glides backwards, so they fall (switching off, a page back,
    /// counting down).
    pub back: bool,
}

impl Play {
    /// The whole gesture at `emphasis`, seed 0, varying as its recipe allows.
    pub const fn new(emphasis: Emphasis) -> Self {
        Play {
            emphasis,
            part: Part::Both,
            seed: 0,
            vary: true,
            back: false,
        }
    }

    pub const fn seed(self, seed: u32) -> Self {
        Play { seed, ..self }
    }

    /// No strike and no jitter: the recipe exactly as written.
    pub const fn exact(self) -> Self {
        Play {
            vary: false,
            ..self
        }
    }

    pub const fn part(self, part: Part) -> Self {
        Play { part, ..self }
    }

    /// The play going back (see [`Play::back`]).
    pub const fn back(self) -> Self {
        Play { back: true, ..self }
    }
}

impl Default for Play {
    fn default() -> Self {
        Play::new(Emphasis::Normal)
    }
}

/// How an emphasis bends a cue. Every factor is clamped, so a cue always stays itself.
#[derive(Clone, Copy, Debug)]
struct Shape {
    pitch: f64,
    level: f64,
    length: f64,
    bright: f64,
}

impl Shape {
    const fn of(emphasis: Emphasis) -> Shape {
        match emphasis {
            Emphasis::Subtle => Shape {
                pitch: 1.0,
                level: 0.8,
                length: 0.85,
                bright: 0.75,
            },
            Emphasis::Normal => Shape {
                pitch: 1.0,
                level: 1.0,
                length: 1.0,
                bright: 1.0,
            },
            Emphasis::Strong => Shape {
                pitch: 0.98,
                level: 1.08,
                length: 1.2,
                bright: 1.1,
            },
        }
    }
}

/// One play's strike: how high the object sounds and how hard it was hit. Every layer shares it, so a harder strike
/// is louder and brighter at once, as a real one is.
#[derive(Clone, Copy, Debug)]
struct Strike {
    pitch: f64,
    force: f64,
}

const STEADY: Strike = Strike {
    pitch: 1.0,
    force: 1.0,
};

/// A copy of `layer` bent by the emphasis's shape and the play's strike. A recipe that varies also moves each
/// layer's ring and each tone's modes a little on its own; a harder strike raises a noise layer's filter with its
/// level.
fn shaped(
    layer: &Layer,
    shape: Shape,
    strike: Strike,
    vary: Option<Variation>,
    walk: f64,
    reverse: bool,
    random: &mut Rng,
) -> Layer {
    let frequency = layer.frequency();
    let pitch_factor = shape.pitch.clamp(0.75, 1.25);
    let bright = if frequency >= BRIGHT_HZ {
        shape.bright
    } else {
        1.0
    };
    let gain = (shape.level * bright).clamp(0.0, 1.5);
    let length = shape.length.clamp(0.6, 1.6);
    let tune = match layer.source {
        Source::Tone { .. } if vary.is_some() => random.nudge(MODE_JITTER),
        Source::Tone { .. } => 1.0,
        Source::Noise { .. } => strike.force,
    };
    let note = if layer.note { walk } else { 1.0 };
    let pitch = pitch_factor * strike.pitch * tune * note;
    let jitter = if vary.is_some() {
        random.nudge(DECAY_JITTER)
    } else {
        1.0
    };
    // going back, a glide starts where it would have ended, and a contour moves the other way
    let (from, to) = match layer.glide_to {
        Some(to) if reverse => (to, Some(frequency)),
        glide => (frequency, glide),
    };
    let contour = if reverse {
        layer
            .contour
            .iter()
            .map(|&(t, ratio)| (t, 1.0 / ratio))
            .collect()
    } else {
        layer.contour.clone()
    };
    Layer {
        source: layer.with_frequency(from * pitch),
        glide_to: to.map(|to| to * pitch),
        peak: layer.peak * gain * strike.force,
        decay: layer.decay * length * jitter,
        contour,
        ..layer.clone()
    }
}

/// The layers one play sounds, in order: the press arranged for the emphasis, then the release.
fn layers_for(theme: &SoundTheme, cue: Cue, play: &Play) -> Vec<Layer> {
    let recipe = theme.recipe(cue);
    let shape = Shape::of(play.emphasis);
    let walk = 2f64.powf(recipe.walk.first().copied().unwrap_or(0.0) / 12.0);
    let vary = if play.vary { recipe.vary } else { None };
    let reverse = play.back && REVERSIBLE.contains(&cue);
    let mut random = Rng::new(seed_of(&format!(
        "{}.{cue}.{}.{}.{}.strike",
        theme.name(),
        play.emphasis,
        play.part.name(),
        play.seed
    )));
    let strike = match vary {
        Some(vary) => Strike {
            pitch: random.nudge(vary.pitch),
            force: random.nudge(vary.level),
        },
        None => STEADY,
    };
    let mut parts: Vec<(&[Layer], f64)> = Vec::new();
    if play.part != Part::Release {
        parts.push((&recipe.layers, 0.0));
    }
    if play.part != Part::Press && !recipe.release.is_empty() {
        let delay = if play.part == Part::Both {
            RELEASE_GAP
        } else {
            0.0
        };
        parts.push((&recipe.release, delay));
    }
    let mut out = Vec::new();
    for (layers, delay) in parts {
        for layer in layers.iter().filter(|layer| layer.from <= play.emphasis) {
            let mut bent = shaped(layer, shape, strike, vary, walk, reverse, &mut random);
            bent.offset += delay;
            out.push(bent);
        }
    }
    out
}

/// A layer's fall time constant: the decay is the time to fall 60 dB.
fn fall_time(decay: f64) -> f64 {
    decay / ((DECAY_DB / 20.0) * std::f64::consts::LN_10)
}

/// The swell along a straight line to the peak, then the exponential fall.
fn envelope(layer: &Layer, fall: f64, t: f64) -> f64 {
    if t < 0.0 {
        0.0
    } else if t < layer.attack {
        (layer.peak * t) / layer.attack
    } else {
        layer.peak * ((layer.attack - t) / fall).exp()
    }
}

/// The pitch at `t`: along its contour, held, or gliding exponentially to `glide_to` over the glide time.
fn pitch_at(layer: &Layer, from: f64, t: f64) -> f64 {
    if !layer.contour.is_empty() {
        return from * contour_ratio(&layer.contour, t);
    }
    let Some(to) = layer.glide_to else {
        return from;
    };
    let time = layer.glide_time.unwrap_or(layer.attack + layer.decay);
    if t <= 0.0 {
        from
    } else if t >= time {
        to
    } else {
        from * (to / from).powf(t / time)
    }
}

/// A contour's ratio at `t`: the first point's before it, moving exponentially between points, the last point's after.
fn contour_ratio(points: &[(f64, f64)], t: f64) -> f64 {
    let (first_time, first_ratio) = points[0];
    if t <= first_time {
        return first_ratio;
    }
    for pair in points.windows(2) {
        let ((t0, r0), (t1, r1)) = (pair[0], pair[1]);
        if t <= t1 {
            if t1 <= t0 {
                return r1;
            }
            return r0 * (r1 / r0).powf((t - t0) / (t1 - t0));
        }
    }
    points[points.len() - 1].1
}

/// Renders cues of any theme at one sample rate. It holds what every render at that rate shares (the noise, the
/// room's two channels and the subsonic cut), so a caller rendering many cues makes one.
#[derive(Clone, Debug)]
pub struct Renderer {
    sample_rate: u32,
    noise: Vec<f32>,
    rooms: [Vec<f64>; 2],
    subsonic: Coefficients,
}

impl Renderer {
    /// # Panics
    ///
    /// Under 8 kHz: no cue is meant for a rate that low.
    pub fn new(sample_rate: u32) -> Self {
        assert!(
            sample_rate >= 8_000,
            "vulpine-gpui-cues renders at 8 kHz or above, not {sample_rate} Hz"
        );
        let rate = f64::from(sample_rate);
        Renderer {
            sample_rate,
            noise: dsp::noise(rate),
            rooms: ROOM_SEEDS.map(|seed| dsp::room(rate, seed)),
            subsonic: dsp::biquad(Filter::Highpass, SUBSONIC_HZ, FLAT_Q, rate),
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The layers one play sounds, shaped and struck, with their start times: what [`Renderer::render`] renders.
    pub fn layers(&self, theme: &SoundTheme, cue: Cue, play: &Play) -> Vec<Layer> {
        layers_for(theme, cue, play)
    }

    /// One play, one channel (the room's first): what an app plays mono.
    pub fn render(&self, theme: &SoundTheme, cue: Cue, play: &Play) -> Vec<f32> {
        let dry = self.dry(theme, cue, play);
        self.finish(&dry, theme.recipe(cue), play, 0)
    }

    /// One play in stereo: the same sound through the room's two channels.
    pub fn render_stereo(&self, theme: &SoundTheme, cue: Cue, play: &Play) -> [Vec<f32>; 2] {
        let dry = self.dry(theme, cue, play);
        let recipe = theme.recipe(cue);
        [
            self.finish(&dry, recipe, play, 0),
            self.finish(&dry, recipe, play, 1),
        ]
    }

    /// A cue's level: its K-weighted loudness over its loudest [`LEVEL_WINDOW_SECONDS`] (vulpine-gpui-audio-io's
    /// `loudness::loudest`) averaged as power over `takes` exact plays (seeds 0 on), since one take of noise can sit
    /// 2 dB off. How a theme is level-matched to another.
    pub fn level(&self, theme: &SoundTheme, cue: Cue, emphasis: Emphasis, takes: u32) -> f64 {
        let takes = takes.max(1);
        let power: f64 = (0..takes)
            .map(|seed| {
                let samples = self.render(theme, cue, &Play::new(emphasis).seed(seed).exact());
                10f64.powf(loudest(&samples, self.sample_rate, LEVEL_WINDOW_SECONDS) / 10.0)
            })
            .sum();
        10.0 * (power / f64::from(takes)).log10()
    }

    fn dry(&self, theme: &SoundTheme, cue: Cue, play: &Play) -> Vec<f64> {
        let layers = layers_for(theme, cue, play);
        if layers.is_empty() {
            return Vec::new();
        }
        let rate = f64::from(self.sample_rate);
        let end = layers
            .iter()
            .map(|layer| layer.offset + layer.attack + layer.decay + SOURCE_STOP_PADDING)
            .fold(f64::NEG_INFINITY, f64::max)
            + ROOM_SECONDS
            + 0.05;
        let mut dry = vec![0.0; (end * rate).ceil() as usize];
        let mut random = Rng::new(seed_of(&format!(
            "{}.{cue}.{}.{}.{}",
            theme.name(),
            play.emphasis,
            play.part.name(),
            play.seed
        )));
        for layer in &layers {
            self.add_layer(&mut dry, layer, &mut random);
        }
        dry
    }

    fn add_layer(&self, out: &mut [f64], layer: &Layer, random: &mut Rng) {
        let rate = f64::from(self.sample_rate);
        let start = (layer.offset * rate).round() as usize;
        let count = ((layer.attack + layer.decay + SOURCE_STOP_PADDING) * rate).round() as usize;
        let from = layer.frequency();
        let noise_from = (random.next_f64() * self.noise.len() as f64).floor() as usize;
        // grain's dither draws from its own stream, so a theme without grain renders as it always has
        let mut dither = Rng::new((noise_from as u32) ^ GRAIN_SEED);
        let pulse = |t: f64| layer.pulse.map_or(1.0, |pulse| pulse.gain(t));
        let fall = fall_time(layer.decay);
        let start = start.min(out.len());
        let span = count.min(out.len() - start);
        let out = &mut out[start..start + span];
        match layer.source {
            Source::Tone { detune, .. } => {
                let detune = if detune == 0.0 {
                    1.0
                } else {
                    2f64.powf(detune / 1200.0)
                };
                let mut phase = 0.0;
                for (i, sample) in out.iter_mut().enumerate() {
                    let t = i as f64 / rate;
                    phase +=
                        (2.0 * std::f64::consts::PI * pitch_at(layer, from, t) * detune) / rate;
                    let wave = match layer.grain {
                        Some(grain) => {
                            grain.hold(phase.sin(), (dither.next_f64(), dither.next_f64()))
                        }
                        None => phase.sin(),
                    };
                    *sample += envelope(layer, fall, t) * pulse(t) * wave;
                }
            }
            Source::Noise { filter, q, .. } => {
                let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
                let mut k = [0.0; 5];
                for (i, sample) in out.iter_mut().enumerate() {
                    let t = i as f64 / rate;
                    if i % FILTER_STEP == 0 {
                        k = dsp::biquad(filter, pitch_at(layer, from, t), q, rate);
                    }
                    let x = f64::from(self.noise[(noise_from + i) % self.noise.len()]);
                    let y = k[0] * x + k[1] * x1 + k[2] * x2 - k[3] * y1 - k[4] * y2;
                    (x2, x1, y2, y1) = (x1, x, y1, y);
                    *sample += envelope(layer, fall, t) * pulse(t) * y;
                }
            }
        }
    }

    fn finish(&self, dry: &[f64], recipe: &Recipe, play: &Play, channel: usize) -> Vec<f32> {
        if dry.is_empty() {
            return Vec::new();
        }
        // the trim bakes a designed level in (`Recipe::trim_db`); none in a built-in theme
        let gain = recipe.master_gain * recipe.trim_gain(play.emphasis, play.back) * OUTPUT_GAIN;
        let send = ROOM_SEND * recipe.room;
        let wet = dsp::convolve(dry, &self.rooms[channel]);
        let mixed: Vec<f64> = dry
            .iter()
            .zip(&wet)
            .map(|(dry, wet)| (dry + wet * send) * gain)
            .collect();
        dsp::filter(&mixed, &self.subsonic)
            .into_iter()
            .map(|level| dsp::soft_clip(level, CLIP_KNEE) as f32)
            .collect()
    }
}

/// One play of `cue` in `theme` at `emphasis`, varied by `seed` as its recipe allows, mono, at `sample_rate`.
/// A caller rendering many cues makes one [`Renderer`] instead.
pub fn render(
    cue: Cue,
    emphasis: Emphasis,
    theme: &SoundTheme,
    seed: u32,
    sample_rate: u32,
) -> Vec<f32> {
    Renderer::new(sample_rate).render(theme, cue, &Play::new(emphasis).seed(seed))
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;

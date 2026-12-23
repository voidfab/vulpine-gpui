//! Themes as data: a theme is one JSON file holding a recipe for each of the fourteen cues. A recipe is a master gain,
//! layers (one tone or one burst of filtered noise each, shaped by a swell and an exponential fall), how strongly it
//! rings into the shared room and how much each play may vary. The four built-in themes are cuelume's (MIT,
//! `LICENSE-cuelume`); a person's own theme is the same shape, read by [`SoundTheme::from_json`].

use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;

use crate::cue::{Cue, Emphasis};

/// The longest a layer may last, offset and ring included: a cue is a short sound, and a theme file cannot ask for a
/// buffer the size of a song.
pub const MAX_LAYER_SECONDS: f64 = 10.0;
/// The most layers (press and release together) one recipe may hold.
pub const MAX_LAYERS: usize = 64;
/// The most a play may vary its pitch or level, as a fraction.
pub const MAX_VARY: f64 = 0.5;
/// The most a recipe's master gain may be: about 6 dB over the loudest built-in cue (mech's 0.964), so a person's theme
/// can be louder than cuelume's but never drives the output stage far past its knee.
pub const MAX_MASTER_GAIN: f64 = 2.0;
/// The most a layer's peak may be: full scale.
pub const MAX_PEAK: f64 = 1.0;
/// How far a lowpass or highpass Q, in dB, may lean from flat: past it a corner rings as a whistle (built-in themes use
/// -3 to 0.9). A bandpass Q is linear and its peak gain is one whatever the Q, so it has no upper bound.
pub const MAX_Q_DB: f64 = 40.0;
/// No frequency above the top of hearing.
pub const MAX_FREQUENCY: f64 = 20_000.0;
/// The most points a pitch contour may hold.
pub const MAX_CONTOUR_POINTS: usize = 16;
/// The most levels grain may hold a wave to (8 bits); two is the fewest (a square).
pub const MAX_GRAIN_LEVELS: u32 = 256;
/// The fastest a pulse may gate a layer: past about 100 a second the gating is heard as a tone of its own.
pub const MAX_PULSE_HZ: f64 = 100.0;
/// The most a recipe's level trim may lean a play, in dB either way (a trim is a designed level baked in, not a volume
/// knob: past 40 dB a cue is either inaudible or far past its knee).
pub const MAX_TRIM_DB: f64 = 40.0;

/// A noise layer's filter. Web Audio's reading of Q holds: a bandpass Q is linear, a lowpass or highpass Q is in dB.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Filter {
    Lowpass,
    Highpass,
    Bandpass,
}

impl Filter {
    pub const fn name(self) -> &'static str {
        match self {
            Filter::Lowpass => "lowpass",
            Filter::Highpass => "highpass",
            Filter::Bandpass => "bandpass",
        }
    }
}

/// What a layer sounds: a sine, or white noise through one filter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// A sine at `frequency` Hz, moved by `detune` cents.
    Tone { frequency: f64, detune: f64 },
    /// Noise through `filter` centred (or cornered) at `frequency` Hz with quality `q`.
    Noise {
        filter: Filter,
        frequency: f64,
        q: f64,
    },
}

/// A tone's wave held to `levels` evenly spaced values before its envelope, so the grain keeps its place against the
/// sound as it falls. Plain, the rounding adds odd harmonics (the steps of a few inks); `dither` adds a little noise
/// before rounding, so the steps become a fine noise that rides the sound and dies with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToneGrain {
    /// How many values, 2 at least (fewer are taken as 2).
    pub levels: u32,
    pub dither: bool,
}

impl ToneGrain {
    /// `wave` (within -1 to 1) held to the grain's levels; `noise` is two draws in [0, 1) for the dither.
    pub(crate) fn hold(self, wave: f64, noise: (f64, f64)) -> f64 {
        let step = 2.0 / f64::from(self.levels.max(2) - 1);
        let dither = if self.dither {
            (noise.0 - noise.1) * step
        } else {
            0.0
        };
        (((wave + 1.0 + dither) / step).round() * step - 1.0).clamp(-1.0, 1.0)
    }
}

/// The level gated at `rate` times a second, `depth` deep: each gate a smooth swell and fall, starting open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stutter {
    pub rate: f64,
    pub depth: f64,
}

impl Stutter {
    /// The gain at `t` seconds into the layer.
    pub(crate) fn gain(self, t: f64) -> f64 {
        let open = 0.5 + 0.5 * (2.0 * std::f64::consts::PI * self.rate * t).cos();
        1.0 - self.depth * (1.0 - open * open)
    }
}

/// One layer of a recipe.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub source: Source,
    /// Seconds after the trigger that the layer starts.
    pub offset: f64,
    /// The straight swell to `peak`, in seconds.
    pub attack: f64,
    /// The seconds the layer takes to fall 60 dB once the swell ends.
    pub decay: f64,
    /// The level reached at the end of the swell.
    pub peak: f64,
    /// If set, the pitch (a tone's frequency, a noise layer's filter) glides here, exponentially.
    pub glide_to: Option<f64>,
    /// How long the glide takes; unset, attack plus decay.
    pub glide_time: Option<f64>,
    /// The lowest emphasis that plays the layer (`Subtle`: every emphasis).
    pub from: Emphasis,
    /// For `count`: the layer lasts as long as the count.
    pub stretch: bool,
    /// A pitched note: it moves with the cue's walk.
    pub note: bool,
    /// The pitch moving through points, `(seconds, ratio to the starting pitch)`: between two points it moves
    /// exponentially, before the first and after the last it holds. A rise then a fall is a call; one glide cannot
    /// make it. Empty: no contour (a layer has a contour or a glide, never both).
    pub contour: Vec<(f64, f64)>,
    /// A tone's wave held to a few levels (see [`ToneGrain`]).
    pub grain: Option<ToneGrain>,
    /// The level gated at a rate (see [`Stutter`]).
    pub pulse: Option<Stutter>,
}

impl Layer {
    /// The layer's starting pitch: a tone's frequency or a noise layer's filter frequency.
    pub fn frequency(&self) -> f64 {
        match self.source {
            Source::Tone { frequency, .. } | Source::Noise { frequency, .. } => frequency,
        }
    }

    pub(crate) fn with_frequency(&self, frequency: f64) -> Source {
        match self.source {
            Source::Tone { detune, .. } => Source::Tone { frequency, detune },
            Source::Noise { filter, q, .. } => Source::Noise {
                filter,
                frequency,
                q,
            },
        }
    }
}

/// Per-play randomness, as fractions: a play's strike moves every layer's pitch and level by up to these.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Variation {
    pub pitch: f64,
    pub level: f64,
}

/// One cue's sound in one theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub master_gain: f64,
    pub layers: Vec<Layer>,
    /// How strongly the cue rings into the shared room, as a multiple of every cue's faint send.
    pub room: f64,
    /// Per-play variation; `None` plays exactly the same every time.
    pub vary: Option<Variation>,
    /// What the gesture sounds like as it lets go; a play of the whole gesture starts it 90 ms after the press.
    pub release: Vec<Layer>,
    /// Semitones the cue's note layers step through on quick repeats; a single play sounds the first.
    pub walk: Vec<f64>,
    /// The level trim per emphasis and direction, in dB (`trim_db[emphasis][back as usize]`): what bakes a usage map's
    /// designed level into the theme, so an app that plays the samples as rendered plays them at the level they were
    /// designed for (the `levels` example writes it). All zero: the recipe as written.
    pub trim_db: [[f64; 2]; 3],
}

impl Recipe {
    /// The trim's gain for one play: `10^(dB/20)` of the emphasis's (and direction's) trim.
    pub fn trim_gain(&self, emphasis: Emphasis, back: bool) -> f64 {
        10f64.powf(self.trim_db[emphasis as usize][usize::from(back)] / 20.0)
    }
}

/// A finished material for the fourteen cues.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundTheme {
    name: String,
    about: String,
    recipes: Vec<Recipe>,
}

/// Why a theme file was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum ThemeError {
    /// Not JSON, or a field the format does not know (a typo is named, never ignored).
    Json(String),
    /// The theme leaves a cue out: every theme carries all fourteen.
    MissingCue(Cue),
    /// A cue name the palette does not have.
    UnknownCue(String),
    /// A recipe-level rule, named with its cue.
    Recipe { cue: Cue, problem: String },
    /// A layer rule, named with its cue and the layer's place (`layers[2]`, `release[0]`).
    Layer {
        cue: Cue,
        layer: String,
        problem: String,
    },
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ThemeError::Json(message) => write!(f, "not a theme file: {message}"),
            ThemeError::MissingCue(cue) => write!(
                f,
                "the theme has no {cue}: every theme carries all fourteen cues"
            ),
            ThemeError::UnknownCue(name) => write!(f, "{name:?} is not a cue"),
            ThemeError::Recipe { cue, problem } => write!(f, "{cue}: {problem}"),
            ThemeError::Layer {
                cue,
                layer,
                problem,
            } => write!(f, "{cue} {layer}: {problem}"),
        }
    }
}

impl std::error::Error for ThemeError {}

const BUILTIN: [(&str, &str); 4] = [
    ("default", include_str!("../themes/default.json")),
    ("bubble", include_str!("../themes/bubble.json")),
    ("mech", include_str!("../themes/mech.json")),
    ("press", include_str!("../themes/press.json")),
];

impl SoundTheme {
    /// The built-in themes' names: cuelume's default palette, then bubble, mech and press.
    pub const BUILTIN: [&'static str; 4] = ["default", "bubble", "mech", "press"];

    /// A built-in theme by name.
    pub fn builtin(name: &str) -> Option<SoundTheme> {
        let (_, text) = BUILTIN.iter().find(|(builtin, _)| *builtin == name)?;
        Some(SoundTheme::from_json(text).expect("the built-in themes parse (tests/themes.rs)"))
    }

    /// The default palette: glass, wood and air.
    pub fn default_palette() -> SoundTheme {
        SoundTheme::builtin("default").expect("the default theme is built in")
    }

    /// Contact Call (`themes/contact-call.json`), the direction picked for vulpine's own interface sounds:
    /// fox-call shapes on a 220 Hz root, high pips over speech and middle-register calls only when nothing
    /// speaks, each play's usage-map level baked in (`trimDb`). Not one of [`SoundTheme::BUILTIN`]: those are cuelume's
    /// four, held to its renderer and its palette; this one is held by `tests/contact_call.rs` and `tests/directions.rs`.
    pub fn contact_call() -> SoundTheme {
        SoundTheme::from_json(include_str!("../themes/contact-call.json"))
            .expect("Contact Call parses (tests/contact_call.rs)")
    }

    /// Reads a theme file. Unknown fields, a missing cue and every out-of-range value are refused with the cue and
    /// layer they belong to.
    pub fn from_json(text: &str) -> Result<SoundTheme, ThemeError> {
        let data: ThemeData =
            serde_json::from_str(text).map_err(|e| ThemeError::Json(e.to_string()))?;
        if let Some(unknown) = data.cues.keys().find(|name| Cue::from_name(name).is_none()) {
            return Err(ThemeError::UnknownCue(unknown.clone()));
        }
        let mut recipes = Vec::with_capacity(Cue::ALL.len());
        for cue in Cue::ALL {
            let recipe = data
                .cues
                .get(cue.name())
                .ok_or(ThemeError::MissingCue(cue))?;
            recipes.push(recipe.to_recipe(cue)?);
        }
        Ok(SoundTheme {
            name: data.name,
            about: data.about,
            recipes,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The theme file's one-line description.
    pub fn about(&self) -> &str {
        &self.about
    }

    pub fn recipe(&self, cue: Cue) -> &Recipe {
        &self.recipes[cue.index()]
    }
}

#[cfg(test)]
impl SoundTheme {
    /// Every recipe's master gain set to `gain`, past what the loader takes: what the output stage must still hold.
    pub(crate) fn with_master_gain(mut self, gain: f64) -> SoundTheme {
        for recipe in &mut self.recipes {
            recipe.master_gain = gain;
        }
        self
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeData {
    name: String,
    #[serde(default)]
    about: String,
    /// Where the theme came from and under what licence; kept in the file, not read.
    #[serde(default)]
    #[allow(dead_code)]
    source: String,
    cues: BTreeMap<String, RecipeData>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RecipeData {
    master_gain: f64,
    layers: Vec<LayerData>,
    room: Option<f64>,
    vary: Option<VaryData>,
    #[serde(default)]
    release: Vec<LayerData>,
    #[serde(default)]
    walk: Vec<f64>,
    /// `{"normal": -3.5, "normalBack": -3.1, "subtle": ...}`: the level trim per emphasis, and per emphasis going back.
    #[serde(default)]
    trim_db: BTreeMap<String, f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VaryData {
    pitch: f64,
    level: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct LayerData {
    kind: String,
    waveform: Option<String>,
    frequency: Option<f64>,
    detune: Option<f64>,
    filter_type: Option<String>,
    filter_frequency: Option<f64>,
    #[serde(rename = "filterQ")]
    filter_q: Option<f64>,
    glide_to: Option<f64>,
    glide_time: Option<f64>,
    offset: Option<f64>,
    attack: f64,
    decay: f64,
    peak: f64,
    from: Option<String>,
    stretch: Option<bool>,
    note: Option<bool>,
    contour: Option<Vec<[f64; 2]>>,
    grain: Option<GrainData>,
    pulse: Option<PulseData>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GrainData {
    levels: u32,
    dither: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PulseData {
    rate: f64,
    depth: Option<f64>,
}

fn finite(value: f64, what: &str) -> Result<f64, String> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(format!("{what} is not a finite number"))
    }
}

fn at_least(value: f64, low: f64, what: &str) -> Result<f64, String> {
    if finite(value, what)? < low {
        return Err(format!("{what} {value} is below {low}"));
    }
    Ok(value)
}

fn positive(value: f64, what: &str) -> Result<f64, String> {
    if finite(value, what)? <= 0.0 {
        return Err(format!("{what} {value} must be above 0"));
    }
    Ok(value)
}

fn within(value: f64, low: f64, high: f64, what: &str) -> Result<f64, String> {
    if !(low..=high).contains(&finite(value, what)?) {
        return Err(format!("{what} {value} is outside {low} to {high}"));
    }
    Ok(value)
}

/// A frequency above 0 and no higher than [`MAX_FREQUENCY`].
fn audible(value: f64, what: &str) -> Result<f64, String> {
    if positive(value, what)? > MAX_FREQUENCY {
        return Err(format!("{what} {value} is above {MAX_FREQUENCY} Hz"));
    }
    Ok(value)
}

impl RecipeData {
    fn to_recipe(&self, cue: Cue) -> Result<Recipe, ThemeError> {
        let problem = |problem: String| ThemeError::Recipe { cue, problem };
        let master_gain =
            within(self.master_gain, 0.0, MAX_MASTER_GAIN, "masterGain").map_err(problem)?;
        let room = at_least(self.room.unwrap_or(1.0), 0.0, "room").map_err(problem)?;
        let vary = match &self.vary {
            None => None,
            Some(vary) => {
                for (value, what) in [(vary.pitch, "vary.pitch"), (vary.level, "vary.level")] {
                    if !(0.0..=MAX_VARY).contains(&finite(value, what).map_err(problem)?) {
                        return Err(problem(format!(
                            "{what} {value} is outside 0 to {MAX_VARY}"
                        )));
                    }
                }
                Some(Variation {
                    pitch: vary.pitch,
                    level: vary.level,
                })
            }
        };
        for (step, semitones) in self.walk.iter().enumerate() {
            finite(*semitones, &format!("walk[{step}]")).map_err(problem)?;
        }
        let mut trim_db = [[0.0; 2]; 3];
        for (key, db) in &self.trim_db {
            let (name, back) = match key.strip_suffix("Back") {
                Some(name) => (name, true),
                None => (key.as_str(), false),
            };
            let emphasis = Emphasis::from_name(name).ok_or_else(|| {
                problem(format!(
                    "trimDb key {key:?} is not an emphasis (subtle, normal, strong) or one with Back"
                ))
            })?;
            trim_db[emphasis as usize][usize::from(back)] =
                within(*db, -MAX_TRIM_DB, MAX_TRIM_DB, &format!("trimDb.{key}"))
                    .map_err(problem)?;
        }
        if self.layers.is_empty() {
            return Err(problem("a recipe needs at least one layer".into()));
        }
        if self.layers.len() + self.release.len() > MAX_LAYERS {
            return Err(problem(format!("more than {MAX_LAYERS} layers")));
        }
        let read = |group: &str, layers: &[LayerData]| -> Result<Vec<Layer>, ThemeError> {
            layers
                .iter()
                .enumerate()
                .map(|(i, layer)| {
                    layer.to_layer().map_err(|problem| ThemeError::Layer {
                        cue,
                        layer: format!("{group}[{i}]"),
                        problem,
                    })
                })
                .collect()
        };
        Ok(Recipe {
            master_gain,
            layers: read("layers", &self.layers)?,
            room,
            vary,
            release: read("release", &self.release)?,
            walk: self.walk.clone(),
            trim_db,
        })
    }
}

impl LayerData {
    fn to_layer(&self) -> Result<Layer, String> {
        let source = match self.kind.as_str() {
            "tone" => {
                if self.filter_type.is_some()
                    || self.filter_frequency.is_some()
                    || self.filter_q.is_some()
                {
                    return Err(
                        "a tone layer takes no filterType, filterFrequency or filterQ".into(),
                    );
                }
                match self.waveform.as_deref() {
                    Some("sine") => {}
                    Some(other) => {
                        return Err(format!("waveform {other:?}: only \"sine\" is rendered"))
                    }
                    None => return Err("a tone layer needs a waveform (\"sine\")".into()),
                }
                let frequency = self.frequency.ok_or("a tone layer needs a frequency")?;
                Source::Tone {
                    frequency: audible(frequency, "frequency")?,
                    detune: finite(self.detune.unwrap_or(0.0), "detune")?,
                }
            }
            "noise" => {
                if self.waveform.is_some() || self.frequency.is_some() || self.detune.is_some() {
                    return Err("a noise layer takes no waveform, frequency or detune".into());
                }
                let filter = match self.filter_type.as_deref() {
                    Some("lowpass") => Filter::Lowpass,
                    Some("highpass") => Filter::Highpass,
                    Some("bandpass") => Filter::Bandpass,
                    Some(other) => {
                        return Err(format!(
                            "filterType {other:?} is not lowpass, highpass or bandpass"
                        ))
                    }
                    None => return Err("a noise layer needs a filterType".into()),
                };
                let frequency = self
                    .filter_frequency
                    .ok_or("a noise layer needs a filterFrequency")?;
                let q = finite(self.filter_q.unwrap_or(1.0), "filterQ")?;
                match filter {
                    Filter::Bandpass if q <= 0.0 => {
                        return Err(format!("a bandpass filterQ {q} must be above 0"));
                    }
                    Filter::Lowpass | Filter::Highpass if q.abs() > MAX_Q_DB => {
                        let kind = self.filter_type.as_deref().unwrap_or_default();
                        return Err(format!(
                            "a {kind} filterQ {q} dB is outside -{MAX_Q_DB} to {MAX_Q_DB}"
                        ));
                    }
                    _ => {}
                }
                Source::Noise {
                    filter,
                    frequency: audible(frequency, "filterFrequency")?,
                    q,
                }
            }
            other => return Err(format!("kind {other:?} is not \"tone\" or \"noise\"")),
        };
        let from = match self.from.as_deref() {
            None => Emphasis::Subtle,
            Some("normal") => Emphasis::Normal,
            Some("strong") => Emphasis::Strong,
            Some(other) => return Err(format!("from {other:?} is not \"normal\" or \"strong\"")),
        };
        let offset = at_least(self.offset.unwrap_or(0.0), 0.0, "offset")?;
        let attack = at_least(self.attack, 0.0, "attack")?;
        let decay = positive(self.decay, "decay")?;
        let peak = within(self.peak, 0.0, MAX_PEAK, "peak")?;
        let glide_to = self.glide_to.map(|to| audible(to, "glideTo")).transpose()?;
        let glide_time = self
            .glide_time
            .map(|time| positive(time, "glideTime"))
            .transpose()?;
        if offset + attack + decay > MAX_LAYER_SECONDS {
            return Err(format!(
                "offset, attack and decay add to more than {MAX_LAYER_SECONDS} s"
            ));
        }
        let contour = self.contour_points(&source)?;
        if !contour.is_empty() && glide_to.is_some() {
            return Err("a contour or a glide, not both".into());
        }
        let grain = match &self.grain {
            None => None,
            Some(_) if matches!(source, Source::Noise { .. }) => {
                return Err("grain is for tone layers: noise has no wave to hold".into());
            }
            Some(grain) => {
                if !(2..=MAX_GRAIN_LEVELS).contains(&grain.levels) {
                    return Err(format!(
                        "grain levels {} is outside 2 to {MAX_GRAIN_LEVELS}",
                        grain.levels
                    ));
                }
                Some(ToneGrain {
                    levels: grain.levels,
                    dither: grain.dither.unwrap_or(false),
                })
            }
        };
        let pulse = match &self.pulse {
            None => None,
            Some(pulse) => {
                let rate = finite(pulse.rate, "pulse rate")?;
                if rate <= 0.0 || rate > MAX_PULSE_HZ {
                    return Err(format!(
                        "pulse rate {rate} is outside 0 (excluded) to {MAX_PULSE_HZ}"
                    ));
                }
                let depth = within(pulse.depth.unwrap_or(1.0), 0.0, 1.0, "pulse depth")?;
                Some(Stutter { rate, depth })
            }
        };
        Ok(Layer {
            source,
            offset,
            attack,
            decay,
            peak,
            glide_to,
            glide_time,
            from,
            stretch: self.stretch.unwrap_or(false),
            note: self.note.unwrap_or(false),
            contour,
            grain,
            pulse,
        })
    }

    /// The contour's points, checked: at least one, at most [`MAX_CONTOUR_POINTS`], times that never go back and stay
    /// within a layer's length, and ratios that keep the pitch audible.
    fn contour_points(&self, source: &Source) -> Result<Vec<(f64, f64)>, String> {
        let Some(points) = &self.contour else {
            return Ok(Vec::new());
        };
        if points.is_empty() {
            return Err("a contour needs at least one point".into());
        }
        if points.len() > MAX_CONTOUR_POINTS {
            return Err(format!(
                "a contour holds at most {MAX_CONTOUR_POINTS} points"
            ));
        }
        let frequency = match *source {
            Source::Tone { frequency, .. } | Source::Noise { frequency, .. } => frequency,
        };
        let mut last = 0.0;
        let mut out = Vec::with_capacity(points.len());
        for (i, [time, ratio]) in points.iter().copied().enumerate() {
            let time = within(time, 0.0, MAX_LAYER_SECONDS, &format!("contour[{i}] time"))?;
            if time < last {
                return Err(format!(
                    "contour times must not go back: contour[{i}] at {time} s comes after {last} s"
                ));
            }
            last = time;
            let ratio = positive(ratio, &format!("contour[{i}] ratio"))?;
            audible(frequency * ratio, &format!("contour[{i}] pitch"))?;
            out.push((time, ratio));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod grain_tests {
    use super::ToneGrain;

    #[test]
    fn a_grain_built_with_fewer_than_two_levels_holds_to_two() {
        for levels in [0, 1, 2] {
            for (wave, want) in [(-0.9, -1.0), (0.9, 1.0)] {
                let grain = ToneGrain {
                    levels,
                    dither: false,
                };
                assert_eq!(grain.hold(wave, (0.0, 0.0)), want, "{levels} levels");
            }
        }
    }
}

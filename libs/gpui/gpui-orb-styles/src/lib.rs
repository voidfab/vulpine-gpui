//! vulpine-gpui-orb-styles (looks): voice orbs as data, a registry of shader styles that read two signals.
//!
//! An [`OrbStyle`] is a WGSL fragment, a param schema and per-state presets, after orbkit's `OrbVariant`
//! (orbs/core/orbkit-core.tsx, MIT, Copyright (c) 2026 zzzzshawn; the notice is
//! `libs/gpui/gpui-orb-styles/LICENSE-orbkit`). Every style reads the same uniform block: the two signals (input
//! energy, the user's speech; output energy, the agent's), an ambient clock and a flow clock, then its own params and
//! colours ([`Uniforms`]). [`OrbDriver`] turns a state and the two signals into that block each frame: params, colours
//! and the flow speed glide on vulpine-gpui-motion's analytic spring (orbkit's `PARAM_EASE` critically damped spring),
//! presets merge key by key, and rate params are integrated into clocks so a state change changes speed without a phase
//! jump.
//!
//! [`OrbFace`] is the one way a host draws an orb: what the face shows in ([`FaceInputs`]), one frame's uniforms and
//! "at rest" out, whichever style it wears; the classic disc's drive and the registry's driver are its two halves,
//! chosen by the library, never by a host.
//!
//! Library-shaped (the GPUI library's layering): no vulpine types, no GPU dependency unless the `wgpu`
//! feature asks for [`render::StyleRenderer`]. The registry ([`STYLES`]) holds the classic disc and ten of orbkit's
//! fourteen MIT originals, among others; orbkit's XorDev ports are under a non-commercial licence and are not here.

pub mod backdrop;
pub mod bands;
// A face's breath at rest, on a stepped clock.
pub mod beckon;
pub mod breath;
pub mod burst;
#[cfg(feature = "wgpu")]
mod burst_pass;
pub mod delight;
mod driver;
pub mod f0;
pub mod face;
pub mod faces;
pub mod hash;
pub mod hover;
pub mod iris_lab;
pub mod marks;
mod noise;
pub mod opal;
// A look's quiet step (the slow step, generalised).
pub mod quiet;
#[cfg(test)]
mod quiet_tests;
mod registry;
#[cfg(feature = "wgpu")]
pub mod render;
pub mod ring;
#[cfg(feature = "wgpu")]
mod ring_pass;
pub mod shutter;
#[cfg(feature = "stills")]
mod stills;
mod styles;
pub mod thinking;
pub mod tint;
pub mod trail;
pub mod tune;
pub mod voice_shape;
pub mod wave;
#[cfg(feature = "web")]
pub mod web;
pub mod wrap;

pub use burst::BurstKind;
pub use driver::{synth_levels, FrameOut, OrbDriver, Overrides, Signals, Step};
pub use face::{FaceInputs, OrbFace, Phase};
pub use noise::{noise_field, FIELD};
pub use registry::{
    canonical, current, find, find_named, ids, offered, OrbFamily, ALIASES, CLASSIC, IRIS,
    ORB_FACE, RETIRED, STYLES,
};
pub use shutter::{sleeps_behind_shutter, HexShutter, ShutterFrame, ShutterLayout};
#[cfg(feature = "stills")]
pub use stills::{still_png, strip_png, STILL_SIDE};
pub use styles::liquid::{LiquidFinish, FINISHES as LIQUID_FINISHES, STYLE as LIQUID};
pub use tint::Triad;

/// The prelude every fragment is assembled after (the uniform block, the vertex stage, orbkit's helpers).
pub const PRELUDE: &str = include_str!("prelude.wgsl");

/// Params a style may declare: the uniform block holds this many floats for them (ten `vec4f`).
pub const MAX_PARAMS: usize = 40;
/// Colours a style may declare (eight `vec4f`, rgb used).
pub const MAX_COLORS: usize = 8;
/// The block's head: `res` (2), `time`, `anim`, `input_level`, `output_level`, `still` and shared `small`.
const HEAD_FLOATS: usize = 8;
/// The whole uniform block in floats (`OrbUniforms` in `prelude.wgsl`).
pub const UNIFORM_FLOATS: usize = HEAD_FLOATS + MAX_PARAMS + MAX_COLORS * 4;

/// What the orb is doing. orbkit drew three states; `Listening` is this port's fourth (the user speaking): its
/// presets fall back to `Idle`'s key by key, and its clocks run where `Idle`'s rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OrbState {
    Idle,
    Listening,
    Thinking,
    Speaking,
}

impl OrbState {
    pub const ALL: [OrbState; 4] = [
        OrbState::Idle,
        OrbState::Listening,
        OrbState::Thinking,
        OrbState::Speaking,
    ];

    pub fn word(self) -> &'static str {
        match self {
            OrbState::Idle => "idle",
            OrbState::Listening => "listening",
            OrbState::Thinking => "thinking",
            OrbState::Speaking => "speaking",
        }
    }

    pub fn parse(word: &str) -> Option<OrbState> {
        OrbState::ALL.into_iter().find(|s| s.word() == word)
    }

    /// Whether an orb in this state comes to rest: only `Idle` does (its clocks stop, so a resting window asks for no
    /// frame); the others keep moving. orbkit's idle orbs drift forever; a native window drawing nothing at rest is the
    /// house rule (the native gate's 0 frames at rest).
    pub fn rests(self) -> bool {
        self == OrbState::Idle
    }
}

/// Where a style comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provenance {
    /// This repository's own (MIT).
    Vulpine,
    /// One of orbkit's MIT originals, by its orbkit key (`shdr-14`).
    Orbkit(&'static str),
    /// One of thinking-orbs' modes (Jakub Antalik, MIT) as the megafork voidfab/orbs carries it, by its mode key
    /// (`orbits`), drawn by this repository's dotted painter (the notices are `LICENSE-thinking-orbs`).
    ThinkingOrbs(&'static str),
    /// One of design-language's Apache-2.0 ambient scenes (`backdrop`), by its scene key (`caustics`).
    DesignLanguage(&'static str),
    /// A port of another project's MIT code, by the key of its notice file beside the crate (`glass`: `LICENSE-glass`,
    /// the vGPU glass sculpture; `caustic`: `LICENSE-caustic`, the glass marks).
    Port(&'static str),
}

/// One param of a style's schema (orbkit's `OrbParamDef`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamDef {
    pub key: &'static str,
    pub label: &'static str,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub default: f32,
    /// A rate: the driver integrates it into a clock (`clock += dt × value × speed`) and uploads the clock, so a
    /// change of rate never jumps the phase.
    pub integrate: bool,
}

impl ParamDef {
    pub const fn new(
        key: &'static str,
        label: &'static str,
        min: f32,
        max: f32,
        step: f32,
        default: f32,
    ) -> Self {
        ParamDef {
            key,
            label,
            min,
            max,
            step,
            default,
            integrate: false,
        }
    }

    /// A rate param (orbkit's `integrate: true`).
    pub const fn rate(
        key: &'static str,
        label: &'static str,
        min: f32,
        max: f32,
        step: f32,
        default: f32,
    ) -> Self {
        ParamDef {
            integrate: true,
            ..ParamDef::new(key, label, min, max, step, default)
        }
    }
}

/// One colour of a style's schema, `#rrggbb` (sRGB bytes written as display values, as orbkit's `hexToRgb`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorDef {
    pub key: &'static str,
    pub label: &'static str,
    pub default: &'static str,
}

impl ColorDef {
    pub const fn new(key: &'static str, label: &'static str, default: &'static str) -> Self {
        ColorDef {
            key,
            label,
            default,
        }
    }
}

/// A state's targets (orbkit's `statePresets[state]` and `stateColors[state]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StatePreset {
    pub state: OrbState,
    pub params: &'static [(&'static str, f32)],
    pub colors: &'static [(&'static str, &'static str)],
}

/// A voice-orb style: a WGSL fragment, its schema and its per-state presets.
#[derive(Debug, PartialEq)]
pub struct OrbStyle {
    /// The registry's key (`classic`, `dither`).
    pub id: &'static str,
    pub label: &'static str,
    /// Its plain name, the word a person picks it by (a picker's caption, a voice verb's subject): `Classic`,
    /// `Phosphor`, `Dither`. Unique in the registry, letters and single spaces.
    pub name: &'static str,
    /// One line of what it looks like.
    pub note: &'static str,
    pub provenance: Provenance,
    /// Offered only with Labs on: a picker, a voice verb and a remembered pick pass it over unless the host's Labs
    /// switch is on. The registry still holds it and a window still draws it when told to.
    pub labs: bool,
    /// The fragment: defines `fn orb(fc: vec2f) -> vec4f` (see `prelude.wgsl`).
    pub frag: &'static str,
    pub params: &'static [ParamDef],
    pub colors: &'static [ColorDef],
    pub presets: &'static [StatePreset],
}

impl OrbStyle {
    /// The whole shader: the prelude, the schema's accessors (`P_<key>()`, `C_<key>()`), then the fragment.
    pub fn wgsl(&self) -> String {
        let (noise, ease) = (
            vulpine_gpui_motion::wgsl::NOISE,
            vulpine_gpui_motion::wgsl::EASE,
        );
        let mut out = String::with_capacity(
            PRELUDE.len() + noise.len() + ease.len() + self.frag.len() + 2048,
        );
        out.push_str(PRELUDE);
        // The integer hash and `sstep`, vulpine-gpui-motion's WGSL (the prelude's until C5).
        out.push('\n');
        out.push_str(noise);
        out.push('\n');
        out.push_str(ease);
        out.push_str("\n// The schema's accessors (generated).\n");
        for (i, p) in self.params.iter().enumerate() {
            out.push_str(&format!(
                "fn P_{}() -> f32 {{ return u.p[{}].{}; }}\n",
                p.key,
                i / 4,
                ["x", "y", "z", "w"][i % 4]
            ));
        }
        for (i, c) in self.colors.iter().enumerate() {
            out.push_str(&format!(
                "fn C_{}() -> vec3f {{ return u.c[{i}].xyz; }}\n",
                c.key
            ));
        }
        out.push('\n');
        out.push_str(self.frag);
        // A face (`faces`) ends with its own entry point, clipped to its own stage; an orb's text is unchanged.
        if let Some(face) = faces::of(self) {
            out.push_str(&faces::entry_wgsl(face.stage));
        }
        // A backdrop ends with its own entry point, the whole frame unclipped.
        if backdrop::of(self).is_some() {
            out.push_str(&backdrop::entry_wgsl());
        }
        // A mark ends with its own entry point, the whole slot unclipped.
        if marks::of(self) {
            out.push_str(&marks::entry_wgsl());
        }
        out
    }

    /// The fragment entry point this style is drawn through: the prelude's `fs` (an orb, clipped to the circle), or a
    /// face's own (`faces::FACE_ENTRY`, clipped to the face's stage).
    pub fn fragment_entry(&self) -> &'static str {
        if faces::of(self).is_some() {
            faces::FACE_ENTRY
        } else if backdrop::of(self).is_some() {
            backdrop::BACKDROP_ENTRY
        } else if marks::of(self) {
            marks::MARK_ENTRY
        } else {
            "fs"
        }
    }

    /// The schema's place for `key`.
    pub fn param_index(&self, key: &str) -> Option<usize> {
        self.params.iter().position(|p| p.key == key)
    }

    pub fn color_index(&self, key: &str) -> Option<usize> {
        self.colors.iter().position(|c| c.key == key)
    }

    fn preset(&self, state: OrbState) -> Option<&StatePreset> {
        self.presets.iter().find(|p| p.state == state)
    }

    /// The style's own target for `key` in `state`, key by key: the state's preset, then (for `Listening`) `Idle`'s,
    /// then the schema default. `None` when the schema has no such param.
    pub fn param_target(&self, state: OrbState, key: &str) -> Option<f32> {
        let def = self.params.iter().find(|p| p.key == key)?;
        Some(
            state_chain(state)
                .iter()
                .find_map(|s| {
                    self.preset(*s)
                        .and_then(|p| p.params.iter().find(|(k, _)| *k == key))
                        .map(|(_, v)| *v)
                })
                .unwrap_or(def.default),
        )
    }

    /// The colour counterpart of [`OrbStyle::param_target`], as `#rrggbb`.
    pub fn color_target(&self, state: OrbState, key: &str) -> Option<&'static str> {
        let def = self.colors.iter().find(|c| c.key == key)?;
        Some(
            state_chain(state)
                .iter()
                .find_map(|s| {
                    self.preset(*s)
                        .and_then(|p| p.colors.iter().find(|(k, _)| *k == key))
                        .map(|(_, v)| *v)
                })
                .unwrap_or(def.default),
        )
    }
}

/// The states whose presets a state reads, in order: `Listening` falls back to `Idle` key by key.
pub(crate) fn state_chain(state: OrbState) -> &'static [OrbState] {
    match state {
        OrbState::Listening => &[OrbState::Listening, OrbState::Idle],
        OrbState::Idle => &[OrbState::Idle],
        OrbState::Thinking => &[OrbState::Thinking],
        OrbState::Speaking => &[OrbState::Speaking],
    }
}

/// `#rrggbb` (or `#rgb`) as display values 0..1 (orbkit's `hexToRgb`); `None` for anything else.
pub fn hex_rgb(hex: &str) -> Option<[f32; 3]> {
    let h = hex.trim().trim_start_matches('#');
    let full: String = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect(),
        6 => h.to_string(),
        _ => return None,
    };
    let n = u32::from_str_radix(&full, 16).ok()?;
    Some([(n >> 16) & 255, (n >> 8) & 255, n & 255].map(|b| b as f32 / 255.0))
}

/// One frame's uniform block (`OrbUniforms` in `prelude.wgsl`), filled by a driver or by a host that drives the style
/// itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Uniforms([f32; UNIFORM_FLOATS]);

impl Default for Uniforms {
    fn default() -> Self {
        Uniforms([0.0; UNIFORM_FLOATS])
    }
}

impl Uniforms {
    /// The target's size in pixels (orbkit's `uRes`).
    pub fn set_resolution(&mut self, res: [f32; 2]) {
        self.0[0] = res[0];
        self.0[1] = res[1];
    }

    /// The ambient clock and the flow clock (orbkit's `uTime`, `uAnim`).
    pub fn set_clocks(&mut self, time: f32, anim: f32) {
        self.0[2] = time;
        self.0[3] = anim;
    }

    /// The two signals, 0..1 (orbkit's `uInput`, `uOutput`).
    pub fn set_levels(&mut self, input: f32, output: f32) {
        self.0[4] = input;
        self.0[5] = output;
    }

    /// Whether the face is a still (Reduce Motion): `still` in the block, 1 or 0. [`OrbFace`] sets it for every style;
    /// a style may draw its still face from it (Inkblot's hidden face goes faint and shuts its jaw).
    pub fn set_still(&mut self, still: bool) {
        self.0[6] = if still { 1.0 } else { 0.0 };
    }

    /// Enable the shared small-display contrast adjustment for a registry style.
    pub fn set_small(&mut self, small: bool) {
        self.0[7] = if small { 1.0 } else { 0.0 };
    }

    /// The `still` flag.
    pub fn still(&self) -> bool {
        self.0[6] != 0.0
    }

    /// The param in the schema's place `index` (ignored past [`MAX_PARAMS`]).
    pub fn set_param(&mut self, index: usize, value: f32) {
        if index < MAX_PARAMS {
            self.0[HEAD_FLOATS + index] = value;
        }
    }

    /// The colour in the schema's place `index` (ignored past [`MAX_COLORS`]).
    pub fn set_color(&mut self, index: usize, rgb: [f32; 3]) {
        if index < MAX_COLORS {
            let at = HEAD_FLOATS + MAX_PARAMS + index * 4;
            self.0[at..at + 3].copy_from_slice(&rgb);
            self.0[at + 3] = 1.0;
        }
    }

    /// The param in the schema's place `index` (0 past [`MAX_PARAMS`]).
    pub fn param(&self, index: usize) -> f32 {
        if index >= MAX_PARAMS {
            return 0.0;
        }
        self.0[HEAD_FLOATS + index]
    }

    /// The colour in the schema's place `index` (black past [`MAX_COLORS`]).
    pub fn color(&self, index: usize) -> [f32; 3] {
        if index >= MAX_COLORS {
            return [0.0; 3];
        }
        let at = HEAD_FLOATS + MAX_PARAMS + index * 4;
        [self.0[at], self.0[at + 1], self.0[at + 2]]
    }

    /// `[time, anim, input, output]`.
    pub fn clocks_and_levels(&self) -> [f32; 4] {
        [self.0[2], self.0[3], self.0[4], self.0[5]]
    }

    pub fn as_floats(&self) -> &[f32; UNIFORM_FLOATS] {
        &self.0
    }

    /// The block as the GPU reads it (little-endian f32s).
    pub fn to_bytes(&self) -> Vec<u8> {
        self.0.iter().flat_map(|v| v.to_le_bytes()).collect()
    }
}

#[cfg(test)]
mod lib_tests;

#[cfg(test)]
mod liquid_tests;

// The orb's styles under two faces (Orb, Shaders), the retired four, Aura without its glass.
#[cfg(test)]
mod orb_family_tests;

#[cfg(all(test, feature = "wgpu"))]
mod petal_tests;

#[cfg(test)]
mod wiring_tests;

// The integer hash, the CPU twin against the prelude's text and the GPU's bits.
#[cfg(test)]
mod hash_tests;

#[cfg(all(test, feature = "wgpu"))]
mod alive_tests;

#[cfg(all(test, feature = "wgpu"))]
mod shutter_look_tests;

// Every style and the mic-off shutter frame by frame over age, pace and switching.
#[cfg(all(test, feature = "wgpu"))]
mod frame_axes_tests;

// Proptest over any style x size x sequence of face events.
#[cfg(test)]
mod props_tests;

#[cfg(all(test, feature = "wgpu"))]
mod props_gpu_tests;

// Orbital's chrome finish at 0 draws today's Orbital byte for byte.
#[cfg(all(test, feature = "wgpu"))]
mod chrome_finish_tests;

// Mercury live and quiet for 20 s: its size holds, its light never swings as a whole, its masses reshape at blob scale
// from the first seconds and no turn explains it; at rest and under Reduce Motion, a still.
#[cfg(all(test, feature = "wgpu"))]
mod mercury_motion_tests;

// The Chladni sand look: pitch picks the figure, the level makes it dance, silence settles it.
#[cfg(all(test, feature = "wgpu"))]
mod sand_tests;

// The Ripple and Spectrogram looks, read off pictures drawn headless from a synthetic voice.
#[cfg(all(test, feature = "wgpu"))]
mod ripple_tests;

// The Scope look draws the voice's real samples, read off pictures drawn headless from a synthetic reply.
#[cfg(all(test, feature = "wgpu"))]
mod scope_wave_tests;

// The Hypercube look, the megafork's presence tesseract: it turns, twists with the mic, runs its comet while it thinks,
// beats with the voice, and rests.
#[cfg(all(test, feature = "wgpu"))]
mod hypercube_tests;

// The dotted looks resolve and rest, their tables are the CPU's, and (wgpu) their bare dots are the CPU's frame.
#[cfg(test)]
mod dotted_tests;

// Aura and Aura mono resolve and rest, Aura's baked numbers are upstream's and its ribbon bends without sliding.
#[cfg(test)]
mod aura_tests;
// Aura's centre is its glass at every knob's ends, never a white disc (wgpu).
#[cfg(all(test, feature = "wgpu"))]
mod aura_gpu_tests;
// Aura's veil hangs between its folds, streams along the ribbon live and quiet, never pulses, and the voice neither
// swells nor brightens it; with the veil off it is the frame it was, byte for byte (wgpu).
#[cfg(all(test, feature = "wgpu"))]
mod aura_base_fixture;
#[cfg(all(test, feature = "wgpu"))]
mod aura_veil_tests;

// Swell, Mosaic and Meridian resolve and rest, their baked numbers are upstream's, their per-pixel searches hold to
// brute force, the face pins the voice's shape into them, and (wgpu) their ink is upstream's frame.
#[cfg(test)]
mod voice_ring_cpu;
#[cfg(all(test, feature = "wgpu"))]
mod voice_ring_gpu_tests;
#[cfg(test)]
mod voice_ring_tests;

#[cfg(test)]
mod f0_tests;

// The shared motion-test kit (blob-scale cells, correlation, together-ness, best turn, light steps) and the quiet-room
// audit: every look moves while it listens and nobody talks, and rests still at idle.
#[cfg(test)]
pub(crate) mod motion_kit;

#[cfg(all(test, feature = "wgpu"))]
mod quiet_motion_tests;

// The breathing four (Orbital, Plasma, Cloud, Inkblot) on the Mercury method: each reshapes in a quiet room against its
// own frozen and unrelated ends, never breathes, steps or pulses, the voice never lifts its light or size, and idle and
// Reduce Motion hold one frame (wgpu).
#[cfg(all(test, feature = "wgpu"))]
mod breathing_four_tests;

// The livened looks draw their base bytes outside listening and under Reduce Motion.
#[cfg(all(test, feature = "wgpu"))]
mod livened_identity_tests;

// The Iris live and quiet on the motion kit: it moves from the first seconds, never pulses or breathes, and rests
// still; at rest it draws the bytes it drew before.
#[cfg(all(test, feature = "wgpu"))]
mod iris_motion_tests;

// A look's quiet step reads as its every-frame drift does (the kit's measures, held no further from the every-frame
// picture than the Iris on its picked step), and the face asks for it only in a quiet room.
#[cfg(all(test, feature = "wgpu"))]
mod quiet_step_tests;

// Glass on the Mercury method: a voice never lifts its light or swells the ball, live and quiet its light moves about
// without a step, a pulse or a breath, it reshapes from the first seconds and no turn explains it; at rest and under
// Reduce Motion, a still.
#[cfg(all(test, feature = "wgpu"))]
mod glass_motion_tests;
// The classic disc and Signal keep their light and their size on a voice, never breathe, and move while quiet.
#[cfg(all(test, feature = "wgpu"))]
mod classic_signal_tests;

// The classic disc as the Fold: flat inks, Vulpi blue, a voice that pleats and thinking that ticks.
#[cfg(all(test, feature = "wgpu"))]
mod classic_fold_tests;

// Why the Fold holds the eye in a quiet room, cause by cause: light across every wing, edges that travel, no short
// visible period, no dead stretch.
#[cfg(all(test, feature = "wgpu"))]
mod fold_polish_tests;

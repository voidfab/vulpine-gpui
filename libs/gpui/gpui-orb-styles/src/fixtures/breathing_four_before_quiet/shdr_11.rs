//! SHDR-11 (orbkit, MIT): quantum orbital, rainbow chroma. Ported from orbkit's `orbs/orbs/shdr-11.tsx` (GLSL ES 1.0 to WGSL); the
//! MIT notice is `libs/gpui/gpui-orb-styles/LICENSE-orbkit`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "shdr-11",
    label: "SHDR-11",
    name: "Orbital",
    note: "quantum orbital, rainbow chroma",
    provenance: Provenance::Orbkit("shdr-11"),
    labs: false,
    frag: include_str!("shdr_11.wgsl"),
    params: &[
        ParamDef::rate("speed", "Anim speed", 0.015, 10.0, 0.05, 0.9),
        ParamDef::new("rotSpeed", "Rotation speed", 0.0, 5.0, 0.05, 0.5),
        ParamDef::new("radius", "Radius", 0.15, 3.0, 0.015, 0.9),
        ParamDef::new("swell", "Input swell", 0.0, 1.0, 0.01, 0.07),
        ParamDef::new("posScale", "Orbital zoom", 0.15, 10.0, 0.05, 0.5),
        ParamDef::rate("flowSpeed", "Flow speed", 0.0, 10.0, 0.05, 0.35),
        ParamDef::new("flowAmp", "Flow amount", 0.0, 4.0, 0.05, 0.45),
        ParamDef::new("flowScale", "Flow scale", 0.3, 10.0, 0.1, 0.3),
        ParamDef::new("precess", "Precession", 0.0, 4.0, 0.05, 0.3),
        ParamDef::new("radialPow", "Radial power", 0.5, 15.0, 0.1, 0.5),
        ParamDef::new("radialDecay", "Radial decay", 0.3, 30.0, 0.15, 1.0),
        ParamDef::new("probPow", "Probability curve", 0.1, 3.0, 0.015, 0.4),
        ParamDef::new("probGain", "Probability gain", 0.15, 15.0, 0.1, 3.0),
        ParamDef::new("waveFreq", "Wave frequency", 0.0, 20.0, 0.5, 4.0),
        ParamDef::new("chromaSpread", "Chroma spread", 0.0, 1.5, 0.01, 0.18),
        ParamDef::new("glow", "Glow", 0.0, 5.0, 0.05, 0.9),
        ParamDef::new("metalDark", "Metal darkness", 0.0, 3.0, 0.015, 0.0),
        ParamDef::new("baseVis", "Base visibility", 0.0, 1.5, 0.01, 0.12),
        // The listening and speaking weights (each is 1 in its own state; they glide on the driver's spring) and the
        // voice's onsets (pinned by the face, `crate::onsets`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // The mic-off fade, set by the face (`face::MUTE`): this style's colours live in its WGSL.
        ParamDef::new("mute", "Mic off", 0.0, 1.0, 0.01, 0.0),
        // The metal family's chrome finish over the field (0: the look as it ships).
        ParamDef::new("chrome", "Chrome finish", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[],
    presets: &[
        // listening: the orbital tightens and narrows its chroma, its limb lit by the user's level, and each syllable
        // falls in from the rim as a shell
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("posScale", 0.42),
                ("chromaSpread", 0.1),
                ("baseVis", 0.16),
            ],
            colors: &[],
        },
        // idle look, tuned by hand: the schema defaults mirror this set
        StatePreset {
            state: Idle,
            params: &[
                ("speed", 0.9),
                ("rotSpeed", 0.5),
                ("radius", 0.9),
                ("swell", 0.07),
                ("posScale", 0.5),
                ("flowSpeed", 0.35),
                ("flowAmp", 0.45),
                ("flowScale", 0.3),
                ("precess", 0.3),
                ("radialPow", 0.5),
                ("radialDecay", 1.0),
                ("probPow", 0.4),
                ("probGain", 3.0),
                ("waveFreq", 4.0),
                ("chromaSpread", 0.18),
                ("glow", 0.9),
                ("metalDark", 0.0),
                ("baseVis", 0.12),
            ],
            colors: &[],
        },
        // thinking: wider zoom, heavier flow, tighter shells, wide chroma: restless but not loud
        StatePreset {
            state: Thinking,
            params: &[
                ("speed", 0.9),
                ("rotSpeed", 0.5),
                ("radius", 0.9),
                ("swell", 0.07),
                ("posScale", 0.65),
                ("flowSpeed", 0.35),
                ("flowAmp", 1.1),
                ("flowScale", 0.3),
                ("precess", 0.0),
                ("radialPow", 0.5),
                ("radialDecay", 1.9),
                ("probPow", 0.4),
                ("probGain", 3.0),
                ("waveFreq", 4.0),
                ("chromaSpread", 0.41),
                ("glow", 0.9),
                ("metalDark", 0.0),
                ("baseVis", 0.12),
            ],
            colors: &[],
        },
        // speaking: fast anim, full zoom, quick fine-grained flow, strong precession, bright gain: the loudest, most
        // energetic pattern
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("speed", 2.45),
                ("rotSpeed", 0.5),
                ("radius", 0.9),
                ("swell", 0.07),
                ("posScale", 1.0),
                ("flowSpeed", 2.75),
                ("flowAmp", 0.8),
                ("flowScale", 2.2),
                ("precess", 1.3),
                ("radialPow", 0.5),
                ("radialDecay", 1.0),
                ("probPow", 0.31),
                ("probGain", 4.3),
                ("waveFreq", 4.0),
                ("chromaSpread", 0.12),
                ("glow", 0.9),
                ("metalDark", 0.0),
                ("baseVis", 0.12),
            ],
            colors: &[],
        },
    ],
};

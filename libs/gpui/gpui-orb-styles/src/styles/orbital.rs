//! SHDR-11 (orbkit, MIT): quantum orbital, rainbow chroma. Ported from orbkit's `orbs/orbs/shdr-11.tsx` (GLSL ES 1.0 to WGSL); the
//! MIT notice is `libs/gpui/gpui-orb-styles/LICENSE-orbkit`.
//!
//! Orbkit's look kept (a dark metal ball, an orbital's lobes in rainbow chroma) on the Mercury method. The film is a
//! normalised superposition of even spherical harmonics, so its light is constant and cannot breathe; the nodes show
//! dark steel under one hard lamp; the voice leans and splits the lobes and never lifts their light. The look as it was
//! is kept whole under `src/fixtures/breathing_four_before_quiet`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "orbital",
    label: "Orbital",
    name: "Orbital",
    note: "a dark steel ball wearing an orbital's iridescent film: lobes of rainbow chroma slide over it, the voice splits them finer",
    provenance: Provenance::Orbkit("shdr-11"),
    labs: false,
    frag: include_str!("orbital.wgsl"),
    params: &[
        // The state's own speed on the flow clock (the ambient clock carries the rest, so it moves with nobody talking).
        ParamDef::rate("speed", "Anim speed", 0.0, 10.0, 0.05, 0.5),
        // A rate (integrated), so the states may turn at different speeds without a jump.
        ParamDef::rate("rotSpeed", "Rotation speed", 0.0, 5.0, 0.05, 0.5),
        ParamDef::new("radius", "Radius", 0.15, 3.0, 0.015, 0.9),
        // 0 as it ships (the ball keeps its size; the voice changes the orbital); the knob stays.
        ParamDef::new("swell", "Input swell", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("posScale", "Orbital zoom", 0.15, 10.0, 0.05, 0.5),
        ParamDef::rate("flowSpeed", "Flow speed", 0.0, 10.0, 0.05, 0.35),
        // 0.2 (the warp is not area-keeping: more of it and the film's light swings as it gathers and spreads).
        ParamDef::new("flowAmp", "Flow amount", 0.0, 4.0, 0.05, 0.2),
        ParamDef::new("flowScale", "Flow scale", 0.3, 10.0, 0.1, 0.5),
        ParamDef::new("precess", "Precession", 0.0, 4.0, 0.05, 0.3),
        ParamDef::new("probPow", "Probability curve", 0.1, 3.0, 0.015, 1.0),
        ParamDef::new("probGain", "Probability gain", 0.15, 15.0, 0.1, 0.85),
        ParamDef::new("chromaSpread", "Chroma spread", 0.0, 1.5, 0.01, 0.4),
        ParamDef::new("glow", "Glow", 0.0, 5.0, 0.05, 0.9),
        // The steel's own albedo (0 was a black void between the lobes).
        ParamDef::new("metalDark", "Metal darkness", 0.0, 3.0, 0.015, 0.06),
        ParamDef::new("baseVis", "Base visibility", 0.0, 1.5, 0.01, 0.55),
        // The listening and speaking weights (each is 1 in its own state; they glide on the driver's spring) and the
        // voice's onsets (pinned by the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // The mic-off fade, set by the face (`face::MUTE`): this style's colours live in its WGSL.
        ParamDef::new("mute", "Mic off", 0.0, 1.0, 0.01, 0.0),
        // The thinking weight (1 while thinking, gliding): the orbital's own state.
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        // How deep the pearl's tint runs with the wave's phase, and how much full colour its edges carry.
        ParamDef::new("tint", "Pearl tint", 0.0, 0.5, 0.01, 0.35),
        ParamDef::new("fringe", "Edge fringe", 0.0, 1.0, 0.01, 0.22),
        // The metal family's chrome finish over the field (0: the look as it ships). The schema's last param
        // (chrome_finish_tests).
        ParamDef::new("chrome", "Chrome finish", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[],
    // Each state is its own orbital (the shader's families by the three weights): the dumbbell-and-ring beating
    // against the clover at rest; listening, the same leaning to your voice under a lit limb; thinking, a current of
    // two crests running round the ball in wide chroma; speaking, finer lobes the voice splits finer still.
    presets: &[
        StatePreset {
            state: Idle,
            params: &[
                ("speed", 0.5),
                ("rotSpeed", 0.5),
                ("flowAmp", 0.2),
                ("precess", 0.3),
                ("chromaSpread", 0.4),
            ],
            colors: &[],
        },
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("speed", 0.4),
                ("rotSpeed", 0.6),
                ("flowAmp", 0.2),
                ("chromaSpread", 0.32),
            ],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.0),
                ("speed", 1.6),
                ("rotSpeed", 0.5),
                ("flowAmp", 0.3),
                ("precess", 0.15),
                ("chromaSpread", 0.8),
            ],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("speed", 2.2),
                ("rotSpeed", 0.5),
                ("flowSpeed", 1.6),
                ("flowAmp", 0.25),
                ("precess", 0.6),
                ("chromaSpread", 0.5),
            ],
            colors: &[],
        },
    ],
};

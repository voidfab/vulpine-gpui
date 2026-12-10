//! Cube: the megafork's building state: a dotted wireframe cube tumbling on two axes, as a registry look (Labs). The
//! figure is the one `crate::thinking` draws on the CPU (`thinking::ThinkingState::Building` at its 64 px tuning), run
//! per pixel by the dotted painter (`dotted.wgsl`) over a disc of tinted glass; `dotted_tests` holds the GPU's bare
//! dots to the CPU's frame. thinking-orbs is Jakub Antalik's (MIT) as the megafork voidfab/orbs carries it; the notices
//! are `LICENSE-thinking-orbs`.
//!
//! States: at rest it turns slowly; listening it tumbles and your voice swells it; thinking it tumbles fast; speaking
//! the agent's voice swells it and its dots. Each onset flares the dots. Its scale is 0.92 of upstream's, so a corner
//! never leaves the glass.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "cube",
    label: "Cube",
    name: "Cube",
    note: "a dotted wireframe cube tumbling on two axes; the voice swells it",
    provenance: Provenance::ThinkingOrbs("cube"),
    labs: true,
    frag: concat!(include_str!("dotted.wgsl"), "\n", include_str!("cube.wgsl")),
    params: &[
        // The tumble (thinking's mode time, the megafork's building speed 1.5 at 64 px; its spin of 2 is in the shader's
        // two rates); how much the voice grows the dots.
        ParamDef::rate("spin", "Tumble", 0.0, 4.0, 0.01, 0.4),
        ParamDef::new("grow", "Dot swell", 0.0, 2.0, 0.01, 0.7),
        // The glass behind the dots: its radius (the registry's body), its opacity (0 draws the bare dots, as
        // dotted_tests does against the CPU's frame) and how much the voice lights it; the figure's scale, and how much
        // the voice swells it.
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.9),
        ParamDef::new("ground", "Glass", 0.0, 1.0, 0.01, 1.0),
        ParamDef::new("glow", "Glow", 0.0, 1.0, 0.01, 0.2),
        ParamDef::new("zoom", "Scale", 0.5, 1.2, 0.01, 0.92),
        ParamDef::new("swell", "Swell", 0.0, 0.3, 0.005, 0.06),
        // The state weights and the voice's onsets (pinned by the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // The breath at rest, pinned by the face on its stepped clock (`crate::breath`).
        ParamDef::new("breath", "Breath", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("tint", "Near ink", "#a9bccf"),
        ColorDef::new("deep", "Far ink", "#5a6e86"),
        ColorDef::new("glass", "Glass", "#0c1018"),
    ],
    // The family's language (Signal's): a cool held grey at rest, teal listening, violet thinking, amber speaking, the
    // glass tinted with each so the states read apart even where no dot falls.
    presets: &[
        StatePreset {
            state: Idle,
            params: &[("spin", 0.4)],
            colors: &[
                ("tint", "#a9bccf"),
                ("deep", "#5a6e86"),
                ("glass", "#0c1018"),
            ],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("spin", 0.8)],
            colors: &[
                ("tint", "#5ec8c0"),
                ("deep", "#3f86a8"),
                ("glass", "#06202a"),
            ],
        },
        StatePreset {
            state: Thinking,
            params: &[("spin", 1.5)],
            colors: &[
                ("tint", "#b9a6ff"),
                ("deep", "#6a5ac0"),
                ("glass", "#160e2a"),
            ],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("spin", 1.0)],
            colors: &[
                ("tint", "#ffd29a"),
                ("deep", "#b0704c"),
                ("glass", "#2a160c"),
            ],
        },
    ],
};

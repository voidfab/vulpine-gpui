//! Orbits: thinking-orbs' working state: particles riding tilted orbits, each orbit a faint ghost path, as a registry
//! look (Labs). The figure is the one `crate::thinking` draws on the CPU (`thinking::ThinkingState::Working` at its 128
//! px tuning), run per pixel by the dotted painter (`dotted.wgsl`) over a disc of tinted glass; `dotted_tests` holds
//! the GPU's bare dots to the CPU's frame. thinking-orbs is Jakub Antalik's (MIT) as the megafork voidfab/orbs carries
//! it; the notices are `LICENSE-thinking-orbs`.
//!
//! States: at rest the orbits drift; listening they turn with your voice, the particles growing with it; thinking the
//! particles race (`race`, their own clock); speaking the agent's voice swells them. Each onset flares the particles.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "orbits",
    label: "Orbits",
    name: "Orbits",
    note: "particles riding tilted dotted orbits that turn; the voice swells them",
    provenance: Provenance::ThinkingOrbs("orbits"),
    labs: true,
    frag: concat!(
        include_str!("dotted.wgsl"),
        "\n",
        include_str!("orbits.wgsl")
    ),
    params: &[
        // The view's turn and the particles' run (thinking's mode time, upstream's working speed 1.65 at 128 px).
        ParamDef::rate("spin", "Turn", 0.0, 4.0, 0.01, 0.5),
        ParamDef::rate("race", "Particles", 0.0, 8.0, 0.01, 0.5),
        ParamDef::new("grow", "Particle swell", 0.0, 2.0, 0.01, 0.9),
        // The glass behind the dots: its radius (the registry's body), its opacity (0 draws the bare dots, as
        // dotted_tests does against the CPU's frame) and how much the voice lights it; the figure's scale, and how much
        // the voice swells it.
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.9),
        ParamDef::new("ground", "Glass", 0.0, 1.0, 0.01, 1.0),
        ParamDef::new("glow", "Glow", 0.0, 1.0, 0.01, 0.2),
        ParamDef::new("zoom", "Scale", 0.5, 1.2, 0.01, 1.00),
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
            params: &[("spin", 0.5), ("race", 0.5)],
            colors: &[
                ("tint", "#a9bccf"),
                ("deep", "#5a6e86"),
                ("glass", "#0c1018"),
            ],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("spin", 0.8), ("race", 1.0)],
            colors: &[
                ("tint", "#5ec8c0"),
                ("deep", "#3f86a8"),
                ("glass", "#06202a"),
            ],
        },
        StatePreset {
            state: Thinking,
            params: &[("spin", 1.65), ("race", 4.0)],
            colors: &[
                ("tint", "#b9a6ff"),
                ("deep", "#6a5ac0"),
                ("glass", "#160e2a"),
            ],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("spin", 1.1), ("race", 2.0)],
            colors: &[
                ("tint", "#ffd29a"),
                ("deep", "#b0704c"),
                ("glass", "#2a160c"),
            ],
        },
    ],
};

//! Ribbon: thinking-orbs' composing state: an undulating sash of parallel dotted strands on a faint dotted sphere, as a
//! registry look (Labs). The figure is the one `crate::thinking` draws on the CPU (`thinking::ThinkingState::Composing`
//! at its 128 px tuning), run per pixel by the dotted painter (`dotted.wgsl`) over a disc of tinted glass;
//! `dotted_tests` holds the GPU's bare dots to the CPU's frame. thinking-orbs is Jakub Antalik's (MIT) as the megafork
//! voidfab/orbs carries it; the notices are `LICENSE-thinking-orbs`.
//!
//! States: at rest the sash undulates slowly in place (upstream's composing holds it still); listening it sways a
//! little and your voice deepens the wave; thinking the sash turns (`yaw`); speaking the agent's voice drives the wave.
//! Each onset brightens the strands.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "ribbon",
    label: "Ribbon",
    name: "Ribbon",
    note: "an undulating sash of dotted strands round a faint sphere; the voice deepens its wave",
    provenance: Provenance::ThinkingOrbs("ribbon"),
    labs: true,
    frag: concat!(
        include_str!("dotted.wgsl"),
        "\n",
        include_str!("ribbon.wgsl")
    ),
    params: &[
        // The undulation's clock (thinking's mode time, upstream's composing speed 2.15 at 128 px), the sash's turn
        // (upstream's spin x 0.24, integrated) and its sway on its tilt as it turns, and how much the voice deepens the wave.
        ParamDef::rate("flow", "Wave", 0.0, 6.0, 0.01, 0.8),
        ParamDef::rate("yaw", "Turn", 0.0, 2.0, 0.01, 0.0),
        ParamDef::new("turn", "Sway", 0.0, 2.0, 0.01, 0.0),
        ParamDef::new("wave", "Wave depth", 0.0, 3.0, 0.01, 1.2),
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
            params: &[("flow", 0.8), ("yaw", 0.0), ("turn", 0.0)],
            colors: &[
                ("tint", "#a9bccf"),
                ("deep", "#5a6e86"),
                ("glass", "#0c1018"),
            ],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("flow", 1.4), ("yaw", 0.05), ("turn", 0.3)],
            colors: &[
                ("tint", "#5ec8c0"),
                ("deep", "#3f86a8"),
                ("glass", "#06202a"),
            ],
        },
        StatePreset {
            state: Thinking,
            params: &[("flow", 2.15), ("yaw", 0.45), ("turn", 1.0)],
            colors: &[
                ("tint", "#b9a6ff"),
                ("deep", "#6a5ac0"),
                ("glass", "#160e2a"),
            ],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("flow", 2.6), ("yaw", 0.1), ("turn", 0.4)],
            colors: &[
                ("tint", "#ffd29a"),
                ("deep", "#b0704c"),
                ("glass", "#2a160c"),
            ],
        },
    ],
};

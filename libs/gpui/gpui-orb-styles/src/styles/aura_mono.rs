//! Aura mono: voice-ring's aura mono, ported from Libraries.dev's packages/voice-ring (src/engine/auraMono.ts and
//! tube.ts's painter; MIT, Copyright (c) 2026 Jakub Antalik; the notice is `LICENSE-voice-ring`).
//!
//! The aura's rings as two loops of lit grey tube. Waiting they lie almost face on, one round loop barely bent; a
//! voice opens them into a turning globe and warps them, the voice clock spinning everything much faster; crossings
//! sort near over far with a clear gap cut round the nearer tube (`aura_mono.wgsl`).
//!
//! The states: at rest upstream's grey loops; listening, thinking and speaking colour the tube the way upstream's
//! emotion does (the state's colour fullest at the bottom, fading most of the way into the grey at the top) in the
//! family's teal, violet and amber; thinking draws the loops in a touch and spins them round, as upstream's
//! processing does. The mic off: the face's shared grey (both colours are in `colors`).

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "aura-mono",
    label: "Aura mono",
    name: "Aura mono",
    note: "two loops of grey tube that a voice opens into a turning globe",
    provenance: Provenance::Port("voice-ring"),
    labs: true,
    frag: include_str!("aura_mono.wgsl"),
    params: &[
        // The voice clock (upstream's `drive`): the driver runs it with the agent's level; the shader adds the pace.
        ParamDef::rate("drive", "Voice pace", 0.0, 10.0, 0.01, 4.8),
        // Thinking's turn of the loops, in turns.
        ParamDef::rate("spin", "Spin", 0.0, 3.0, 0.01, 0.0),
        // The rest radius in the stage's half side (upstream's 0.44 of half, scaled so the opened globe meets the stage).
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.66),
        ParamDef::new("zoom", "Swell", 0.0, 0.5, 0.01, 0.08),
        ParamDef::new("deform", "Bend", 0.0, 3.0, 0.01, 1.85),
        ParamDef::new("tilt", "Tilt", 0.0, 1.0, 0.01, 0.22),
        ParamDef::new("open", "Open", 0.0, 1.5, 0.01, 0.75),
        ParamDef::new("rest_bend", "Rest bend", 0.0, 1.0, 0.01, 0.12),
        ParamDef::new("twist", "Twist", 0.0, 3.0, 0.01, 1.69),
        ParamDef::new("wobble", "Wobble", 0.0, 1.0, 0.01, 0.31),
        ParamDef::new("gap", "Loop gap", 0.0, 0.2, 0.001, 0.035),
        // The tube's width, in rest radii (upstream's 1.7 px line at the Glyph's stage).
        ParamDef::new("line", "Line", 0.005, 0.1, 0.001, 0.03),
        ParamDef::new("sway", "Idle sway", 0.0, 0.6, 0.01, 0.18),
        ParamDef::new("swell", "Idle swell", 0.0, 0.2, 0.005, 0.05),
        ParamDef::new("idle_drift", "Idle drift", 0.0, 0.1, 0.005, 0.03),
        ParamDef::new("shine", "Shine", 0.0, 3.0, 0.01, 1.0),
        // The dark glass under the loops (the dotted looks' glass): its radius, the registry's body, and its opacity
        // (0 the bare loops, as upstream draws them on its page).
        ParamDef::new("glass_radius", "Glass radius", 0.3, 1.0, 0.01, 0.9),
        ParamDef::new("ground", "Glass", 0.0, 1.0, 0.01, 1.0),
        // The state's colour on the tube (upstream's emotion: amount, fade round the orb, saturation, brightness).
        ParamDef::new("tint", "Colour", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("fade", "Colour fade", 0.0, 1.0, 0.01, 0.69),
        ParamDef::new("saturation", "Saturation", 0.0, 2.5, 0.01, 2.0),
        ParamDef::new("brightness", "Colour light", 0.2, 2.0, 0.01, 0.9),
        // The state weights and the voice's onsets (pinned by the face): an onset brightens the highlight a touch.
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        // upstream's even grey on dark (its tube colour at contrast 0)
        ColorDef::new("tube", "Tube", "#949494"),
        ColorDef::new("hue", "State colour", "#5ec8c0"),
        ColorDef::new("glass", "Glass", "#0c1018"),
    ],
    presets: &[
        StatePreset {
            state: Idle,
            params: &[],
            colors: &[],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("tint", 0.8)],
            colors: &[("hue", "#5ec8c0"), ("glass", "#06202a")],
        },
        StatePreset {
            state: Thinking,
            params: &[("think", 1.0), ("tint", 0.8), ("spin", 0.53)],
            colors: &[("hue", "#b9a6ff"), ("glass", "#160e2a")],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("tint", 0.8)],
            colors: &[("hue", "#ffd29a"), ("glass", "#2a160c")],
        },
    ],
};

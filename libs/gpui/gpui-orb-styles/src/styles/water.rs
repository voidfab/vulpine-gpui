//! SHDR-16 (orbkit, MIT): sunlight through water — a caustic net crawling over the ball, fringing into colour where
//! it moves. Ported from orbkit's `orbs/orbs/shdr-16.tsx` (GLSL ES 1.0 to WGSL); the MIT notice is
//! `libs/gpui/gpui-orb-styles/LICENSE-orbkit`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "water",
    label: "Water",
    name: "Water",
    note: "sunlight through water — a caustic net crawling over the ball, fringing into colour where it moves",
    provenance: Provenance::Orbkit("shdr-16"),
    labs: true,
    frag: include_str!("water.wgsl"),
    params: &[
        ParamDef::rate("flow", "Water flow", 0.015, 10.0, 0.05, 0.9),
        ParamDef::rate("spin", "Turn", 0.0, 5.0, 0.03, 0.08),
        ParamDef::rate("swellRate", "Surge rate", 0.0, 8.0, 0.05, 0.6),
        ParamDef::new("radius", "Radius", 0.15, 3.0, 0.015, 0.9),
        ParamDef::new("scale", "Net scale", 3.0, 30.0, 0.1, 9.0),
        ParamDef::new("warp", "Ripple depth", 0.0, 3.0, 0.02, 0.8),
        ParamDef::new("edge", "Line sharpness", 0.5, 10.0, 0.05, 2.2),
        ParamDef::new("split", "Colour fringe", 0.0, 3.0, 0.02, 0.6),
        ParamDef::new("swell", "Surge depth", 0.0, 1.0, 0.01, 0.15),
        ParamDef::new("gain", "Sun power", 0.05, 6.0, 0.05, 1.6),
        ParamDef::new("contrast", "Tone knee", 0.15, 6.0, 0.05, 1.1),
        ParamDef::new("light", "Floor light", 0.0, 3.0, 0.015, 0.9),
        ParamDef::new("rim", "Rim sheen", 0.0, 3.0, 0.015, 0.6),
        // The listening and speaking weights (each is 1 in its own state; they glide on the driver's spring) and the
        // voice's onsets (pinned by the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
    ],
    // the pool floor, the light thrown on it, and the wet gloss at the limb
    colors: &[
        ColorDef::new("deep", "Water", "#0b2f6e"),
        ColorDef::new("sun", "Caustic light", "#7ff6ff"),
        ColorDef::new("sheen", "Sheen", "#bfe8ff"),
    ],
    // Staged on the three integrated clocks and on amplitudes only: nothing a state touches is a spatial frequency,
    // so every transition cross-fades with nothing racing across the surface. NET SCALE is never staged.
    // Colours: aqua light on dark red water at rest, pure white on a darker red while searching, gold on brick-red
    // water while answering.
    presets: &[
        // listening: the water stills and clears, the net fine and calm, so the light gathering toward you with your
        // level and the ripples falling in carry it
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("flow", 0.6),
                ("warp", 0.5),
                ("edge", 3.6),
                ("split", 0.35),
                ("gain", 5.0),
            ],
            colors: &[],
        },
        // idle: a slow pool, lit HARD. Gentle ripple, moderate lines, the faintest surge, the ball barely turning,
        // but the sun at full power on a firmer knee, so the caustics burn white over dark red water.
        StatePreset {
            state: Idle,
            params: &[
                ("flow", 0.92),
                ("spin", 0.09),
                ("swellRate", 0.6),
                ("warp", 0.8),
                ("edge", 3.0),
                ("split", 0.6),
                ("swell", 0.15),
                ("gain", 6.0),
                ("contrast", 1.3),
                ("light", 0.9),
                ("rim", 0.6),
            ],
            colors: &[("deep", "#6f0b0b"), ("sun", "#7ff6ff"), ("sheen", "#bfe8ff")],
        },
        // thinking: NERVOUS water. Fast flow on a deeper ripple, broad lines, a shallow quick surge (a flicker,
        // not a heave), the ball all but frozen; the sun at half rest's power, key light and rim pulled down.
        StatePreset {
            state: Thinking,
            params: &[
                ("flow", 3.22),
                ("spin", 0.03),
                ("swellRate", 2.4),
                ("warp", 1.52),
                ("edge", 2.8),
                ("split", 0.36),
                ("swell", 0.26),
                ("gain", 3.35),
                ("contrast", 1.15),
                ("light", 0.525),
                ("rim", 0.21),
            ],
            colors: &[("deep", "#3a0808"), ("sun", "#ffffff"), ("sheen", "#ffffff")],
        },
        // speaking: the water HEAVES, fast. Full surge depth at five times rest's rate, the deepest ripple and
        // broadest lines, the colour split wide, the ball plainly turning, the rim all but cut. Warm: gold on
        // brick red.
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("flow", 1.8),
                ("spin", 0.7),
                ("swellRate", 5.4),
                ("warp", 1.7),
                ("edge", 1.7),
                ("split", 1.1),
                ("swell", 1.0),
                ("gain", 3.6),
                ("contrast", 0.85),
                ("light", 0.96),
                ("rim", 0.18),
            ],
            colors: &[("deep", "#8d2525"), ("sun", "#ffb914"), ("sheen", "#ffb3c6")],
        },
    ],
};

//! SHDR-33 (orbkit, MIT): a thermal image, risograph-printed on the ball. Ported from orbkit's `orbs/orbs/shdr-33.tsx` (GLSL ES 1.0 to WGSL); the
//! MIT notice is `libs/gpui/gpui-orb-styles/LICENSE-orbkit`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "thermal",
    label: "Thermal",
    name: "Thermal",
    note: "a thermal image, risograph-printed on the ball",
    provenance: Provenance::Orbkit("shdr-33"),
    labs: true,
    frag: include_str!("thermal.wgsl"),
    params: &[
        ParamDef::rate("speed", "Drift", 0.015, 10.0, 0.05, 0.5),
        ParamDef::rate("spin", "Roll", 0.0, 5.0, 0.03, 0.05),
        ParamDef::new("radius", "Radius", 0.15, 3.0, 0.015, 0.9),
        ParamDef::new("scale", "Zoom", 0.3, 8.0, 0.05, 3.0),
        ParamDef::new("freq", "Pool scale", 0.2, 6.0, 0.05, 1.4),
        ParamDef::new("warp", "Warp", 0.0, 3.0, 0.02, 0.6),
        ParamDef::new("lo", "Cold threshold", 0.0, 1.0, 0.005, 0.42),
        ParamDef::new("hi", "Hot threshold", 0.0, 1.0, 0.005, 0.74),
        ParamDef::new("gain", "Heat gain", 0.1, 6.0, 0.02, 1.0),
        ParamDef::new("jitter", "Heat jitter", 0.0, 0.5, 0.005, 0.015),
        ParamDef::new("bands", "Contour bands", 2.0, 24.0, 1.0, 7.0),
        ParamDef::new("banding", "Contour strength", 0.0, 1.0, 0.01, 0.85),
        ParamDef::new("contrast", "Contrast", 0.3, 3.0, 0.02, 1.0),
        ParamDef::new("dither", "Dither", 0.0, 0.6, 0.005, 0.05),
        ParamDef::new("dots", "Screen pitch", 4.0, 120.0, 1.0, 46.0),
        ParamDef::new("dotGain", "Dot gain", 0.2, 2.0, 0.01, 1.0),
        ParamDef::new("dotSoft", "Dot softness", 0.01, 0.3, 0.005, 0.12),
        ParamDef::new("misregister", "Misregistration", 0.0, 3.0, 0.02, 0.5),
        ParamDef::new("ink", "Ink density", 0.0, 1.0, 0.01, 0.92),
        ParamDef::new("printMix", "Print mix", 0.0, 1.0, 0.01, 0.28),
        ParamDef::new("grain", "Paper grain", 0.0, 2.0, 0.01, 0.35),
        ParamDef::new("grainSize", "Grain size", 1.0, 8.0, 1.0, 2.0),
        ParamDef::new("light", "Key light", 0.0, 1.0, 0.01, 0.25),
        ParamDef::new("rim", "Rim light", 0.0, 3.0, 0.015, 0.25),
        // The listening and speaking weights (each is 1 in its own state; they glide on the driver's spring) and the
        // voice's onsets (pinned by the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // The mic-off fade for the CMY inks this style prints in its WGSL, set by the face (`face::MUTE`).
        ParamDef::new("mute", "Mic off", 0.0, 1.0, 0.01, 0.0),
    ],
    // Six stops: five up the thermal ramp, and the paper the screens are printed on.
    colors: &[
        ColorDef::new("cold", "Cold", "#0b0a1e"),
        ColorDef::new("cool", "Cool", "#3b2a9a"),
        ColorDef::new("warm", "Warm", "#f05a28"),
        ColorDef::new("hot", "Hot", "#f6b53a"),
        ColorDef::new("core", "Core", "#fff1e6"),
        ColorDef::new("paper", "Paper", "#f4ecdf"),
    ],
    // All three states share the rest palette (HEAT_PALETTE); idle is the rest preset (HEAT_REST). Thinking and
    // speaking are `{ ...HEAT_REST, overrides }` in the source, expanded here in the spread's key order (rest keys
    // first with overrides in place, then the new keys). The zoom, the pool scale, the band count and the screen
    // pitch all multiply a coordinate, so the transition into and out of thinking glides through a rescale (chosen
    // deliberately).
    presets: &[
        // listening: the pools slow and cool, so the warmth your voice brings into the lower front of the ball reads as
        // you
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("speed", 0.5), ("jitter", 0.0)],
            colors: &[],
        },
        // the rest look: warm pools drifting slowly, contours soft
        StatePreset {
            state: Idle,
            params: &[
                ("speed", 0.5),
                ("spin", 0.05),
                ("gain", 1.0),
                ("warp", 0.6),
                ("lo", 0.42),
                ("hi", 0.74),
                ("jitter", 0.015),
                ("banding", 0.85),
                ("grain", 0.35),
                ("contrast", 1.0),
            ],
            colors: &[
                ("cold", "#0b0a1e"),
                ("cool", "#3b2a9a"),
                ("warm", "#f05a28"),
                ("hot", "#f6b53a"),
                ("core", "#fff1e6"),
            ],
        },
        // thinking: the rest look zoomed out and set racing: the plane at four times the zoom with the pools three
        // times finer and the warp tripled, the drift at twenty times rest on a roll ten times as fast, the window
        // dropped so more of it reads as hot, on fewer, softer bands and a finer screen
        StatePreset {
            state: Thinking,
            params: &[
                ("speed", 10.0),
                ("spin", 0.51),
                ("gain", 1.0),
                ("warp", 1.82),
                ("lo", 0.3),
                ("hi", 0.66),
                ("jitter", 0.0),
                ("banding", 0.75),
                ("grain", 0.35),
                ("contrast", 1.0),
                ("scale", 4.6),
                ("freq", 3.1),
                ("bands", 6.0),
                ("dots", 42.0),
            ],
            colors: &[
                ("cold", "#0b0a1e"),
                ("cool", "#3b2a9a"),
                ("warm", "#f05a28"),
                ("hot", "#f6b53a"),
                ("core", "#fff1e6"),
            ],
        },
        // speaking: the rest look set RACING in place: the drift at eighteen times rest on a roll forty times as
        // fast, the pools slightly finer and the warp more than doubled, the window dropped so more of it reads as
        // hot, without the rescale thinking makes
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("speed", 8.8),
                ("spin", 2.01),
                ("gain", 1.0),
                ("warp", 1.42),
                ("lo", 0.345),
                ("hi", 0.72),
                ("jitter", 0.0),
                ("banding", 0.85),
                ("grain", 0.35),
                ("contrast", 1.0),
                ("freq", 1.3),
            ],
            colors: &[
                ("cold", "#0b0a1e"),
                ("cool", "#3b2a9a"),
                ("warm", "#f05a28"),
                ("hot", "#f6b53a"),
                ("core", "#fff1e6"),
            ],
        },
    ],
};

//! SHDR-17 (orbkit, MIT): a grainy many-coloured storm with band shear and lightning. Ported from orbkit's `orbs/orbs/shdr-17.tsx` (GLSL ES 1.0 to WGSL); the
//! MIT notice is `libs/gpui/gpui-orb-styles/LICENSE-orbkit`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "storm",
    label: "Storm",
    name: "Storm",
    note: "a grainy many-coloured storm with band shear and lightning",
    provenance: Provenance::Orbkit("shdr-17"),
    labs: false,
    frag: include_str!("storm.wgsl"),
    params: &[
        ParamDef::rate("speed", "Storm speed", 0.015, 10.0, 0.05, 0.9),
        ParamDef::rate("spin", "Roll", 0.0, 5.0, 0.03, 0.12),
        ParamDef::new("radius", "Radius", 0.15, 3.0, 0.015, 0.9),
        ParamDef::new("scale", "Weather scale", 0.3, 12.0, 0.1, 2.4),
        ParamDef::new("bands", "Band count", 0.0, 20.0, 0.1, 6.0),
        ParamDef::new("shear", "Band shear", 0.0, 5.0, 0.03, 1.1),
        ParamDef::new("warp", "Warp", 0.0, 8.0, 0.05, 2.2),
        ParamDef::new("churn", "Churn", 0.0, 8.0, 0.05, 1.4),
        ParamDef::new("gain", "Brightness", 0.05, 5.0, 0.05, 1.15),
        ParamDef::new("contrast", "Contrast", 0.15, 10.0, 0.05, 1.35),
        ParamDef::new("grain", "Field grain", 0.0, 2.0, 0.01, 0.4),
        ParamDef::new("filmGrain", "Film grain", 0.0, 2.0, 0.01, 0.35),
        ParamDef::new("grainSize", "Grain size", 1.0, 8.0, 1.0, 2.0),
        ParamDef::new("rainbow", "Iridescence", 0.0, 2.0, 0.01, 0.65),
        ParamDef::new("flashRate", "Flash rate", 0.0, 10.0, 0.05, 1.6),
        ParamDef::new("flash", "Flash power", 0.0, 5.0, 0.03, 1.2),
        ParamDef::new("light", "Key light", 0.0, 3.0, 0.015, 0.85),
        ParamDef::new("rim", "Rim light", 0.0, 3.0, 0.015, 0.5),
        // The listening and speaking weights (each is 1 in its own state; they glide on the driver's spring) and the
        // voice's onsets (pinned by the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // The mic-off fade for the iridescence this style makes in its WGSL, set by the face (`face::MUTE`).
        ParamDef::new("mute", "Mic off", 0.0, 1.0, 0.01, 0.0),
    ],
    // Five stops: four climbing the storm field plus the lightning colour. The iridescence param multiplies a rainbow
    // over all of them, so the palette sets the mood and the shimmer supplies the extra hues.
    colors: &[
        ColorDef::new("deep", "Deep", "#2a0f4e"),
        ColorDef::new("low", "Low pressure", "#0fd0c3"),
        ColorDef::new("mid", "Mid pressure", "#ff5e9d"),
        ColorDef::new("hot", "High pressure", "#ffd166"),
        ColorDef::new("flash", "Lightning", "#eaf4ff"),
    ],
    // Staged in the family language. Grain and grain size never move between states: grain is a quantizer, and a
    // gliding quantizer pops instead of fading. Palette: teal-magenta-amber carnival at rest, cold indigo-cyan while
    // computing, hot magma while answering.
    presets: &[
        // listening: the weather slows and opens an eye toward you that widens with your level, its eyewall in the hot
        // stop
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("speed", 0.6), ("rainbow", 0.45)],
            colors: &[],
        },
        // brooding: bands drifting, the odd distant flicker
        StatePreset {
            state: Idle,
            params: &[
                ("speed", 0.9),
                ("shear", 1.1),
                ("warp", 2.2),
                ("churn", 1.4),
                ("flash", 0.7),
                ("gain", 1.15),
                ("contrast", 1.35),
            ],
            colors: &[
                ("deep", "#2a0f4e"),
                ("low", "#0fd0c3"),
                ("mid", "#ff5e9d"),
                ("hot", "#ffd166"),
                ("flash", "#eaf4ff"),
            ],
        },
        // computing: the storm churns IN PLACE: clock at twice idle, deeper warp, bands almost stalled, lightning
        // held back
        StatePreset {
            state: Thinking,
            params: &[
                ("speed", 2.2),
                ("shear", 0.6),
                ("warp", 3.4),
                ("churn", 2.1),
                ("flash", 0.6),
                ("gain", 1.05),
                ("contrast", 1.5),
            ],
            colors: &[
                ("deep", "#0d1440"),
                ("low", "#4c4cf0"),
                ("mid", "#9d4ce0"),
                ("hot", "#4ce0ff"),
                ("flash", "#d5e5ff"),
            ],
        },
        // answering: bands race, the field blooms bright, lightning strobes
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("speed", 1.6),
                ("shear", 2.2),
                ("warp", 2.6),
                ("churn", 1.6),
                ("flash", 2.6),
                ("gain", 1.45),
                ("contrast", 1.2),
            ],
            colors: &[
                ("deep", "#3a0f1e"),
                ("low", "#ff6a3d"),
                ("mid", "#ff2e88"),
                ("hot", "#ffd23f"),
                ("flash", "#fff3e0"),
            ],
        },
    ],
};

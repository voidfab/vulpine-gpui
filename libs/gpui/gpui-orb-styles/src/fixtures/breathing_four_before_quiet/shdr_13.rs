//! SHDR-13 (orbkit, MIT): plasma globe: crawling lightning filaments. Ported from orbkit's `orbs/orbs/shdr-13.tsx`
//! (GLSL ES 1.0 to WGSL); the MIT notice is `libs/gpui/gpui-orb-styles/LICENSE-orbkit`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "shdr-13",
    label: "SHDR-13",
    name: "Plasma",
    note: "plasma globe: crawling lightning filaments",
    provenance: Provenance::Orbkit("shdr-13"),
    labs: true,
    frag: include_str!("shdr_13.wgsl"),
    params: &[
        ParamDef::rate("speed", "Anim speed", 0.015, 10.0, 0.05, 1.0),
        ParamDef::rate("spin", "Spin rate", 0.0, 5.0, 0.03, 0.2),
        ParamDef::new("camDist", "Camera distance", 1.0, 50.0, 0.3, 7.0),
        ParamDef::new("focal", "Lens", 0.15, 15.0, 0.1, 2.25),
        // 2.6 drew the globe to 0.80 to 0.83 of the frame against the other styles' 0.89.
        ParamDef::new("envRadius", "Globe radius", 0.15, 15.0, 0.1, 2.7),
        ParamDef::new("swell", "Input swell", 0.0, 1.0, 0.01, 0.15),
        ParamDef::new("tilt", "Axis tilt", 0.0, 4.0, 0.02, 0.4),
        ParamDef::new("fils", "Filament density", 0.5, 12.0, 0.1, 6.0),
        ParamDef::new("writhe", "Writhe", 0.0, 3.0, 0.02, 0.9),
        ParamDef::new("writheFreq", "Writhe frequency", 0.2, 8.0, 0.05, 1.6),
        ParamDef::new("sharp", "Arc sharpness", 0.5, 60.0, 0.5, 4.0),
        ParamDef::new("soft", "Arc core softness", 0.002, 0.5, 0.002, 0.06),
        ParamDef::new("whiten", "Core whitening", 0.0, 0.2, 0.002, 0.008),
        ParamDef::new("coreGain", "Nucleus glow", 0.0, 5.0, 0.05, 1.6),
        ParamDef::new("tipGain", "Glass flare", 0.0, 6.0, 0.05, 1.8),
        ParamDef::new("fill", "Body haze", 0.0, 2.0, 0.01, 0.02),
        ParamDef::new("stepClamp", "Step clamp", 0.3, 300.0, 1.5, 40.0),
        ParamDef::new("scatter", "Diffusion", 0.0, 0.5, 0.003, 0.012),
        ParamDef::new("exposure", "Exposure", 0.1, 200.0, 0.5, 11.0),
        ParamDef::new("contrast", "Contrast", 0.15, 15.0, 0.1, 1.0),
        ParamDef::new("saturation", "Saturation", 0.0, 4.0, 0.02, 1.2),
        ParamDef::new("alphaGain", "Alpha gain", 0.05, 15.0, 0.1, 2.5),
        ParamDef::new("edge", "Edge sharpness", 0.0, 1.0, 0.01, 1.0),
        // The listening and speaking weights (each is 1 in its own state; they glide on the driver's spring) and the
        // voice's onsets (pinned by the face, `crate::onsets`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("inner", "Nucleus", "#ff70d8"),
        ColorDef::new("arc", "Arc", "#5a5cff"),
        ColorDef::new("tint", "Tint", "#ffffff"),
    ],
    presets: &[
        // listening: the streamers calm and thin, and lean to a touch point on the glass toward you that your level
        // lights
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("speed", 0.7),
                ("fils", 5.0),
                ("writhe", 0.6),
                ("tipGain", 2.2),
            ],
            colors: &[],
        },
        // a full globe of swooping arcs around a hot nucleus
        StatePreset {
            state: Idle,
            params: &[
                ("speed", 1.0),
                ("spin", 0.2),
                ("fils", 6.0),
                ("writhe", 0.9),
                ("sharp", 4.0),
                ("soft", 0.06),
                ("whiten", 0.008),
                ("tipGain", 1.8),
                ("coreGain", 1.6),
                ("exposure", 11.0),
            ],
            colors: &[],
        },
        // hunting: even more filaments, softer and more nebular, restless writhe
        StatePreset {
            state: Thinking,
            params: &[
                ("speed", 1.8),
                ("spin", 0.45),
                ("fils", 7.0),
                ("writhe", 1.2),
                ("sharp", 3.0),
                ("soft", 0.08),
                ("whiten", 0.012),
                ("tipGain", 1.5),
                ("coreGain", 1.2),
                ("exposure", 10.0),
            ],
            colors: &[],
        },
        // discharge: the densest, brightest state; spiky arcs flaring hard on the glass around a blazing core
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("speed", 2.6),
                ("spin", 0.3),
                ("fils", 8.0),
                ("writhe", 1.3),
                ("sharp", 3.5),
                ("soft", 0.05),
                ("whiten", 0.012),
                ("tipGain", 2.4),
                ("coreGain", 2.0),
                ("exposure", 8.5),
            ],
            colors: &[],
        },
    ],
};

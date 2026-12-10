//! SHDR-21 (orbkit, MIT): light diffusing through a cloud. Ported from orbkit's `orbs/orbs/shdr-21.tsx` (GLSL ES 1.0 to WGSL); the
//! MIT notice is `libs/gpui/gpui-orb-styles/LICENSE-orbkit`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "shdr-21",
    label: "SHDR-21",
    name: "Cloud",
    note: "light diffusing through a cloud",
    provenance: Provenance::Orbkit("shdr-21"),
    labs: false,
    frag: include_str!("shdr_21.wgsl"),
    params: &[
        ParamDef::rate("speed", "Anim speed", 0.015, 10.0, 0.05, 10.0),
        ParamDef::new("camDist", "Camera distance", 0.5, 40.0, 0.2, 4.4),
        ParamDef::new("focal", "Lens", 0.3, 15.0, 0.1, 1.8),
        // 2.0 drew the cloud's half-opaque body to 0.64 of the frame against the other styles' 0.89, but the cloud is a
        // soft volume: its silhouette is f R / sqrt(D^2 - R^2) of the frame (0.92 at 2.0), and 2.7 threw wisps past the
        // clip. 2.1 puts the silhouette at 0.97, the clip's edge.
        ParamDef::new("radius", "Cloud radius", 0.15, 10.0, 0.05, 2.1),
        ParamDef::new("scale", "Cloud scale", 0.1, 15.0, 0.1, 0.8),
        ParamDef::new("churn", "Churn", 0.0, 5.0, 0.03, 0.3),
        ParamDef::new("threshold", "Clumping", 0.0, 3.0, 0.015, 0.075),
        ParamDef::new("edgeSoft", "Edge softness", 0.1, 10.0, 0.05, 0.8),
        ParamDef::new("density", "Density", 0.03, 20.0, 0.1, 3.2),
        ParamDef::new("absorb", "Absorption", 0.03, 15.0, 0.1, 1.4),
        ParamDef::new("shadowAbsorb", "Shadow depth", 0.0, 20.0, 0.1, 2.4),
        ParamDef::new("shadowLift", "Shadow lift", 0.0, 5.0, 0.03, 0.55),
        ParamDef::new("aniso", "Forward scatter", -0.9, 0.9, 0.01, 0.45),
        ParamDef::new("lightSpin", "Light orbit", 0.0, 3.0, 0.015, 0.12),
        ParamDef::new("power", "Light power", 0.03, 40.0, 0.2, 1.9),
        ParamDef::new("ambient", "Ambient", 0.0, 3.0, 0.015, 0.12),
        ParamDef::new("exposure", "Exposure", 0.03, 10.0, 0.05, 1.0),
        ParamDef::new("alphaGain", "Alpha gain", 0.05, 10.0, 0.05, 1.5),
        // The listening and speaking weights (each is 1 in its own state; they glide on the driver's spring) and the
        // voice's onsets (pinned by the face, `crate::onsets`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
    ],
    // Warm light against a cool shadow is what reads as depth: a single-hue cloud looks flat however well it is
    // shadowed.
    colors: &[
        ColorDef::new("light", "Light", "#ffd7a3"),
        ColorDef::new("shadow", "Shadow", "#3a4a8c"),
    ],
    // Every state shares the same speed, geometry and cloud shape: only the AMBIENCE and the palette move, so
    // switching state relights the cloud instead of restaging it. The palette carries the rest of the state read.
    presets: &[
        // listening: a lamp moves into the cloud's near face, toward you, and glows with your level; the shadow lifts a
        // little
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("ambient", 0.17),
                ("power", 2.0),
                ("shadowLift", 0.6),
            ],
            colors: &[],
        },
        // a warm lamp over cool shadow at rest
        StatePreset {
            state: Idle,
            params: &[("ambient", 0.12), ("power", 1.9), ("shadowLift", 0.55)],
            colors: &[("light", "#ffd7a3"), ("shadow", "#3a4a8c")],
        },
        // shifting violet while it thinks
        StatePreset {
            state: Thinking,
            params: &[("ambient", 0.22), ("power", 2.15), ("shadowLift", 0.65)],
            colors: &[("light", "#e6d4ff"), ("shadow", "#3b3f96")],
        },
        // burning hot while speaking
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("ambient", 0.46),
                ("power", 3.1),
                ("shadowLift", 0.95),
            ],
            colors: &[("light", "#ffb066"), ("shadow", "#7a2f6e")],
        },
    ],
};

//! SHDR-21 (orbkit, MIT): light diffusing through a cloud. Ported from orbkit's `orbs/orbs/shdr-21.tsx` (GLSL ES 1.0 to WGSL); the
//! MIT notice is `libs/gpui/gpui-orb-styles/LICENSE-orbkit`.
//!
//! Orbkit's look kept (light diffusing through a soft cloud, warm light against cool shadow) on the Mercury method: the
//! light hangs still behind the cloud and a lamp burns at its heart, so the churn moves light about and nothing swings;
//! the voice folds a finer billow in and never lifts the light. The look as it was is kept whole under
//! `src/fixtures/breathing_four_before_quiet`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "cloud",
    label: "Cloud",
    name: "Cloud",
    note: "light diffusing through a cloud: a lamp at its heart, a still light behind it, billows crossing both",
    provenance: Provenance::Orbkit("shdr-21"),
    labs: false,
    frag: include_str!("cloud.wgsl"),
    params: &[
        ParamDef::rate("speed", "Anim speed", 0.0, 10.0, 0.05, 5.0),
        ParamDef::new("camDist", "Camera distance", 0.5, 40.0, 0.2, 4.4),
        ParamDef::new("focal", "Lens", 0.3, 15.0, 0.1, 1.8),
        // 2.0 drew the cloud's half-opaque body to 0.64 of the frame against the other styles' 0.89, but the cloud is a
        // soft volume: its silhouette is f R / sqrt(D^2 - R^2) of the frame (0.92 at 2.0), and 2.7 threw wisps past the
        // clip. 2.1 puts the silhouette at 0.97, the clip's edge.
        ParamDef::new("radius", "Cloud radius", 0.15, 10.0, 0.05, 2.1),
        // 2.4 (0.8 put less than one billow across the ball: a streak; several billows, and each moves on its own).
        ParamDef::new("scale", "Cloud scale", 0.1, 15.0, 0.1, 2.4),
        ParamDef::new("churn", "Churn", 0.0, 5.0, 0.03, 0.3),
        ParamDef::new("threshold", "Clumping", 0.0, 3.0, 0.015, 0.25),
        ParamDef::new("edgeSoft", "Edge softness", 0.1, 10.0, 0.05, 0.75),
        ParamDef::new("density", "Density", 0.03, 20.0, 0.1, 3.5),
        // Thin enough to see into (1.4 at the old density showed only the cloud's skin).
        ParamDef::new("absorb", "Absorption", 0.03, 15.0, 0.1, 0.7),
        ParamDef::new("shadowAbsorb", "Shadow depth", 0.0, 20.0, 0.1, 2.6),
        ParamDef::new("shadowLift", "Shadow lift", 0.0, 5.0, 0.03, 0.5),
        ParamDef::new("aniso", "Forward scatter", -0.9, 0.9, 0.01, 0.45),
        // 0 as it ships (the orbit was the look's breath); the knob stays.
        ParamDef::new("lightSpin", "Light orbit", 0.0, 3.0, 0.015, 0.0),
        // 1.0 (at 1.9 and more every lit column saturated: the flat ball).
        ParamDef::new("power", "Light power", 0.03, 40.0, 0.2, 1.0),
        ParamDef::new("ambient", "Ambient", 0.0, 3.0, 0.015, 0.06),
        ParamDef::new("exposure", "Exposure", 0.03, 10.0, 0.05, 1.0),
        ParamDef::new("alphaGain", "Alpha gain", 0.05, 10.0, 0.05, 1.5),
        // The listening and speaking weights (each is 1 in its own state; they glide on the driver's spring) and the
        // voice's onsets (pinned by the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // The lamp at the cloud's heart (the state's own power; the voice never moves it).
        ParamDef::new("lamp", "Heart lamp", 0.0, 6.0, 0.02, 2.0),
        // How wide a clump's edge is in the field (narrow: billows with an outline).
        ParamDef::new("clumpEdge", "Billow edge", 0.02, 1.0, 0.01, 0.28),
        // The fog between the billows, a share of their density.
        ParamDef::new("floor", "Fog floor", 0.0, 1.0, 0.01, 0.06),
        // The cool fill light in front of the cloud (its form on the face that looks at you).
        ParamDef::new("fill", "Fill light", 0.0, 6.0, 0.02, 0.15),
    ],
    // Warm light against a cool shadow is what reads as depth: a single-hue cloud looks flat however well it is
    // shadowed.
    colors: &[
        ColorDef::new("light", "Light", "#ffd7a3"),
        ColorDef::new("shadow", "Shadow", "#3a4a8c"),
        ColorDef::new("heart", "Heart lamp", "#ffae62"),
    ],
    // Every state shares the same geometry and the same lights' power: the palette and the cloud's own behaviour carry
    // the state, so switching state relights the cloud instead of restaging it or blowing it out.
    presets: &[
        // a warm lamp in a cool cloud at rest
        StatePreset {
            state: Idle,
            params: &[("ambient", 0.06), ("power", 1.0), ("shadowLift", 0.5), ("lamp", 2.0)],
            colors: &[("light", "#ffd7a3"), ("shadow", "#3a4a8c"), ("heart", "#ffae62")],
        },
        // listening: the lamp comes to the near face, toward you, under a paler, moonlit cloud; your voice folds a
        // finer billow in
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("ambient", 0.07),
                ("power", 1.0),
                ("shadowLift", 0.5),
                ("lamp", 1.3),
            ],
            colors: &[("light", "#dfeaff"), ("shadow", "#26427c"), ("heart", "#ffd296")],
        },
        // shifting violet while it thinks, the cloud drawn into sparser strands that churn faster
        StatePreset {
            state: Thinking,
            params: &[
                ("speed", 8.0),
                ("threshold", 0.38),
                ("floor", 0.05),
                ("ambient", 0.06),
                ("power", 1.0),
                ("shadowLift", 0.5),
                ("lamp", 2.2),
            ],
            colors: &[("light", "#e6d4ff"), ("shadow", "#3b3f96"), ("heart", "#b48cff")],
        },
        // burning hot while speaking, the churn following the voice
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("speed", 9.0),
                ("ambient", 0.07),
                ("power", 1.0),
                ("shadowLift", 0.5),
                ("lamp", 2.4),
            ],
            colors: &[("light", "#ffb066"), ("shadow", "#7a2f6e"), ("heart", "#ff8a4a")],
        },
    ],
};

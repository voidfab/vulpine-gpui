//! Hypercube (this repository's re-derivation, MIT): the megafork's presence hypercube, a tesseract turning in four
//! dimensions with a comet running its Gray cycle, as a style the pickers offer. The look reads the three voice states:
//! listening twists and lights it with the mic, thinking runs the comet fastest, speaking swells it with the reply and
//! beats it on each syllable (`kick`). Labs-only for now. Notices:
//! `libs/gpui/gpui-orb-styles/LICENSE-hypercube`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "hypercube",
    label: "Hypercube",
    name: "Hypercube",
    note: "A tesseract turning in four dimensions, a comet running its edges: it twists with the mic, runs fast while it thinks and beats with the voice",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: include_str!("hypercube.wgsl"),
    params: &[
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.9),
        // The xw angle's rate, radians a second (the original's `spin`: 0.16 at rest, 0.28 listening, 0.55 thinking,
        // 0.34 speaking); the driver integrates it, so the cube changes speed without jumping.
        ParamDef::rate("spin", "Spin", 0.0, 2.0, 0.01, 0.16),
        // The comet's head along the Gray cycle, vertices a second (the original's `comet`).
        ParamDef::rate("comet", "Comet", 0.0, 6.0, 0.05, 0.35),
        // The state weights (each 1 in its own state, gliding on the driver's spring) and the voice's onsets (pinned by
        // the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
    ],
    // The edges run from `cool` (the back of the fourth dimension) to `warm` (the front); the comet and the glass.
    colors: &[
        ColorDef::new("cool", "Back edges", "#8cbec8"),
        ColorDef::new("warm", "Front edges", "#e69678"),
        ColorDef::new("comet", "Comet", "#fff4e0"),
        ColorDef::new("deep", "Glass", "#0c1624"),
    ],
    // Each state in the family language: blue-steel at rest, teal while it listens, violet while it thinks, amber while
    // it speaks.
    presets: &[
        StatePreset {
            state: Idle,
            params: &[("spin", 0.16), ("comet", 0.35)],
            colors: &[("cool", "#8cbec8"), ("warm", "#e69678"), ("comet", "#fff4e0"), ("deep", "#0c1624")],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("spin", 0.28), ("comet", 1.2)],
            colors: &[("cool", "#6fd6c8"), ("warm", "#d8f0a8"), ("comet", "#eafffb"), ("deep", "#0f2a30")],
        },
        StatePreset {
            state: Thinking,
            params: &[("think", 1.0), ("spin", 0.55), ("comet", 2.4)],
            colors: &[("cool", "#8f86e8"), ("warm", "#e0a0ff"), ("comet", "#f3eaff"), ("deep", "#1c1640")],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("spin", 0.34), ("comet", 1.6)],
            colors: &[("cool", "#ffc680"), ("warm", "#ff8f6a"), ("comet", "#fff0d0"), ("deep", "#2a1a14")],
        },
    ],
};

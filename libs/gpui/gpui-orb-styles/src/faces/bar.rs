//! Bar (this repository's): the Glyph's LED face, Bar variant, drawn natively.
//! The page's Canvas 2D face and its housing (`avatar/faces/scannerLed.css`) are the reference for the look, in their
//! own 148-unit layout.
//!
//! A retro voice box: a screwed gunmetal bezel, a black grille, three columns of red bar segments and a row of pips.
//! One pilot segment burns at rest, so an idle face asks for no frames (or, breathing, one a step, the bars rippling
//! out from the pilot and back); listening, the grille glows with the user's voice and the middle pip lights; armed,
//! every pip; thinking, a wave rolls across the columns and one pip runs along the row; speaking, the columns follow
//! the voice from the middle outward.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "scanner/led",
    label: "Bar",
    name: "Bar",
    note: "a retro voice box: red bar segments behind a black grille in a screwed gunmetal bezel",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: include_str!("bar.wgsl"),
    params: &[
        // The thinking wave across the three columns, in turns a second (the page's 0.96 s).
        ParamDef::rate("wave", "Wave", 0.0, 2.0, 0.01, 0.0),
        // The thinking pip's run along the row and back, in runs a second.
        ParamDef::rate("step", "Runner", 0.0, 2.0, 0.01, 0.0),
        // The pilot segment in the middle of the middle column.
        ParamDef::new("pilot", "Pilot", 0.0, 1.0, 0.01, 0.42),
        // The middle pip.
        ParamDef::new("pip", "Middle pip", 0.0, 1.0, 0.01, 0.0),
        // The grille's glow from its edges, following the user's voice.
        ParamDef::new("glow", "Grille glow", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("armed", "Armed", 0.0, 1.0, 0.01, 0.0),
        // The breath at rest, pinned by the face on its stepped clock (`crate::breath`): the bars light outward from
        // the pilot, a ripple across the three columns, and fall back once a breath.
        ParamDef::new("breath", "Breath", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("accent", "Lamp", "#ff1208"),
        ColorDef::new("hot", "Lamp's core", "#ffe2ce"),
        ColorDef::new("dark", "Unlit bar", "#100b0a"),
        ColorDef::new("field", "Grille", "#120a06"),
    ],
    presets: &[
        StatePreset {
            state: Idle,
            params: &[],
            colors: &[],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("pilot", 0.8), ("pip", 1.0), ("glow", 1.0)],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.0),
                ("pilot", 0.0),
                ("wave", 1.04),
                ("step", 0.75),
            ],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("pilot", 0.9)],
            colors: &[],
        },
    ],
};

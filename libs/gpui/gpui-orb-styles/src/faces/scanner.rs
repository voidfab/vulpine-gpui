//! Scanner (this repository's): the Glyph's LED face, Scanner variant, drawn
//! natively. The page's Canvas 2D face is the reference for the look, in its own 148-unit layout.
//!
//! At rest the head is parked in the middle of the row with a short glow either side (the page's still pose), so an
//! idle face asks for no frames (or, breathing, one a step, the parked glow lifting and dimming); listening, the head
//! sweeps and the row lifts with the user's level; thinking, it sweeps fast with a short tail; speaking, the row folds
//! into a three-column meter lit from the middle by the voice, and so it does for the user's own voice once the wake
//! word has been heard (the page's armed). Red in every state: the Scanner's colour is its name.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "scanner/scanner",
    label: "Scanner",
    name: "Scanner",
    note: "a smoked-glass LED box: a red head sweeping a row of cells, the row folding into a voice meter",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: include_str!("scanner.wgsl"),
    params: &[
        // The sweep, in back-and-forth turns a second (the page's periods: 2.8 s listening, 1.1 s thinking).
        ParamDef::rate("sweep", "Sweep", 0.0, 2.0, 0.01, 0.0),
        // The meter's side columns riding under the middle one.
        ParamDef::rate("shimmer", "Shimmer", 0.0, 2.0, 0.01, 0.84),
        // How long the head's tail lasts, in turns of the sweep (the page's seconds over its period).
        ParamDef::new("tail", "Tail", 0.02, 0.5, 0.005, 0.12),
        // 0 the parked head, 1 the sweep.
        ParamDef::new("run", "Sweeping", 0.0, 1.0, 0.01, 0.0),
        // 0 the scanner row, 1 the voice meter.
        ParamDef::new("meter", "Meter", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // The wake word heard (`face::ARMED`): the meter rises for the user's own voice.
        ParamDef::new("armed", "Armed", 0.0, 1.0, 0.01, 0.0),
        // The breath at rest, pinned by the face on its stepped clock (`crate::breath`): the parked head's glow lifts
        // and spreads to its neighbours, then dims back.
        ParamDef::new("breath", "Breath", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("accent", "Lamp", "#ff0000"),
        ColorDef::new("hot", "Lamp's core", "#ffece0"),
        ColorDef::new("dark", "Unlit cell", "#0d0a0a"),
        ColorDef::new("field", "Glass", "#120a06"),
    ],
    presets: &[
        StatePreset {
            state: Idle,
            params: &[],
            colors: &[],
        },
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("run", 1.0),
                ("sweep", 0.36),
                ("tail", 0.12),
            ],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.0),
                ("run", 1.0),
                ("sweep", 0.91),
                ("tail", 0.18),
            ],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("run", 1.0), ("meter", 1.0)],
            colors: &[],
        },
    ],
};

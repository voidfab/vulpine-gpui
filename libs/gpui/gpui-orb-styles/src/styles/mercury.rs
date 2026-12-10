//! Mercury (this repository's own, MIT): a ball of heavy liquid mercury inside a glass shell, the metal family's orb
//! (Glass's sibling). Built up by eye on this crate's own renders; a public liquid-chrome demo with no licence was
//! watched as a film only, and none of its code, numbers or images are used (the method is in mercury.wgsl's header).
//! Big soft masses of mirror slowly reshape, join by a neck and part again, a slow stir shearing them, a made-up studio
//! sliding over them; it moves while live with nobody talking, listening (teal), thinking (violet) and speaking (amber)
//! mix faster, a voice raises a fine chop and each onset stirs it a little more; the ball never changes size and its
//! light never swings. Labs-only until the product owner says otherwise.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "mercury",
    label: "Mercury",
    name: "Mercury",
    note: "heavy liquid mercury in a glass shell: big mirror blobs slowly reshape, join and part; a voice quickens the mix and makes the surface tremble",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: include_str!("mercury.wgsl"),
    params: &[
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.9),
        // The flow clock (the state's and the voice's extra on the mix's time; the ambient clock carries the rest):
        // the driver integrates it, so a change of speed never jumps.
        ParamDef::rate("flow", "Flow", 0.0, 8.0, 0.01, 1.0),
        ParamDef::new("stir", "Stir", 0.0, 2.0, 0.01, 1.0),
        ParamDef::new("fold", "Edges", 0.0, 1.0, 0.01, 0.9),
        ParamDef::new("relief", "Relief", 0.0, 2.0, 0.01, 1.0),
        ParamDef::new("contrast", "Contrast", 0.0, 1.0, 0.01, 0.7),
        ParamDef::new("sheen", "Sheen", 0.0, 2.0, 0.01, 0.6),
        ParamDef::new("film", "Fringe", 0.0, 1.0, 0.01, 0.4),
        ParamDef::new("grain", "Grain", 0.0, 1.0, 0.01, 0.3),
        ParamDef::new("halo", "Halo", 0.0, 2.0, 0.01, 0.7),
        ParamDef::new("exposure", "Exposure", 0.2, 3.0, 0.01, 1.4),
        // The state weights (each 1 in its own state, gliding on the driver's spring) and the voice's onsets.
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("metal", "Metal", "#c6d6ee"),
        ColorDef::new("cyan", "Fringe cyan", "#86e4ff"),
        ColorDef::new("cobalt", "Fringe cobalt", "#4a74ff"),
        ColorDef::new("violet", "Fringe violet", "#a07cff"),
        ColorDef::new("halo", "Shell and halo", "#bfdcff"),
    ],
    // Each state in the family language: cool platinum at rest; teal while it listens; violet while it thinks, the
    // mix half as fast again; amber while it speaks, the mix following the voice (up to twice as fast and more).
    presets: &[
        StatePreset {
            state: Idle,
            params: &[("flow", 1.0), ("film", 0.4), ("relief", 1.0)],
            colors: &[
                ("metal", "#c6d6ee"),
                ("cyan", "#86e4ff"),
                ("cobalt", "#4a74ff"),
                ("violet", "#a07cff"),
                ("halo", "#bfdcff"),
            ],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("flow", 1.0), ("film", 0.5), ("relief", 1.0)],
            colors: &[
                ("metal", "#d0e6e6"),
                ("cyan", "#6ff3dd"),
                ("cobalt", "#2f8fd0"),
                ("violet", "#7f9cff"),
                ("halo", "#a8f0e4"),
            ],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.0),
                ("flow", 5.0),
                ("stir", 1.15),
                ("film", 0.6),
                ("relief", 1.0),
            ],
            colors: &[
                ("metal", "#dcd6ec"),
                ("cyan", "#9fb8ff"),
                ("cobalt", "#6a5cff"),
                ("violet", "#c58cff"),
                ("halo", "#cdbcff"),
            ],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("flow", 1.5), ("film", 0.45), ("relief", 1.0)],
            colors: &[
                ("metal", "#efd3a6"),
                ("cyan", "#ffd08a"),
                ("cobalt", "#e07a4a"),
                ("violet", "#e58a6a"),
                ("halo", "#ffd6a8"),
            ],
        },
    ],
};

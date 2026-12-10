//! The Cast faces (this repository's): the Glyph's Cast face drawn natively,
//! its four everyday engines: Seal, Sigil, Corona and Hyphae. The page's textmode.js sketches (`castSigil.ts`) are the
//! reference for the look: a grid of character cells in a round well, lit on one brightness ramp from the field through
//! the ember to the ink.
//!
//! Each engine's fragment is the family's shared half (`cast.wgsl`: the cell grid, the glyph shapes, the ramp, the
//! bezel's rim) followed by its own rule for what a cell holds (`ct_mark`). Seal, Sigil and Corona are the page's
//! rules cell for cell; Hyphae is the same mycelium on fixed threads in place of the page's remembered random walk.
//! Each sleeps behind the hex shutter with the mic off, as an orb does.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

/// The family's palette: the page's default mood (ink, ember, field) and the ramp's white-hot top.
const COLORS: &[ColorDef] = &[
    ColorDef::new("ink", "Ink", "#e8c48c"),
    ColorDef::new("ember", "Ember", "#b47830"),
    ColorDef::new("field", "Field", "#120a06"),
    ColorDef::new("hot", "White-hot", "#fff6e2"),
];

pub static SEAL: OrbStyle = OrbStyle {
    id: "cast/seal",
    label: "Seal",
    name: "Seal",
    note: "an engraved seal in glyphs: a rim, a turning legend and an emblem of spokes that grow with the voice",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: concat!(include_str!("cast.wgsl"), include_str!("seal.wgsl")),
    params: &[
        // The figure's turn, radians a second.
        ParamDef::rate("spin", "Turn", 0.0, 2.0, 0.01, 0.05),
        // The sketch's own clock, seconds a second (it stops with the face at rest).
        ParamDef::rate("tick", "Clock", 0.0, 2.0, 0.01, 1.0),
        // The lit arc's run round the bezel, turns a second, and the rim's light.
        ParamDef::rate("rim", "Rim's turn", 0.0, 1.0, 0.001, 0.0),
        ParamDef::new("ring", "Rim", 0.0, 1.0, 0.01, 0.55),
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // The breath at rest, pinned by the face on its stepped clock (`crate::breath`).
        ParamDef::new("breath", "Breath", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("armed", "Armed", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: COLORS,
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
                ("spin", 0.14),
                ("rim", 0.083),
                ("ring", 1.0),
            ],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.0),
                ("spin", 0.9),
                ("rim", 0.357),
                ("ring", 0.8),
            ],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("spin", 0.22),
                ("rim", 0.167),
                ("ring", 1.0),
            ],
            colors: &[],
        },
    ],
};

pub static SIGIL: OrbStyle = OrbStyle {
    id: "cast/sigil",
    label: "Sigil",
    name: "Sigil",
    note: "six rings of glyphs turning against each other, the voice rippling outward across them",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: concat!(include_str!("cast.wgsl"), include_str!("sigil.wgsl")),
    params: &[
        ParamDef::rate("spin", "Turn", 0.0, 2.0, 0.01, 0.07),
        ParamDef::rate("tick", "Clock", 0.0, 2.0, 0.01, 1.0),
        ParamDef::rate("rim", "Rim's turn", 0.0, 1.0, 0.001, 0.0),
        ParamDef::new("ring", "Rim", 0.0, 1.0, 0.01, 0.55),
        // How full the rings are: gappy at rest, nearly every slot inked while it thinks.
        ParamDef::new("density", "Density", 0.0, 1.0, 0.01, 0.18),
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // The breath at rest, pinned by the face on its stepped clock (`crate::breath`).
        ParamDef::new("breath", "Breath", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("armed", "Armed", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: COLORS,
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
                ("spin", 0.2),
                ("density", 0.55),
                ("rim", 0.083),
                ("ring", 1.0),
            ],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.0),
                ("spin", 1.5),
                ("density", 0.8),
                ("rim", 0.357),
                ("ring", 0.8),
            ],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("spin", 0.3),
                ("density", 0.7),
                ("rim", 0.167),
                ("ring", 1.0),
            ],
            colors: &[],
        },
    ],
};

pub static CORONA: OrbStyle = OrbStyle {
    id: "cast/corona",
    label: "Corona",
    name: "Corona",
    note: "a sun in glyphs: a core that swells with the voice, turning rays, four curling arms while it thinks",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: concat!(include_str!("cast.wgsl"), include_str!("corona.wgsl")),
    params: &[
        ParamDef::rate("spin", "Turn", 0.0, 2.0, 0.01, 0.04),
        ParamDef::rate("tick", "Clock", 0.0, 2.0, 0.01, 1.0),
        ParamDef::rate("rim", "Rim's turn", 0.0, 1.0, 0.001, 0.0),
        ParamDef::new("ring", "Rim", 0.0, 1.0, 0.01, 0.55),
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // The breath at rest, pinned by the face on its stepped clock (`crate::breath`).
        ParamDef::new("breath", "Breath", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("armed", "Armed", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: COLORS,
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
                ("spin", 0.1),
                ("rim", 0.083),
                ("ring", 1.0),
            ],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.0),
                ("spin", 1.1),
                ("rim", 0.357),
                ("ring", 0.8),
            ],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("spin", 0.16),
                ("rim", 0.167),
                ("ring", 1.0),
            ],
            colors: &[],
        },
    ],
};

pub static HYPHAE: OrbStyle = OrbStyle {
    id: "cast/hyphae",
    label: "Hyphae",
    name: "Hyphae",
    note: "a mycelium in glyphs: threads wandering out and forking, their lit tips reaching with the voice",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: concat!(include_str!("cast.wgsl"), include_str!("hyphae.wgsl")),
    params: &[
        // The mycelium never turns (the family's turn, held at none).
        ParamDef::rate("spin", "Turn", 0.0, 2.0, 0.01, 0.0),
        ParamDef::rate("tick", "Clock", 0.0, 2.0, 0.01, 1.0),
        ParamDef::rate("rim", "Rim's turn", 0.0, 1.0, 0.001, 0.0),
        // How fast the threads grow, cells a second.
        ParamDef::rate("grow", "Growth", 0.0, 8.0, 0.01, 0.6),
        ParamDef::new("ring", "Rim", 0.0, 1.0, 0.01, 0.55),
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // The breath at rest, pinned by the face on its stepped clock (`crate::breath`).
        ParamDef::new("breath", "Breath", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("armed", "Armed", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: COLORS,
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
                ("grow", 2.0),
                ("rim", 0.083),
                ("ring", 1.0),
            ],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.0),
                ("grow", 6.0),
                ("rim", 0.357),
                ("ring", 0.8),
            ],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("grow", 3.0),
                ("rim", 0.167),
                ("ring", 1.0),
            ],
            colors: &[],
        },
    ],
};

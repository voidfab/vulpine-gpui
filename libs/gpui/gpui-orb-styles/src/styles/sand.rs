//! Sand (this repository's): Chladni sand on a round plate. The scenes' compute look (first in
//! `libs/gpui/gpui-components`, 100k grains on a vibrating plate) made a style the pickers offer: the sand gathers on
//! the nodal lines of the plate's standing modes. The voice drives it. The played reply's pitch picks the figure
//! (`pitch`, set by the face from the played-reply tap), its level drives how hard the sand dances, and silence lets it
//! settle on the lines. Without a pitch the state's own figure holds. Labs-only for now.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "sand",
    label: "Sand",
    name: "Sand",
    note: "Chladni sand on a round plate: the voice's pitch picks the figure, its level makes the sand dance, silence settles it",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: include_str!("sand.wgsl"),
    params: &[
        // The grains' orbit phase, in turns.
        ParamDef::rate("dance", "Dance", 0.0, 6.0, 0.01, 0.0),
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.9),
        // A quantizer (grains across the plate): never moved by a state.
        ParamDef::new("grains", "Grains", 30.0, 160.0, 1.0, 110.0),
        // The sand's band about a nodal line at rest, in units of the plate's field.
        ParamDef::new("spread", "Band", 0.02, 0.4, 0.005, 0.07),
        // The voice's pitch on a 0..1 log scale (80 Hz to 2.4 kHz): the face pins it from the played reply; the
        // presets give each state a figure of its own for when no pitch is heard.
        ParamDef::new("pitch", "Pitch", 0.0, 1.0, 0.005, 0.3),
        // The state weights (each 1 in its own state, gliding on the driver's spring) and the voice's onsets (pinned by
        // the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("tint", "Sand", "#d8c9a4"),
        ColorDef::new("deep", "Plate", "#2a2f38"),
    ],
    // Each state in the family language: pale sand on slate at rest, teal while it listens, violet while it thinks (a
    // slow figure), amber while it speaks (the sand dancing hard).
    presets: &[
        StatePreset {
            state: Idle,
            params: &[("pitch", 0.3)],
            colors: &[("tint", "#d8c9a4"), ("deep", "#2a2f38")],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("dance", 0.7), ("pitch", 0.42)],
            colors: &[("tint", "#8fe0d4"), ("deep", "#1c3a44")],
        },
        StatePreset {
            state: Thinking,
            params: &[("think", 1.0), ("dance", 0.3), ("pitch", 0.55)],
            colors: &[("tint", "#c9b8ff"), ("deep", "#2a2450")],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("dance", 1.4), ("pitch", 0.5)],
            colors: &[("tint", "#ffd29a"), ("deep", "#4a2c24")],
        },
    ],
};

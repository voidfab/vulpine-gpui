//! Ripple (this repository's): rings spread from the centre of a round pond on each syllable of the
//! voice. The scenes' FDTD ripple made a style the pickers offer: the level the voice had at the onset sets the ring's
//! amplitude, the pitch it had sets the ring's spacing, silence is flat water. The face keeps the rings
//! (`crate::trail`) and pins them as `ring0..ring3`. Labs-only for now.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "ripple",
    label: "Ripple",
    name: "Ripple",
    note: "Rings spread from the centre on each syllable: the level sets how tall, the pitch sets how tight, silence is flat water",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: include_str!("ripple.wgsl"),
    params: &[
        // The thinking ring's phase, in turns.
        ParamDef::rate("drift", "Drift", 0.0, 4.0, 0.01, 0.0),
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.9),
        // The voice's pitch on a 0..1 log scale (80 Hz to 2.4 kHz): the face pins it from the played reply (the
        // presets hold it for when none is heard). A style must declare it for the face to ease and keep the pitch.
        ParamDef::new("pitch", "Pitch", 0.0, 1.0, 0.005, 0.4),
        // The last four rings, packed by the face from the voice (`crate::trail`): never set by hand or by a state.
        ParamDef::new("ring0", "Ring 1", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("ring1", "Ring 2", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("ring2", "Ring 3", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("ring3", "Ring 4", 0.0, 16_777_215.0, 1.0, 0.0),
        // The state weights (each 1 in its own state, gliding on the driver's spring) and the voice's onsets (pinned by
        // the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("tint", "Ripple", "#9fd8ff"),
        ColorDef::new("deep", "Water", "#10243a"),
    ],
    // Each state in the family language: cool blue water at rest, teal while it listens, violet while it thinks (the
    // slow ring), amber while it speaks (the rings warm as the fox talks).
    presets: &[
        StatePreset {
            state: Idle,
            params: &[],
            colors: &[("tint", "#9fd8ff"), ("deep", "#10243a")],
        },
        StatePreset {
            state: Listening,
            // The drift clock runs while it listens, for the quiet room's three slow rings.
            params: &[("listen", 1.0), ("drift", 0.9)],
            colors: &[("tint", "#8fe0d4"), ("deep", "#0f3038")],
        },
        StatePreset {
            state: Thinking,
            params: &[("think", 1.0), ("drift", 0.6)],
            colors: &[("tint", "#c9b8ff"), ("deep", "#221a48")],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0)],
            colors: &[("tint", "#ffd29a"), ("deep", "#3a2218")],
        },
    ],
};

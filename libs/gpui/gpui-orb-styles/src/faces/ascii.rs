//! ASCII (this repository's): the fox face drawn live in a terminal's character cells, a Cast face (the family
//! that draws in glyphs). The design is [`super::ascii_grid`]'s: the fox re-derived from the Vulpi Mark's proportions
//! on a 32 x 16 grid of tall cells, each cell's character picked by its light from a ramp ordered by the glyphs' dots,
//! in a 5 x 7 dot font drawn in this repository.
//!
//! - **Idle** the face sleeps: a dim silhouette, the eyes shut, nothing moving, so a resting window asks for no frame.
//! - **Waking** (`wake`, 0 at idle and 1 in every other state, gliding on the driver's spring) runs cellfx's eyes-first
//!   order (`cellfx::Order::lead`): the eyes open first, whole, then the face lights in rings out from between them,
//!   a front of light crossing each cell as it turns. Back to idle it goes dark the other way, the eyes last.
//! - **Listening** the ears and the rim of the head lift with the user's voice; **armed** (the wake word heard) the
//!   eyes burn; **thinking** a scan line sweeps the rows and the pupils glance from side to side; **speaking** the mouth
//!   opens with the voice and a pulse runs down the forehead's circuit line. It blinks every few seconds while awake.
//! - **Colour** is the brand's: the coat in the vulpi blues on the dark ink, the eyes and the circuit line in the fox
//!   orange; `opal` 1 lays Opal's spectrum (`crate::opal`) over the coat, rippling out from the eyes.
//! - **Reduce Motion** draws the state's still: no reveal travel (the face is lit at once), no blink, no scan.
//!
//! The eyes-first idea is arakun's (AGPL-3.0): technique only, re-derived; none of its code, glyph tables or numbers.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

/// The face's screen: a terminal's rounded corners, a share of its side.
pub const SCREEN_CORNER: f32 = 0.12;

pub static ASCII: OrbStyle = OrbStyle {
    id: "cast/ascii",
    label: "ASCII",
    name: "ASCII",
    note: "the fox in a terminal's characters: it wakes from the eyes, its ears lift as you speak and its mouth moves with the voice",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: concat!(
        include_str!("../opal.wgsl"),
        include_str!("ascii_grid.wgsl"),
        include_str!("ascii.wgsl")
    ),
    params: &[
        // The face's own clock, seconds a second (the blinks and the glances; it stops with the face at rest).
        ParamDef::rate("tick", "Clock", 0.0, 2.0, 0.01, 1.0),
        // The thinking scan line, sweeps a second.
        ParamDef::rate("scan", "Scan", 0.0, 2.0, 0.01, 0.0),
        // 0 asleep, 1 awake: the eyes-first reveal's progress.
        ParamDef::new("wake", "Awake", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("armed", "Armed", 0.0, 1.0, 0.01, 0.0),
        // Opal's spectrum over the coat (0 the brand's blues).
        ParamDef::new("opal", "Opal", 0.0, 1.0, 0.01, 0.0),
        // The front of light that crosses a cell as it wakes.
        ParamDef::new("front", "Front", 0.0, 1.0, 0.01, 0.8),
        // The breath at rest, pinned by the face on its stepped clock (`crate::breath`).
        ParamDef::new("breath", "Breath", 0.0, 1.0, 0.01, 0.0),
        // 1 for the one step an eye peeks open while it sleeps.
        ParamDef::new("peek", "Peek", 0.0, 1.0, 1.0, 0.0),
    ],
    colors: &[
        ColorDef::new("field", "Screen", "#080a22"),
        ColorDef::new("deep", "Shadow", "#0b3f94"),
        ColorDef::new("body", "Coat", "#2a5fd0"),
        ColorDef::new("cyan", "Ears", "#28cefc"),
        ColorDef::new("ice", "Muzzle", "#d7f2fc"),
        ColorDef::new("accent", "Eyes", "#ff7a3d"),
    ],
    presets: &[
        StatePreset {
            state: Idle,
            params: &[],
            colors: &[],
        },
        StatePreset {
            state: Listening,
            params: &[("wake", 1.0), ("listen", 1.0)],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[("wake", 1.0), ("think", 1.0), ("scan", 0.55)],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[("wake", 1.0), ("talk", 1.0)],
            colors: &[],
        },
    ],
};

#[cfg(test)]
#[path = "ascii_tests.rs"]
mod tests;

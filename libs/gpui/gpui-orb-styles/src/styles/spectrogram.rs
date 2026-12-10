//! Spectrogram (this repository's): a band across the orb that scrolls the last two seconds of the voice, time
//! left to right and frequency up, the loudness as brightness. The scenes' spectrogram strip made a style the pickers
//! offer. The face keeps the columns (`crate::trail`) and pins them as `col0..col11` and `slide`; a column is
//! the played reply's level and pitch painted as a voiced spectrum (a true spectrum is a next slice). Labs-only for
//! now.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "spectrogram",
    label: "Spectrogram",
    name: "Spectrogram",
    note: "A band across the orb scrolls the last two seconds of the voice: time left to right, pitch up, loudness as light",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: include_str!("spectrogram.wgsl"),
    params: &[
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.9),
        // The voice's pitch on a 0..1 log scale (80 Hz to 2.4 kHz): the face pins it from the played reply (the
        // presets hold it for when none is heard). A style must declare it for the face to ease and keep the pitch.
        ParamDef::new("pitch", "Pitch", 0.0, 1.0, 0.005, 0.4),
        // The columns, two params to a column (the lower and the upper eight of its 16 bands, 3 bits each), and how far
        // the next one has come: packed by the face from the voice (`crate::trail`), never set by hand or by a state.
        ParamDef::new("col0", "Bands 1", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col1", "Bands 2", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col2", "Bands 3", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col3", "Bands 4", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col4", "Bands 5", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col5", "Bands 6", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col6", "Bands 7", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col7", "Bands 8", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col8", "Bands 9", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col9", "Bands 10", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col10", "Bands 11", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col11", "Bands 12", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col12", "Bands 13", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col13", "Bands 14", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col14", "Bands 15", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col15", "Bands 16", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col16", "Bands 17", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col17", "Bands 18", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col18", "Bands 19", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col19", "Bands 20", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col20", "Bands 21", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col21", "Bands 22", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col22", "Bands 23", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col23", "Bands 24", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col24", "Bands 25", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col25", "Bands 26", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col26", "Bands 27", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col27", "Bands 28", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col28", "Bands 29", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col29", "Bands 30", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col30", "Bands 31", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("col31", "Bands 32", 0.0, 16_777_215.0, 1.0, 0.0),
        ParamDef::new("slide", "Slide", 0.0, 1.0, 0.01, 0.0),
        // The state weights (each 1 in its own state, gliding on the driver's spring) and the voice's onsets (pinned by
        // the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("tint", "Trace", "#7dffb0"),
        ColorDef::new("deep", "Plate", "#0b1a14"),
    ],
    // Each state in the family language: green phosphor at rest, teal while it listens, violet while it thinks, amber
    // while it speaks.
    presets: &[
        StatePreset {
            state: Idle,
            params: &[],
            colors: &[("tint", "#7dffb0"), ("deep", "#0b1a14")],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0)],
            colors: &[("tint", "#8fe0d4"), ("deep", "#0c262c")],
        },
        StatePreset {
            state: Thinking,
            params: &[("think", 1.0)],
            colors: &[("tint", "#c9b8ff"), ("deep", "#1a1638")],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0)],
            colors: &[("tint", "#ffd29a"), ("deep", "#2a1810")],
        },
    ],
};

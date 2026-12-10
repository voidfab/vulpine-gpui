//! Bloom (this repository's): the Glyph's SVG face, Bloom variant, drawn
//! natively. The page's SVG is the reference for the look, in its own 100-unit view box.
//!
//! A rosette of line-art petals round a lit core. How far it is open tells the state: a closed bud at rest (breathing,
//! its petals swell and its core glows once a breath), opening with the user's voice while it listens, wide open with
//! every tip lit once the wake word is heard, a crest of opening running round the ring while it thinks, half open and
//! swelling with the voice while it speaks. With the mic off it is its own sleep, as on the page: the bud shut and
//! grey, so it does not sleep behind the hex shutter.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "phonogram/bloom",
    label: "Bloom",
    name: "Bloom",
    note: "a rosette of line-art petals round a lit core, opening with the voice",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: include_str!("bloom.wgsl"),
    params: &[
        // The thinking crest's run round the ring, in turns a second.
        ParamDef::rate("turn", "Crest", 0.0, 1.0, 0.01, 0.0),
        // The rosette's own slow turn while it thinks (the page's 9 degrees a second).
        ParamDef::rate("spin", "Turn", 0.0, 0.2, 0.005, 0.0),
        // The ripple from petal to petal while it speaks (the page's 5.2 radians a second).
        ParamDef::rate("pulse", "Ripple", 0.0, 2.0, 0.01, 0.83),
        // How open the petals are with no voice, and how much further the voice opens them.
        ParamDef::new("open", "Open", 0.0, 1.0, 0.01, 0.04),
        ParamDef::new("gain", "Voice opens", 0.0, 1.0, 0.01, 0.0),
        // The crest's height.
        ParamDef::new("wave", "Crest height", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("tips", "Tips", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("core", "Core", 0.0, 1.0, 0.01, 0.25),
        ParamDef::new("swell", "Voice lights core", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("armed", "Armed", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("mute", "Mic off", 0.0, 1.0, 0.01, 0.0),
        // The breath at rest, pinned by the face on its stepped clock (`crate::breath`): the bud's petals swell open a
        // little and its core glows, then close again.
        ParamDef::new("breath", "Breath", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("ink", "Line", "#e8c48c"),
        ColorDef::new("light", "Light", "#f4dfbe"),
        ColorDef::new("ember", "Core", "#c18b47"),
        ColorDef::new("field", "Ground", "#0f0a07"),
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
                ("open", 0.22),
                ("gain", 0.72),
                ("tips", 0.15),
                ("core", 0.35),
            ],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("open", 0.28),
                ("wave", 0.5),
                ("turn", 0.32),
                ("spin", 0.025),
                ("tips", 0.1),
                ("core", 0.55),
            ],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("open", 0.5),
                ("gain", 0.5),
                ("tips", 0.2),
                ("core", 0.55),
                ("swell", 0.45),
            ],
            colors: &[],
        },
    ],
};

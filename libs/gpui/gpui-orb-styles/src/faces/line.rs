//! Line (this repository's): the Glyph's SVG face, Line variant, drawn
//! natively. The page's SVG is the reference for the look, in its own 100-unit view box.
//!
//! A turntable in line art. The arm's swing tells the state: lifted and parked at rest (breathing, it lifts a hair and
//! settles back once a breath), swung in while it listens (a ring round the record following the user's voice), dropped
//! to the lead-in with the stylus lit once the wake word is heard, further in over a slowly turning record while it
//! thinks, and on the playing record while it speaks, bands of light crossing the grooves with the voice. With the mic
//! off it is its own sleep, as on the page: the arm swung out past its rest and the drawing in grey, so it does not
//! sleep behind the hex shutter.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "phonogram/line",
    label: "Line",
    name: "Line",
    note:
        "a turntable in line art: the arm swings in to listen and plays a record lit by the voice",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: include_str!("line.wgsl"),
    params: &[
        // The record's turn, in turns a second (the page's 6 s a turn thinking, 1.8 s playing); a held clock holds
        // the record's angle, as the page's paused animation does.
        ParamDef::rate("spin", "Record", 0.0, 1.0, 0.005, 0.0),
        // The voice's bands crossing the grooves, in record-widths a second.
        ParamDef::rate("band", "Bands", 0.0, 2.0, 0.01, 0.0),
        // The ring's slow breath (the page's 3.4 s).
        ParamDef::rate("breath", "Breath", 0.0, 1.0, 0.005, 0.295),
        // The arm's swing in degrees from its rest, towards the record.
        ParamDef::new("arm", "Arm", -5.0, 19.0, 0.1, 0.0),
        // 0 the arm lifted, 1 its stylus on the record.
        ParamDef::new("down", "Stylus down", 0.0, 1.0, 0.01, 0.0),
        // The lead-in arc's light.
        ParamDef::new("lead", "Lead-in", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("armed", "Armed", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("mute", "Mic off", 0.0, 1.0, 0.01, 0.0),
        // The breath at rest (`crate::breath::SETTLE`: its `breath` above is the ring's own clock), pinned by the face
        // on its stepped clock: the lifted tonearm rises a hair and swings out, then settles back on its rest.
        ParamDef::new("settle", "Settle", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("ink", "Line", "#e8c48c"),
        ColorDef::new("light", "Light", "#f2dcb9"),
        ColorDef::new("label", "Label", "#bd8641"),
        ColorDef::new("field", "Record", "#0f0a07"),
    ],
    presets: &[
        StatePreset {
            state: Idle,
            params: &[],
            colors: &[],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("arm", 6.0)],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("arm", 13.0),
                ("down", 1.0),
                ("spin", 0.165),
                ("lead", 0.75),
            ],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("arm", 19.0),
                ("down", 1.0),
                ("spin", 0.555),
                ("band", 0.6),
                ("lead", 0.35),
            ],
            colors: &[],
        },
    ],
};

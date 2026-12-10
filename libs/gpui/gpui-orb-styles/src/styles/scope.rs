//! Scope (this repository's): a phosphor oscilloscope. The CRT and display-emulation family's "phosphor scope in
//! the orb's speaking state" spike made a style: the voice is the trace.
//!
//! Round dark glass with a faint graticule. At rest a low ripple; listening, the trace rises with the user's level;
//! thinking, the scope turns to X-Y and draws a slow Lissajous figure; speaking, the agent's level drives the trace
//! and a playhead sweeps the glass, the phosphor brightest just behind it. Labs-only for now.
//!
//! Speaking with a host that feeds the reply's real samples (`crate::wave`, the renderer's `set_wave`), the glass draws
//! the voice itself: the edge-triggered waveform over a delay-embedded phase portrait, each with its afterglow. A host
//! with no tap, listening, thinking and Reduce Motion draw the synthesized trace as before. The technique is
//! scope-tui's (MIT); the code is re-derived.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "scope",
    label: "Scope",
    name: "Scope",
    note: "a phosphor oscilloscope: the voice as a glowing trace on round glass, a playhead sweeping while it speaks",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: include_str!("scope.wgsl"),
    params: &[
        // The trace's phase, the playhead's sweep and the X-Y figure's turn, each in turns.
        ParamDef::rate("run", "Run", 0.0, 3.0, 0.01, 0.15),
        ParamDef::rate("sweep", "Sweep", 0.0, 2.0, 0.01, 0.0),
        ParamDef::rate("turn", "Turn", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.9),
        ParamDef::new("amp", "Resting ripple", 0.0, 0.3, 0.005, 0.035),
        ParamDef::new("swing", "Voice swing", 0.0, 0.9, 0.01, 0.0),
        ParamDef::new("width", "Trace width", 0.5, 3.0, 0.01, 1.0),
        ParamDef::new("halo", "Halo", 0.0, 2.0, 0.01, 1.0),
        ParamDef::new("light", "Light", 0.2, 2.0, 0.01, 0.85),
        ParamDef::new("grid", "Graticule", 0.0, 2.0, 0.01, 1.0),
        // The state weights (each 1 in its own state, gliding on the driver's spring) and the voice's onsets (pinned by
        // the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // The hue-kept glow in place of the cut at white; on by default, 0 is the cut.
        ParamDef::new("glow", "Hue-kept glow", 0.0, 1.0, 0.01, 1.0),
    ],
    colors: &[
        ColorDef::new("trace", "Trace", "#7fb39a"),
        ColorDef::new("glass", "Glass", "#0b1512"),
    ],
    // The family's language on a tube: a dim grey-green ripple at rest; listening teal, the trace rising with your
    // level; thinking violet, the X-Y figure turning; speaking P1 phosphor green, the playhead sweeping.
    presets: &[
        StatePreset {
            state: Idle,
            params: &[("run", 0.15), ("amp", 0.035), ("light", 0.85)],
            colors: &[("trace", "#7fb39a"), ("glass", "#0b1512")],
        },
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("run", 0.45),
                ("amp", 0.05),
                ("swing", 0.5),
                ("light", 1.0),
            ],
            colors: &[("trace", "#5ec8c0"), ("glass", "#081417")],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.0),
                ("run", 0.2),
                ("turn", 0.14),
                ("amp", 0.04),
                ("light", 0.95),
            ],
            colors: &[("trace", "#b9a6ff"), ("glass", "#0e0c1c")],
        },
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("run", 0.8),
                ("sweep", 0.6),
                ("amp", 0.06),
                ("swing", 0.6),
                ("light", 1.1),
            ],
            colors: &[("trace", "#8dffa8"), ("glass", "#07140c")],
        },
    ],
};

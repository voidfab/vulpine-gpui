//! Signal (this repository's): the web Glyph's Signal look drawn natively on the registry's face. Every web-era orb
//! look moved behind Labs once the orb and its mic-off were ported to native. The web look is the reference for the
//! look, not a pixel target.
//!
//! A sphere of light cut into fine horizontal bands that slide sideways with the voice, a cyan and magenta fringe on
//! its rim; each onset of the voice tears it (two or three bands thrown, the channels split). The picture is drawn by a
//! beam. Every band is a scan line as wide and as hot as the sphere is bright there, with a phosphor glow about it; the
//! voice rides down the raster as a travelling displacement and no longer lifts the light or swells the sphere;
//! thinking, the beam's head runs down the bands and its wake cools behind it. With the mic off it is no signal: the
//! still sphere through a 4 x 4 ordered dither in the web look's no-signal grey, on a cell grid locked to the target's
//! pixels, instead of the shared grey fade. That is its own sleep, so it does not sleep behind the hex shutter
//! (`crate::shutter::sleeps_behind_shutter`).

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "signal",
    label: "Signal",
    name: "Signal",
    note: "a sphere of light in bands that slide with the voice; the mic off, a still grey dither",
    provenance: Provenance::Vulpine,
    labs: false,
    frag: include_str!("signal.wgsl"),
    params: &[
        // The bands' slow wave and their slide, in turns (the web look's 0.25 turns a second x flow_scale).
        ParamDef::rate("drift", "Drift", 0.0, 4.0, 0.01, 0.25),
        // Thinking's scan line, in turns of the sphere's height.
        ParamDef::rate("scan", "Scan", 0.0, 3.0, 0.01, 0.0),
        ParamDef::new("jitter", "Band slide", 0.0, 3.0, 0.01, 1.0),
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.9),
        // At rest 0, so a voice never grows the sphere (0.05 is the look before).
        ParamDef::new("swell", "Swell", 0.0, 0.3, 0.005, 0.0),
        // A quantizer: never moved by a state (a gliding band count pops instead of fading).
        ParamDef::new("bands", "Bands", 12.0, 72.0, 1.0, 36.0),
        ParamDef::new("gap", "Band gap", 0.0, 0.6, 0.01, 0.25),
        ParamDef::new("energy", "Light", 0.2, 2.0, 0.01, 1.0),
        ParamDef::new("core", "Core", 0.0, 2.0, 0.01, 1.0),
        ParamDef::new("rim", "Fringe", 0.0, 2.0, 0.01, 0.9),
        // The state weights (each 1 in its own state, gliding on the driver's spring), the voice's onsets (pinned by
        // the face, `face::KICK`) and the mic off (`face::MUTE`, 1 while the mic is off): this style draws its own.
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("mute", "Mic off", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("tint", "Light", "#a9bccf"),
        ColorDef::new("deep", "Shade", "#34465a"),
    ],
    // Each state in the family language: a cool, dim held signal at rest; listening in the web look's own teal pair
    // (Tidewater's [orb.signal]), the hum bar rolling and your level bending the raster; thinking violet, the beam's
    // head running down the bands; speaking amber, the bands thrown by the voice and the guns parting.
    presets: &[
        StatePreset {
            state: Idle,
            params: &[("drift", 0.25), ("jitter", 1.0), ("energy", 0.6)],
            colors: &[("tint", "#a9bccf"), ("deep", "#34465a")],
        },
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("drift", 0.2),
                ("jitter", 0.8),
                ("energy", 0.92),
            ],
            colors: &[("tint", "#5ec8c0"), ("deep", "#3b6f9c")],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.0),
                ("drift", 0.12),
                ("scan", 0.55),
                ("jitter", 0.35),
                ("energy", 0.85),
            ],
            colors: &[("tint", "#b9a6ff"), ("deep", "#3f3384")],
        },
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("drift", 0.4),
                ("jitter", 1.5),
                ("energy", 0.98),
            ],
            colors: &[("tint", "#ffd29a"), ("deep", "#8a4f35")],
        },
    ],
};

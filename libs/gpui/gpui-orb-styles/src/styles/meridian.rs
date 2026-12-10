//! Meridian: voice-ring's signal, "a wireframe of great circles; a voice deforms it like a skin", ported from
//! Libraries.dev's packages/voice-ring (src/engine/signal.ts and what it calls in core.ts; MIT, Copyright (c) 2026
//! Jakub Antalik; the notice is `LICENSE-voice-ring`).
//!
//! Not this crate's Signal: Signal (`signal.rs`) is a banded lit sphere, the web Glyph's look made native. Meridian is
//! line work: eight great circles (fewer on a small orb) tumbling about the sphere, each at its own rate, and two rim
//! rings facing the viewer, seen turned and raised so the far side of every line falls away; one skin field (Aura's,
//! `skin.wgsl`) bends the whole wireframe together, broad lobes on the lows and a finer ripple on the mids, its shape
//! on the slow envelopes (`voice_soft`, `voice_soft_lo`, `voice_soft_mid`, `crate::voice_shape`) and its kick on the
//! fast level. Drawn per pixel (`meridian.wgsl`).
//!
//! The states: at rest the wireframe still; listening the user's voice swells and bends it; thinking the sphere drawn
//! in while its circles race; speaking the agent's voice. Opal colours its lines round the ring with a soft bloom.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "meridian",
    label: "Meridian",
    name: "Meridian",
    note: "a wireframe of great circles tumbling about a sphere; the voice bends it like a skin",
    provenance: Provenance::Port("voice-ring"),
    labs: true,
    frag: concat!(
        include_str!("../opal.wgsl"),
        include_str!("../skin.wgsl"),
        include_str!("voice_ring.wgsl"),
        include_str!("meridian.wgsl")
    ),
    params: &[
        // The voice clock (upstream's `drive`, orb seconds): the driver runs it with the agent's level, on top of the
        // ambient pace the shader adds (upstream's driveGain x speed, 2 x 1.6).
        ParamDef::rate("drive", "Voice pace", 0.0, 12.0, 0.01, 3.2),
        // The lines' width (upstream's lineW, a multiple), Opal's bloom, and how far the voice grows and bends it.
        ParamDef::new("line", "Line", 0.3, 3.0, 0.01, 1.0),
        ParamDef::new("bloom", "Bloom", 0.0, 2.0, 0.01, 0.35),
        ParamDef::new("zoom", "Voice grow", 0.0, 0.5, 0.01, 0.06),
        ParamDef::new("deform", "Bend", 0.0, 3.0, 0.01, 1.0),
        // The voice's highs and its slow envelopes, pinned by the face (`crate::voice_shape`).
        ParamDef::new("voice_hi", "Highs", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_soft", "Phrase", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_soft_lo", "Phrase lows", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_soft_mid", "Phrase mids", 0.0, 1.0, 0.01, 0.0),
        // How far upstream's frame is magnified, as its radius in the stage's half side (upstream's own: 0.6).
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.7),
        // Ink (0, upstream's grey on the dark substrate) or Opal (1, the ported spectrum,
        // src/opal.rs).
        ParamDef::new("palette", "Opal", 0.0, 1.0, 1.0, 1.0),
        // Opal's ramp (0 the gold crown, 1 the vulpine orange beside the coral, 2 the orange crown), its wide colour
        // (pinned by OrbFace::set_wide_gamut), its grade and its sway.
        ParamDef::new("ramp", "Ramp", 0.0, 2.0, 1.0, 1.0),
        ParamDef::new("wide", "Wide colour", 0.0, 1.0, 1.0, 0.0),
        ParamDef::new("hue", "Hue turn", -180.0, 180.0, 1.0, 0.0),
        ParamDef::new("chroma", "Colourfulness", 0.0, 2.0, 0.01, 1.0),
        ParamDef::new("drift", "Colour drift", 0.0, 2.0, 0.01, 1.0),
        // The dark glass the marks lie on: its radius (the registry's body) and its opacity.
        ParamDef::new("glass", "Glass radius", 0.3, 1.0, 0.01, 0.9),
        ParamDef::new("ground", "Glass", 0.0, 1.0, 0.01, 1.0),
        // The state weights, the voice's onsets and the mic off (`face::MUTE`: Opal's colours live in the WGSL).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("mute", "Mic off", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        // Opal's vulpine stop (#ff5a00 on an 8-bit surface; its Display P3 twin pinned on a wide one) and the ink.
        ColorDef::new("vulpine", "Vulpine orange", "#ff5a00"),
        ColorDef::new("ink", "Ink", "#ffffff"),
    ],
    presets: &[
        StatePreset {
            state: Idle,
            params: &[],
            colors: &[],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("hue", -28.0)],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[("think", 1.0), ("drive", 5.9)],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("hue", 18.0)],
            colors: &[],
        },
    ],
};

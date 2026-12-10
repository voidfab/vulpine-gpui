//! Swell: voice-ring's swell, "a halftone sphere of drifting clouds; a voice bulges its surface", ported from
//! Libraries.dev's packages/voice-ring (src/engine/swell.ts and what it calls in core.ts; MIT, Copyright (c) 2026 Jakub
//! Antalik; the notice is `LICENSE-voice-ring`).
//!
//! About nine hundred dots on a Fibonacci sphere (fewer on a small orb), turning and raised, each sized by its depth and
//! by two octaves of cloud drifting through the surface, so the clouds read as halftone rather than light; the voice
//! swells the sphere, bulges it (the lows broad lobes, the mids and highs a finer ripple) and runs the clouds on the
//! voice clock, and a bulging dot grows. Drawn per pixel (`swell.wgsl`, on `voice_ring.wgsl` and Opal's spectrum).
//!
//! The states, on upstream's own motion: at rest the sphere still; listening the user's voice swells it, the spectrum a
//! little cooler, and in a quiet room its clouds run deeper through the dots and drift a little faster (on the bar);
//! thinking (upstream's processing) the sphere drawn in and a bright band swept pole to pole; speaking the agent's
//! voice, a touch warmer. The face pins the bands (`voice_lo`, `voice_mid`, `voice_hi`, `crate::voice_shape`).

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "swell",
    label: "Swell",
    name: "Swell",
    note: "a halftone sphere of drifting cloud set in dots; the voice swells and bulges it",
    provenance: Provenance::Port("voice-ring"),
    labs: true,
    frag: concat!(
        include_str!("../opal.wgsl"),
        include_str!("voice_ring.wgsl"),
        include_str!("swell.wgsl")
    ),
    params: &[
        // The voice clock (upstream's `drive`, orb seconds): the driver runs it with the agent's level, on top of the
        // ambient pace the shader adds (upstream's driveGain x speed, 2.4 x 1.4).
        ParamDef::rate("drive", "Voice pace", 0.0, 12.0, 0.01, 3.36),
        // The dots' size (upstream's dotSize) and how far the voice swells the sphere and bulges it (upstream's zoom and
        // deform).
        ParamDef::new("size", "Dot size", 0.3, 2.0, 0.01, 1.0),
        ParamDef::new("zoom", "Voice grow", 0.0, 0.5, 0.01, 0.1),
        ParamDef::new("deform", "Bulge", 0.0, 3.0, 0.01, 1.0),
        // The voice's three bands, pinned by the face (`crate::voice_shape`).
        ParamDef::new("voice_lo", "Lows", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_mid", "Mids", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_hi", "Highs", 0.0, 1.0, 0.01, 0.0),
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
            // The clouds drift a little faster while it listens (and run deeper: `swell.wgsl`'s quiet room)
            params: &[("listen", 1.0), ("hue", -28.0), ("drive", 4.5)],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[("think", 1.0), ("drive", 5.8)],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("hue", 18.0)],
            colors: &[],
        },
    ],
};

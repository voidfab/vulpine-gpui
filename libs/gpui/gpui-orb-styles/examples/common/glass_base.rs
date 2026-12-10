//! Glass as it was originally (the refractive ball under a turning studio), for the "today | yours" film: its shader is
//! `src/fixtures/glass_before_mercury/glass.wgsl` and this is the schema that shader reads.

use vulpine_gpui_orb_styles::OrbState::{Idle, Listening, Speaking, Thinking};
use vulpine_gpui_orb_styles::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static GLASS: OrbStyle = OrbStyle {
    id: "glass",
    label: "Glass",
    name: "Glass",
    note: "a refractive glass ball: the studio it bends turns slowly, its rim lights with the mic and its key with the voice",
    provenance: Provenance::Port("glass"),
    labs: true,
    frag: include_str!("../../src/fixtures/glass_before_mercury/glass.wgsl"),
    params: &[
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.9),
        ParamDef::new("swell", "Swell", 0.0, 0.2, 0.005, 0.03),
        ParamDef::new("ior", "Index of refraction", 1.1, 2.4, 0.01, 1.5),
        // The spread of the three colour paths; at 0 one path is traced.
        ParamDef::new("dispersion", "Dispersion", 0.0, 4.0, 0.05, 0.0),
        ParamDef::new("absorb", "Absorption", 0.0, 3.0, 0.05, 1.1),
        // A quantizer: never moved by a state.
        ParamDef::new("steps", "March steps", 24.0, 160.0, 1.0, 64.0),
        // The studio's turn, radians a second; the driver integrates it, so a change of speed never jumps.
        ParamDef::rate("yaw", "Turn", 0.0, 2.0, 0.01, 0.12),
        // The strip light's sweep, in radians; a clock too.
        ParamDef::rate("sweep", "Strip sweep", 0.0, 2.0, 0.01, 0.0),
        ParamDef::new("key", "Key light", 0.0, 10.0, 0.1, 5.0),
        ParamDef::new("rim", "Rim light", 0.0, 10.0, 0.1, 3.0),
        ParamDef::new("exposure", "Exposure", 0.2, 3.0, 0.01, 1.25),
        // The state weights (each 1 in its own state, gliding on the driver's spring) and the voice's onsets.
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("key", "Key light", "#cfe2ff"),
        ColorDef::new("rim", "Rim light", "#7fb4ff"),
        ColorDef::new("top", "Studio top", "#26364c"),
        ColorDef::new("bottom", "Studio floor", "#05070c"),
        ColorDef::new("glass", "Glass", "#a8c8e8"),
    ],
    // Each state in the family language: blue-steel glass at rest (no dispersion: one path, the still's look); teal
    // while it listens, the rim up with your level; violet while it thinks, the studio turning and its strip sweeping;
    // amber while it speaks, the key up with the voice and the colours split.
    presets: &[
        StatePreset {
            state: Idle,
            params: &[("yaw", 0.12), ("dispersion", 0.0), ("key", 5.0), ("rim", 3.0)],
            colors: &[
                ("key", "#cfe2ff"),
                ("rim", "#7fb4ff"),
                ("top", "#26364c"),
                ("bottom", "#05070c"),
                ("glass", "#a8c8e8"),
            ],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("yaw", 0.2), ("dispersion", 1.0), ("rim", 4.5)],
            colors: &[
                ("key", "#d8fff6"),
                ("rim", "#5ee0c8"),
                ("top", "#123c40"),
                ("bottom", "#030a0c"),
                ("glass", "#a0e6dc"),
            ],
        },
        StatePreset {
            state: Thinking,
            params: &[("think", 1.0), ("yaw", 0.6), ("sweep", 0.8), ("dispersion", 1.6)],
            colors: &[
                ("key", "#e8dcff"),
                ("rim", "#a78bff"),
                ("top", "#2a1f5c"),
                ("bottom", "#07040f"),
                ("glass", "#c4b4ff"),
            ],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("yaw", 0.3), ("dispersion", 2.4), ("key", 7.0)],
            colors: &[
                ("key", "#fff0d4"),
                ("rim", "#ff9a5c"),
                ("top", "#4a2a18"),
                ("bottom", "#0c0603"),
                ("glass", "#ffd2a0"),
            ],
        },
    ],
};

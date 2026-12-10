//! SHDR-14 (orbkit, MIT): a lit plasma dome quantized to chunky two-tone pixels. Ported from orbkit's
//! `orbs/orbs/shdr-14.tsx` (GLSL ES 1.0 to WGSL); the MIT notice is `libs/gpui/gpui-orb-styles/LICENSE-orbkit`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "dither",
    label: "Dither",
    name: "Dither",
    note: "a lit plasma dome quantized to chunky two-tone pixels",
    provenance: Provenance::Orbkit("shdr-14"),
    labs: false,
    frag: include_str!("dither.wgsl"),
    params: &[
        ParamDef::rate("speed", "Wave speed", 0.015, 10.0, 0.05, 0.5),
        ParamDef::rate("spin", "Roll", 0.0, 5.0, 0.03, 0.15),
        ParamDef::new("radius", "Radius", 0.15, 3.0, 0.015, 0.9),
        ParamDef::new("cells", "Grid cells", 32.0, 320.0, 2.0, 140.0),
        ParamDef::new("levels", "Tone steps", 2.0, 8.0, 1.0, 3.0),
        ParamDef::new("scale", "Wave scale", 0.3, 12.0, 0.1, 1.5),
        ParamDef::new("plasma", "Wave amount", 0.0, 3.0, 0.015, 0.9),
        ParamDef::new("light", "Key light", 0.0, 3.0, 0.015, 0.9),
        ParamDef::new("rim", "Rim light", 0.0, 3.0, 0.015, 0.35),
        ParamDef::new("gain", "Brightness", 0.05, 5.0, 0.05, 1.0),
        ParamDef::new("contrast", "Contrast", 0.15, 10.0, 0.05, 1.1),
        // The listening and speaking weights (each is 1 in its own state; they glide on the driver's spring) and the
        // voice's onsets (pinned by the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("ink", "Ink", "#101426"),
        ColorDef::new("paper", "Paper", "#cfe6ff"),
    ],
    // Staged in the family language: thinking churns the plasma in place while the light freezes, speaking sweeps
    // the light fast and brightens the ladder. `cells` and `levels` never move between states: both quantize, and a
    // gliding quantizer pops instead of fading. Ink/paper carry the at-a-glance read: cool print at rest,
    // violet-blue while computing, warm amber while answering.
    presets: &[
        // listening: the roll slows and the waves flatten, so the centre filling in with your level and the rings
        // falling in from the rim carry the picture
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("speed", 0.35),
                ("spin", 0.05),
                ("plasma", 0.65),
                ("contrast", 1.0),
            ],
            colors: &[],
        },
        // calm: waves rolling slowly, dome barely turning
        StatePreset {
            state: Idle,
            params: &[
                ("speed", 0.5),
                ("spin", 0.15),
                ("plasma", 0.9),
                ("gain", 1.0),
                ("contrast", 1.1),
            ],
            colors: &[("ink", "#101426"), ("paper", "#cfe6ff")],
        },
        // computing: the interference races IN PLACE (wave clock at three times idle, deeper waves) while the dome
        // stops turning
        StatePreset {
            state: Thinking,
            params: &[
                ("speed", 1.6),
                ("spin", 0.05),
                ("plasma", 1.15),
                ("gain", 0.95),
                ("contrast", 1.15),
            ],
            colors: &[("ink", "#140f38"), ("paper", "#a9b9ff")],
        },
        // answering: the whole dome rolls fast and the tones bloom bright
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("speed", 1.3),
                ("spin", 0.8),
                ("plasma", 1.0),
                ("gain", 1.3),
                ("contrast", 1.05),
            ],
            colors: &[("ink", "#2a1410"), ("paper", "#ffd9a4")],
        },
    ],
};

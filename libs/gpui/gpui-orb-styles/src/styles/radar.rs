//! SHDR-27 (orbkit, MIT): a weather-radar mosaic, fronts of coloured pixels sweeping the ball. Ported from orbkit's
//! `orbs/orbs/shdr-27.tsx` (GLSL ES 1.0 to WGSL); the MIT notice is `libs/gpui/gpui-orb-styles/LICENSE-orbkit`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "radar",
    label: "Radar",
    name: "Radar",
    note: "a weather-radar mosaic, fronts of coloured pixels sweeping the ball",
    provenance: Provenance::Orbkit("shdr-27"),
    labs: true,
    frag: include_str!("radar.wgsl"),
    params: &[
        ParamDef::rate("speed", "Front speed", 0.015, 10.0, 0.05, 0.6),
        ParamDef::rate("spin", "Roll", 0.0, 5.0, 0.03, 0.04),
        ParamDef::new("radius", "Radius", 0.15, 3.0, 0.015, 0.9),
        ParamDef::new("scale", "Grid zoom", 0.3, 8.0, 0.05, 2.4),
        ParamDef::new("cells", "Grid", 8.0, 120.0, 1.0, 34.0),
        ParamDef::new("dot", "Dot size", 0.1, 0.5, 0.01, 0.36),
        ParamDef::new("swirl", "Swirl", 0.0, 8.0, 0.05, 1.5),
        ParamDef::new("vortex", "Vortex size", 0.1, 2.0, 0.01, 0.45),
        ParamDef::new("freq", "Storm scale", 0.2, 8.0, 0.05, 1.6),
        ParamDef::new("warp", "Bend", 0.0, 3.0, 0.02, 0.5),
        ParamDef::new("lo", "Quiet threshold", 0.0, 1.0, 0.005, 0.12),
        ParamDef::new("hi", "Peak threshold", 0.0, 1.0, 0.005, 0.82),
        ParamDef::new("curve", "Response curve", 0.5, 4.0, 0.05, 1.4),
        ParamDef::new("dither", "Class dither", 0.0, 0.6, 0.005, 0.12),
        ParamDef::new("sparse", "Quiet density", 0.0, 1.0, 0.01, 0.16),
        ParamDef::new("density", "Fill", 0.0, 1.5, 0.01, 1.0),
        // A rate (integrated), no longer a factor of the ambient clock: `time × twinkle` swept thousands of re-rolls
        // through every state change as the factor glided (3 → 12 → 5), the clock being minutes long.
        ParamDef::rate("twinkle", "Twinkle rate", 0.0, 30.0, 0.5, 3.0),
        ParamDef::new("grain", "Paper grain", 0.0, 1.0, 0.01, 0.1),
        ParamDef::new("light", "Key light", 0.0, 1.0, 0.01, 0.18),
        ParamDef::new("rim", "Rim", 0.0, 1.0, 0.01, 0.35),
        // The state weights (each is 1 in its own state; they glide on the driver's spring) and the voice's onsets
        // (pinned by the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // The scope's beam, an integrated angle clock (still at idle, slow while it listens, fast while it speaks)
        ParamDef::rate("sweep", "Beam sweep", 0.0, 10.0, 0.05, 0.0),
    ],
    // The paper and the seven classes, quiet to peak: grey, blue, cyan, green, red, yellow, magenta (the radar
    // legend of the reference).
    colors: &[
        ColorDef::new("paper", "Paper", "#efe9dc"),
        ColorDef::new("c0", "Quiet", "#a9a9a6"),
        ColorDef::new("c1", "Class 1", "#2e5df0"),
        ColorDef::new("c2", "Class 2", "#38d9ec"),
        ColorDef::new("c3", "Class 3", "#22c35c"),
        ColorDef::new("c4", "Class 4", "#e8322a"),
        ColorDef::new("c5", "Class 5", "#f5d020"),
        ColorDef::new("c6", "Peak", "#e030c0"),
    ],
    // Staged on the drift, the swirl, the window and the fill. The grid and the zoom multiply a coordinate or sit
    // inside a floor, so they never move between states. The legend holds; the paper cools while searching and
    // warms while answering.
    presets: &[
        // listening: the fronts slow, the beam sweeps steadily and burns with your level, and your syllables ping in
        // from the rim
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("speed", 0.6),
                ("sweep", 1.4),
                ("twinkle", 2.0),
            ],
            colors: &[],
        },
        // at rest: fronts drifting, the ball rolling at a steady turn, the quiet areas sparse, a slow twinkle
        StatePreset {
            state: Idle,
            params: &[
                ("speed", 1.0),
                ("spin", 0.27),
                ("lo", 0.12),
                ("hi", 0.82),
                ("curve", 1.4),
                ("sparse", 0.16),
                ("density", 1.0),
                ("twinkle", 3.0),
                ("warp", 0.5),
                ("swirl", 1.5),
                ("dither", 0.12),
            ],
            colors: &[("paper", "#efe9dc")],
        },
        // searching: the storms go FINE and the swirl hard (storm scale at three times rest, nearly three times the
        // rest swirl on a doubled bend, the roll doubled) with the window thrown open, so the whole ball is small,
        // tightly wound systems; the storm scale glide passes through a rescale, chosen deliberately
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.0),
                ("sweep", 0.9),
                ("speed", 2.4),
                ("spin", 0.51),
                ("lo", 0.0),
                ("hi", 0.545),
                ("curve", 1.7),
                ("sparse", 0.22),
                ("density", 0.9),
                ("twinkle", 12.0),
                ("freq", 5.2),
                ("warp", 1.06),
                ("swirl", 4.0),
                ("dither", 0.18),
            ],
            colors: &[("paper", "#e6e9ee")],
        },
        // answering: the weather FILLS IN and RACES; the quiet threshold drops to zero so every cell reads as
        // weather, the fronts widen into red and yellow with magenta peaks, the drift runs at six times rest on the
        // thinking roll, and the paper grain comes up
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("sweep", 3.2),
                ("speed", 6.5),
                ("spin", 0.51),
                ("lo", 0.0),
                ("hi", 0.8),
                ("curve", 1.3),
                ("sparse", 0.22),
                ("density", 1.15),
                ("twinkle", 5.0),
                ("warp", 0.45),
                ("swirl", 2.0),
                ("grain", 0.35),
                ("dither", 0.1),
            ],
            colors: &[("paper", "#f5e6d0")],
        },
    ],
};

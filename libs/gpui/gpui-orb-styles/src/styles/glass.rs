//! Glass (a port, MIT): a scrying glass. The glass is a port of Hyalos's copy of the vGPU glass-sculpture example
//! (`trace_glass` and its dispersion loop; MIT, Copyright (c) 2025 Vercel, Inc.; concept and visual design by Kazuyuki
//! Chinda; notices `libs/gpui/gpui-orb-styles/LICENSE-glass`): up to three internal bounces split by Fresnel,
//! Beer-Lambert absorption tinted by the glass, and dispersion (three indices of refraction, one path at 0), on a rigid
//! ball in a dim studio that holds still. The light inside is the original's: caustic nets on four unseen shells that
//! fall, one after another, from the wall toward a centre they never reach, seen through the ball as a lens shows them.
//! Listening, the nets fall inward; thinking, the fall all but holds and alternate shells turn against each other;
//! speaking, they rise to the wall at the voice's pace. A voice folds the light tighter, never brighter; the ball never
//! changes size. Labs-only until the product owner says otherwise.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "glass",
    label: "Glass",
    name: "Glass",
    note: "a scrying glass: nets of light fall through a ball of clear glass toward a centre they never reach; a voice folds the light tighter, never brighter",
    provenance: Provenance::Port("glass"),
    labs: true,
    frag: include_str!("glass.wgsl"),
    params: &[
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.9),
        ParamDef::new("ior", "Index of refraction", 1.1, 2.4, 0.01, 1.5),
        // The spread of the three colour paths; at 0 one path is traced.
        ParamDef::new("dispersion", "Dispersion", 0.0, 4.0, 0.05, 0.8),
        ParamDef::new("absorb", "Absorption", 0.0, 3.0, 0.05, 1.1),
        // The shells' fall to the centre and their rise from it, in cycles a clock second (a shell
        // crosses in one); the driver integrates both, so a change of pace or of direction never jumps.
        ParamDef::rate("fall", "Fall", 0.0, 1.0, 0.005, 0.14),
        ParamDef::rate("rise", "Rise", 0.0, 1.0, 0.005, 0.0),
        // Alternate shells' turn against each other, radians a clock second; a clock too.
        ParamDef::rate("twist", "Counter-turn", 0.0, 2.0, 0.01, 0.0),
        // How hard the sheet of light is folded (under about 0.8 no curve forms) and the fine waves a voice raises.
        ParamDef::new("fold", "Fold", 0.6, 1.6, 0.01, 1.05),
        ParamDef::new("fine", "Fine folds", 0.0, 0.6, 0.01, 0.0),
        ParamDef::new("light", "Inner light", 0.0, 3.0, 0.05, 1.0),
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
        ColorDef::new("light", "Inner light", "#cfe2ff"),
    ],
    // Each state in the family language and its own behaviour: blue-steel at rest, the nets held; teal while it
    // listens, the nets falling inward; violet while it thinks, the fall all but held and the shells counter-turning;
    // amber while it speaks, the nets rising to the wall with the voice and the colours split widest.
    presets: &[
        StatePreset {
            state: Idle,
            params: &[("fall", 0.14), ("rise", 0.0), ("twist", 0.0), ("dispersion", 0.8)],
            colors: &[
                ("key", "#cfe2ff"),
                ("rim", "#7fb4ff"),
                ("top", "#26364c"),
                ("bottom", "#05070c"),
                ("glass", "#a8c8e8"),
                ("light", "#cfe2ff"),
            ],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("fall", 0.14), ("dispersion", 1.0)],
            colors: &[
                ("key", "#d8fff6"),
                ("rim", "#5ee0c8"),
                ("top", "#123c40"),
                ("bottom", "#030a0c"),
                ("glass", "#a0e6dc"),
                ("light", "#b8fff0"),
            ],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.0),
                ("fall", 0.02),
                ("twist", 0.3),
                ("dispersion", 1.6),
            ],
            colors: &[
                ("key", "#e8dcff"),
                ("rim", "#a78bff"),
                ("top", "#2a1f5c"),
                ("bottom", "#07040f"),
                ("glass", "#c4b4ff"),
                ("light", "#d6c4ff"),
            ],
        },
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("fall", 0.0),
                ("rise", 0.17),
                ("dispersion", 2.4),
            ],
            colors: &[
                ("key", "#fff0d4"),
                ("rim", "#ff9a5c"),
                ("top", "#4a2a18"),
                ("bottom", "#0c0603"),
                ("glass", "#ffd2a0"),
                ("light", "#ffe0b0"),
            ],
        },
    ],
};

//! A mirrored voice field on enamel. Curves from SiriWave (MIT,
//! Copyright (c) 2020 Flavio Maria De Stefano, see LICENSE-siriwave).

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "wave-silk",
    label: "Wave Silk",
    name: "Wave Silk",
    note: "a thread on enamel opens into mirrored folds with each syllable",
    provenance: Provenance::Port("siriwave"),
    labs: true,
    frag: include_str!("wave_silk.wgsl"),
    params: &[
        ParamDef::rate("orbit", "Hoop speed", 0., 8., 0.01, 0.),
        ParamDef::new("height", "Fold height", 1., 16., 0.1, 7.),
        ParamDef::new("listen", "Listening", 0., 1., 0.01, 0.),
        ParamDef::new("think", "Thinking", 0., 1., 0.01, 0.),
        ParamDef::new("talk", "Speaking", 0., 1., 0.01, 0.),
        ParamDef::new("kick", "Onset", 0., 1., 0.01, 0.),
    ],
    colors: &[
        ColorDef::new("ink", "Lower fold", "#5073aa"),
        ColorDef::new("fold", "Upper fold", "#acccff"),
        ColorDef::new("thread", "Thread", "#f2f9ff"),
        ColorDef::new("deep", "Enamel", "#101d38"),
    ],
    presets: &[
        StatePreset {
            state: Idle,
            params: &[],
            colors: &[],
        },
        StatePreset {
            state: Listening,
            params: &[("orbit", 0.6), ("listen", 1.)],
            colors: &[("ink", "#118efe"), ("fold", "#3affdd"), ("deep", "#063a4e")],
        },
        StatePreset {
            state: Thinking,
            params: &[("orbit", 3.), ("think", 1.)],
            colors: &[("ink", "#a280fc"), ("fold", "#ef85ff"), ("deep", "#382068")],
        },
        StatePreset {
            state: Speaking,
            params: &[("orbit", 1.2), ("talk", 1.), ("height", 9.)],
            colors: &[("ink", "#ff356c"), ("fold", "#ffad48"), ("deep", "#510f30")],
        },
    ],
};

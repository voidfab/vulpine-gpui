//! Vanta's Halo, retuned for a transparent orb (MIT, see LICENSE-vanta).

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "petal-halo",
    label: "Petal Halo",
    name: "Petal Halo",
    note: "seven folds of light that open with the voice",
    provenance: Provenance::Port("vanta"),
    labs: true,
    frag: include_str!("halo.wgsl"),
    params: &[
        ParamDef::rate("turn", "Spin", 0., 1., 0.01, 0.08),
        ParamDef::new("bloom", "Petal depth", 0., 1., 0.01, 0.8),
        ParamDef::new("trail", "Afterglow", 0., 1., 0.01, 0.85),
        ParamDef::new("listen", "Listening", 0., 1., 0.01, 0.),
        ParamDef::new("talk", "Speaking", 0., 1., 0.01, 0.),
        ParamDef::new("think", "Thinking", 0., 1., 0.01, 0.),
        ParamDef::new("kick", "Onset", 0., 1., 0.01, 0.),
        ParamDef::new("voice_env", "Voice envelope", 0., 1., 0.01, 0.),
    ],
    colors: &[
        ColorDef::new("tint", "Silk", "#9ed5ff"),
        ColorDef::new("deep", "Shadow", "#315999"),
    ],
    presets: &[
        StatePreset {
            state: Idle,
            params: &[("turn", 0.)],
            colors: &[("tint", "#9ed5ff"), ("deep", "#315999")],
        },
        StatePreset {
            state: Listening,
            // The seven-fold symmetry divides apparent rotation by seven.
            // Stay legible in a quiet room without pumping the radius.
            params: &[("listen", 1.), ("turn", 0.12)],
            colors: &[("tint", "#6fffe0"), ("deep", "#146699")],
        },
        StatePreset {
            state: Thinking,
            params: &[("think", 1.), ("turn", 0.17)],
            colors: &[("tint", "#dbb3ff"), ("deep", "#5828af")],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.), ("turn", 0.11)],
            colors: &[("tint", "#ffdc8b"), ("deep", "#dc3f58")],
        },
    ],
};

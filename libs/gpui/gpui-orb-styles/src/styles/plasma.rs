//! SHDR-13 (orbkit, MIT): plasma globe: crawling lightning filaments. Ported from orbkit's `orbs/orbs/shdr-13.tsx`
//! (GLSL ES 1.0 to WGSL); the MIT notice is `libs/gpui/gpui-orb-styles/LICENSE-orbkit`.
//!
//! Orbkit's look kept (a globe packed with crawling filaments round a hot nucleus) on the Mercury method: a few
//! white-hot trunks among fine hairs, a glass shell, a crawl that never waits for a voice, a gas per state, and a voice
//! that whips and sharpens the arcs and never lifts their light. The look as it was is kept whole under
//! `src/fixtures/breathing_four_before_quiet`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "plasma",
    label: "Plasma",
    name: "Plasma",
    note: "plasma globe: white-hot trunks and fine hairs crawl from a hot nucleus to the glass; the voice whips them",
    provenance: Provenance::Orbkit("shdr-13"),
    labs: true,
    frag: include_str!("plasma.wgsl"),
    params: &[
        ParamDef::rate("speed", "Anim speed", 0.0, 10.0, 0.05, 0.6),
        ParamDef::rate("spin", "Spin rate", 0.0, 5.0, 0.03, 0.2),
        ParamDef::new("camDist", "Camera distance", 1.0, 50.0, 0.3, 7.0),
        ParamDef::new("focal", "Lens", 0.15, 15.0, 0.1, 2.25),
        // 2.6 drew the globe to 0.80 to 0.83 of the frame against the other styles' 0.89.
        ParamDef::new("envRadius", "Globe radius", 0.15, 15.0, 0.1, 2.7),
        // 0 as it ships (the globe keeps its size); the knob stays.
        ParamDef::new("swell", "Input swell", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("tilt", "Axis tilt", 0.0, 4.0, 0.02, 0.4),
        ParamDef::new("fils", "Filament density", 0.5, 12.0, 0.1, 6.0),
        ParamDef::new("writhe", "Writhe", 0.0, 3.0, 0.02, 0.9),
        // 2.3 (at 1.6 less than one wave of the twist fitted the globe, so the filaments' whole length, and their
        // light, rose and fell with it).
        ParamDef::new("writheFreq", "Writhe frequency", 0.2, 8.0, 0.05, 2.3),
        ParamDef::new("sharp", "Arc sharpness", 0.5, 60.0, 0.5, 5.0),
        ParamDef::new("soft", "Arc core softness", 0.002, 0.5, 0.002, 0.06),
        ParamDef::new("whiten", "Core whitening", 0.0, 0.2, 0.002, 0.008),
        ParamDef::new("coreGain", "Nucleus glow", 0.0, 5.0, 0.05, 1.6),
        ParamDef::new("tipGain", "Glass flare", 0.0, 6.0, 0.05, 1.8),
        ParamDef::new("fill", "Body haze", 0.0, 2.0, 0.01, 0.02),
        // 14 (40 let one lucky march sample in a filament's core carry a pixel: the globe's light flickered with which
        // samples landed; under 14 the light is many samples' and the exposure is lower to match).
        ParamDef::new("stepClamp", "Step clamp", 0.3, 300.0, 1.5, 14.0),
        ParamDef::new("scatter", "Diffusion", 0.0, 0.5, 0.003, 0.012),
        ParamDef::new("exposure", "Exposure", 0.1, 200.0, 0.5, 4.6),
        ParamDef::new("contrast", "Contrast", 0.15, 15.0, 0.1, 1.0),
        ParamDef::new("saturation", "Saturation", 0.0, 4.0, 0.02, 1.2),
        ParamDef::new("alphaGain", "Alpha gain", 0.05, 15.0, 0.1, 2.5),
        ParamDef::new("edge", "Edge sharpness", 0.0, 1.0, 0.01, 1.0),
        // The listening and speaking weights (each is 1 in its own state; they glide on the driver's spring) and the
        // voice's onsets (pinned by the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // How far the discharge gathers into trunks (0: orbkit's even filaments), and the glass shell's light.
        ParamDef::new("trunks", "Trunks", 0.0, 1.0, 0.01, 1.0),
        ParamDef::new("glass", "Glass", 0.0, 2.0, 0.01, 1.0),
        // The hairs' weight beside orbkit's filaments, a trunk's extra, and its white core.
        ParamDef::new("hairs", "Hairs", 0.0, 1.5, 0.01, 0.9),
        ParamDef::new("hot", "Trunk heat", 0.0, 4.0, 0.02, 1.2),
        ParamDef::new("core", "White core", 0.0, 2.0, 0.01, 0.5),
        // How far a patch where two filaments are born or join is faded (0: orbkit's flash there).
        ParamDef::new("calm", "No flash", 0.0, 1.0, 0.01, 1.0),
        // Filaments of one thickness (0: orbkit's, which swell where a field runs shallow and quiver).
        ParamDef::new("even", "Even filaments", 0.0, 1.0, 0.01, 1.0),
    ],
    colors: &[
        ColorDef::new("inner", "Nucleus", "#ff70d8"),
        ColorDef::new("arc", "Arc", "#5a5cff"),
        ColorDef::new("tint", "Tint", "#ffffff"),
    ],
    // Each state is a gas and a behaviour: argon's pink and violet-blue swooping at rest; a calm blue-white leaning to
    // the fingertip while it listens; deep violet spokes that straighten and turn together while it thinks; neon
    // rose-orange whipping while it speaks.
    presets: &[
        StatePreset {
            state: Idle,
            params: &[
                ("speed", 0.6),
                ("spin", 0.2),
                ("fils", 6.2),
                ("writhe", 0.9),
                ("sharp", 5.0),
                ("soft", 0.06),
                ("whiten", 0.010),
                ("tipGain", 1.8),
                ("coreGain", 1.6),
                ("exposure", 4.6),
            ],
            colors: &[("inner", "#ff70d8"), ("arc", "#5a5cff")],
        },
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("speed", 0.45),
                ("fils", 4.6),
                ("writhe", 0.6),
                ("tipGain", 2.2),
            ],
            colors: &[("inner", "#ffc4f0"), ("arc", "#5f9dff")],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("speed", 1.2),
                ("spin", 0.9),
                ("fils", 7.8),
                ("writhe", 0.28),
                ("sharp", 5.0),
                ("soft", 0.08),
                ("whiten", 0.010),
                ("tipGain", 1.5),
                ("coreGain", 1.3),
                ("exposure", 4.6),
            ],
            colors: &[("inner", "#d070ff"), ("arc", "#7a3cff")],
        },
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("speed", 2.0),
                ("spin", 0.3),
                ("fils", 7.8),
                ("writhe", 0.85),
                ("sharp", 5.4),
                ("soft", 0.06),
                ("whiten", 0.012),
                ("tipGain", 2.4),
                ("coreGain", 1.7),
                ("exposure", 4.6),
            ],
            colors: &[("inner", "#ffb070"), ("arc", "#ff4f8a")],
        },
    ],
};

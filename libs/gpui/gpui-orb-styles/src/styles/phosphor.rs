//! SHDR-23 (orbkit, MIT): an ASCII glyph matrix in CRT green, wrapped on the ball. Ported from orbkit's
//! `orbs/orbs/shdr-23.tsx` (GLSL ES 1.0 to WGSL); the MIT notice is `libs/gpui/gpui-orb-styles/LICENSE-orbkit`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "phosphor",
    label: "Phosphor",
    name: "Phosphor",
    note: "an ASCII glyph matrix in CRT green, wrapped on the ball",
    provenance: Provenance::Orbkit("shdr-23"),
    labs: false,
    frag: include_str!("phosphor.wgsl"),
    params: &[
        ParamDef::rate("drift", "Drift", 0.0, 10.0, 0.05, 0.55),
        ParamDef::rate("scroll", "Scroll", 0.0, 10.0, 0.05, 0.05),
        ParamDef::rate("speed", "Pulse rate", 0.015, 10.0, 0.05, 0.5),
        ParamDef::new("pulse", "Pulse depth", 0.0, 2.0, 0.01, 0.0),
        ParamDef::rate("spin", "Roll", 0.0, 5.0, 0.03, 0.12),
        ParamDef::new("radius", "Radius", 0.15, 3.0, 0.015, 0.9),
        ParamDef::new("cells", "Glyph grid", 16.0, 120.0, 2.0, 40.0),
        ParamDef::new("scale", "Field scale", 0.3, 10.0, 0.1, 1.6),
        ParamDef::new("density", "Glyph density", 0.0, 2.0, 0.01, 0.48),
        ParamDef::new("dropout", "Dropout", 0.0, 1.0, 0.01, 0.48),
        ParamDef::new("light", "Key light", 0.0, 3.0, 0.015, 0.6),
        ParamDef::new("rim", "Rim glow", 0.0, 3.0, 0.015, 0.45),
        ParamDef::new("gain", "Phosphor gain", 0.05, 5.0, 0.05, 1.0),
        ParamDef::new("contrast", "Contrast", 0.15, 10.0, 0.05, 1.0),
        // The listening and speaking weights (each is 1 in its own state; they glide on the driver's spring) and the
        // voice's onsets (pinned by the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        ColorDef::new("glow", "Glow", "#57ffc9"),
        ColorDef::new("deep", "Deep", "#0b3b2d"),
    ],
    // Each state ANIMATES differently (its own kind of motion, not just its own speed) and has its own phosphor
    // colour: violet at rest, aqua while searching, red while answering. Every motion has its own integrated clock,
    // so a rate gliding to zero freezes that motion with its phase intact; the pulse depth is an amplitude.
    presets: &[
        // listening: the stream slows and thins so a prompt line across the middle reads, filling with characters as
        // you speak
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("drift", 0.22),
                ("density", 0.24),
                ("dropout", 0.32),
            ],
            colors: &[],
        },
        // idle DRIFTS: slow diagonal lava-flow, lazy roll, on a far finer, sparser screen than the working states:
        // a fine violet mesh under a strong key light and a bright rim, slightly dimmed
        StatePreset {
            state: Idle,
            params: &[
                ("drift", 0.55),
                ("scroll", 0.05),
                ("pulse", 0.0),
                ("speed", 0.52),
                ("spin", 0.12),
                ("cells", 68.0),
                ("scale", 5.1),
                ("density", 0.31),
                ("dropout", 0.24),
                ("light", 1.11),
                ("rim", 0.66),
                ("gain", 0.9),
            ],
            colors: &[("glow", "#6a57ff")],
        },
        // thinking STREAMS: the drift at six times idle with a steady vertical scroll under it and a pulse near
        // speaking depth, on a dome almost stopped; the finest grid of the three and the least dropout, so the field
        // is nearly solid, on idle's field scale with a touch more contrast
        StatePreset {
            state: Thinking,
            params: &[
                ("drift", 3.05),
                ("scroll", 0.65),
                ("pulse", 0.58),
                ("speed", 0.45),
                ("spin", 0.04),
                ("cells", 86.0),
                ("density", 0.33),
                ("dropout", 0.13),
                ("light", 0.855),
                ("rim", 0.51),
                ("contrast", 1.3),
                ("gain", 0.95),
            ],
            colors: &[("glow", "#57ffe3")],
        },
        // speaking PULSES, hard: radial waves at more than double the thinking depth, at five times its rate, while
        // the dome rolls at nearly a full spin; the finest grid, the densest glyphs and the heaviest dropout (a
        // coarse, flickering red screen) under a dim key light with the phosphor gain tripled
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("drift", 0.4),
                ("scroll", 0.1),
                ("pulse", 1.27),
                ("speed", 2.85),
                ("spin", 1.05),
                ("cells", 120.0),
                ("scale", 7.2),
                ("density", 0.56),
                ("dropout", 0.59),
                ("light", 0.39),
                ("rim", 0.51),
                ("gain", 2.95),
            ],
            colors: &[("glow", "#ff5757")],
        },
    ],
};

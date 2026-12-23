//! Liquid glass from orb's effect.wgsl and src/orb-states.ts, adapted for a
//! transparent voice face (MIT, Copyright (c) 2026 LerSent001, LICENSE-orb).

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{hex_rgb, ColorDef, OrbStyle, Overrides, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "liquid",
    label: "Liquid",
    name: "Liquid",
    note: "a spectrum suspended in glass that fogs while listening and clears as the voice rises",
    provenance: Provenance::Port("orb"),
    labs: true,
    frag: include_str!("liquid.wgsl"),
    params: &[
        ParamDef::new("program", "Current", 0., 2., 1., 0.),
        ParamDef::rate("speed", "Flow speed", 0., 4., 0.01, 0.82),
        ParamDef::new("radius", "Radius", 0.6, 0.92, 0.01, 0.88),
        ParamDef::new("sigma", "Frost", 0., 0.45, 0.005, 0.08),
        ParamDef::new("contour", "Surface waves", 0., 0.03, 0.001, 0.007),
        ParamDef::new("density", "Cloud scale", 1., 8., 0.1, 3.2),
        ParamDef::new("chroma", "Dispersion", 0., 1., 0.01, 0.52),
        ParamDef::new("bezel", "Bezel width", 0.05, 0.55, 0.01, 0.32),
        ParamDef::new("bend", "Refraction", 0., 0.8, 0.01, 0.43),
        ParamDef::new("width", "Ribbon width", 0.006, 0.09, 0.001, 0.021),
        ParamDef::new("twist", "Twist", 0., 3., 0.01, 1.25),
        ParamDef::new("fold", "Fold", 0., 1.5, 0.01, 1.),
        ParamDef::new("breath", "Breath", 0., 1., 0.01, 0.3),
        ParamDef::new("zoom", "Zoom", 0., 1., 0.01, 0.36),
        ParamDef::new("warp", "Warp", 0., 7., 0.01, 3.2),
        ParamDef::new("ridge", "Wave height", 0., 1., 0.01, 0.5),
        ParamDef::new("sharp", "Ridge sharpness", 1., 6., 0.1, 2.2),
        ParamDef::new("shade", "Specular focus", 0., 1., 0.01, 0.12),
        ParamDef::new("exposure", "Exposure", 0.2, 2.5, 0.01, 1.42),
        ParamDef::new("edge", "Edge glow", 0., 1., 0.01, 0.6),
        ParamDef::new("listen", "Listening", 0., 1., 0.01, 0.),
        ParamDef::new("think", "Thinking", 0., 1., 0.01, 0.),
        ParamDef::new("talk", "Speaking", 0., 1., 0.01, 0.),
        ParamDef::new("kick", "Onset", 0., 1., 0.01, 0.),
    ],
    colors: &[
        ColorDef::new("a", "First band", "#ffd86b"),
        ColorDef::new("b", "Second band", "#82f4ff"),
        ColorDef::new("c", "Third band", "#ff7bd5"),
        ColorDef::new("d", "Fourth band", "#8e6cff"),
        ColorDef::new("high", "Crest", "#ffffff"),
        ColorDef::new("glow", "Edge", "#956cff"),
    ],
    presets: &[
        StatePreset {
            state: Idle,
            params: &[
                ("speed", 0.246),
                ("warp", 1.664),
                ("ridge", 0.24),
                ("exposure", 1.36),
            ],
            colors: &[
                ("a", "#b5a674"),
                ("b", "#5e8794"),
                ("c", "#9a648a"),
                ("d", "#635b8a"),
                ("high", "#b6c4d2"),
                ("glow", "#6c688f"),
            ],
        },
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.),
                ("speed", 0.85),
                ("sigma", 0.25),
                ("fold", 0.65),
                ("contour", 0.014),
            ],
            colors: &[
                ("a", "#65caff"),
                ("b", "#99ffef"),
                ("c", "#52adff"),
                ("d", "#136ad9"),
                ("high", "#d5ffff"),
                ("glow", "#26eace"),
            ],
        },
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.),
                ("speed", 1.5),
                ("sigma", 0.038),
                ("edge", 1.),
                ("contour", 0.02),
                ("exposure", 1.7),
            ],
            colors: &[
                ("a", "#ffd86b"),
                ("b", "#82f4ff"),
                ("c", "#ff7bd5"),
                ("d", "#8e6cff"),
                ("high", "#ffffff"),
                ("glow", "#956cff"),
            ],
        },
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.),
                ("speed", 0.78),
                ("sigma", 0.055),
                ("contour", 0.016),
                ("ridge", 0.75),
                ("exposure", 1.65),
            ],
            colors: &[
                ("a", "#ef3978"),
                ("b", "#ffcf63"),
                ("c", "#ff9550"),
                ("d", "#b6246b"),
                ("high", "#fff0d2"),
                ("glow", "#ff6832"),
            ],
        },
    ],
};

/// A colorway of one of the three currents. The first four colors
/// feed its layers; the final two are the crest and refracted edge.
#[derive(Debug, Clone, Copy)]
pub struct LiquidFinish {
    pub name: &'static str,
    program: u8,
    flow: [f32; 5],
    idle: [&'static str; 6],
    active: [&'static str; 6],
}

impl LiquidFinish {
    /// Retouch targets, not live uniforms. State transitions still glide and
    /// a host's silence or color pins always take precedence.
    pub fn apply(self, over: &mut Overrides) {
        over.pins.insert("program".into(), f32::from(self.program));
        let (fold, frost, refraction) = match self.name {
            "Chrome" => (1.4, 0.012, 0.68),
            "Frost" => (0.46, 0.32, 0.12),
            "Refraction" => (0.85, 0.034, 0.79),
            _ => (1., 0.08, 0.43),
        };
        over.params.insert("fold".into(), fold);
        over.params.insert("bend".into(), refraction);
        over.state_params
            .entry(Idle)
            .or_default()
            .insert("sigma".into(), frost);
        for (key, value) in ["speed", "zoom", "warp", "ridge", "exposure"]
            .into_iter()
            .zip(self.flow)
        {
            over.state_params
                .entry(Thinking)
                .or_default()
                .insert(key.into(), value);
        }
        for (state, colors) in [(Idle, self.idle), (Thinking, self.active)] {
            let row = over.state_colors.entry(state).or_default();
            for (def, hex) in STYLE.colors.iter().zip(colors) {
                row.insert(
                    def.key.into(),
                    hex_rgb(hex).expect("built-in liquid colour"),
                );
            }
        }
    }
}

// src/presets.ts and src/orb-states.ts. Twelve glass finishes; the source's
// particle system is not one of the three fluid programs.
const fn finish(
    name: &'static str,
    program: u8,
    flow: [f32; 5],
    idle: [&'static str; 6],
    active: [&'static str; 6],
) -> LiquidFinish {
    LiquidFinish {
        name,
        program,
        flow,
        idle,
        active,
    }
}

pub const FINISHES: [LiquidFinish; 12] = [
    finish(
        "Prism",
        0,
        [0.82, 0.36, 3.2, 0.5, 2.],
        [
            "#b5a674", "#5e8794", "#9a648a", "#635b8a", "#b6c4d2", "#6c688f",
        ],
        [
            "#ffd86b", "#82f4ff", "#ff7bd5", "#8e6cff", "#ffffff", "#956cff",
        ],
    ),
    finish(
        "Voice wave",
        1,
        [0.95, 0.36, 2.6, 0.46, 1.35],
        [
            "#08050b", "#6a2f69", "#8c4652", "#55467f", "#b58aa5", "#6c3e72",
        ],
        [
            "#09030e", "#ce2ccb", "#ff5c71", "#7b53ff", "#ffd9f0", "#ce2ccb",
        ],
    ),
    finish(
        "Aurora",
        2,
        [3., 0.4, 4.2, 0.62, 1.18],
        [
            "#02050c", "#1d6659", "#285d78", "#533e75", "#92b6b3", "#286a62",
        ],
        [
            "#030816", "#20f0b6", "#32a8ff", "#a34bff", "#ffffff", "#20f0b6",
        ],
    ),
    finish(
        "Plasma",
        2,
        [1.32, 0.55, 5.4, 0.78, 1.25],
        [
            "#04020a", "#084772", "#1c5790", "#174b84", "#a5bbd0", "#14577f",
        ],
        [
            "#06020e", "#0099ff", "#258bff", "#1375ff", "#ffffff", "#0099ff",
        ],
    ),
    finish(
        "Chrome",
        0,
        [2., 0.36, 3.8, 0.44, 1.08],
        [
            "#a7aaa9", "#6e7273", "#363a3d", "#101213", "#cbcfce", "#747a7b",
        ],
        [
            "#ffffff", "#b9c0ca", "#343a43", "#030405", "#ffffff", "#ffffff",
        ],
    ),
    finish(
        "Opal",
        2,
        [1.5, 0.3, 2.8, 0.36, 0.85],
        [
            "#c9c3bc", "#6e9e91", "#a17496", "#68608e", "#e1dcd5", "#82799b",
        ],
        [
            "#fff6e8", "#6ef2cf", "#ff91d8", "#756bff", "#ffffff", "#9e8cff",
        ],
    ),
    finish(
        "Spectrum",
        1,
        [1.8, 0.46, 4.4, 0.72, 1.5],
        [
            "#b4bbc2", "#285d8f", "#91506f", "#3f8873", "#d8dde1", "#386789",
        ],
        [
            "#ffffff", "#1677ff", "#f249a0", "#35e6b2", "#ffffff", "#1677ff",
        ],
    ),
    finish(
        "Frost",
        0,
        [2.22, 0.36, 3.7, 0.45, 1.],
        [
            "#c3cdd5", "#9aabb8", "#768d9e", "#536985", "#d6dee5", "#697d91",
        ],
        [
            "#f7fbff", "#d6e8f7", "#a8c8f0", "#6f9ee8", "#ffffff", "#6f9ee8",
        ],
    ),
    finish(
        "Blue drop",
        1,
        [0.9, 0.48, 2.65, 0.42, 1.24],
        [
            "#020812", "#0a2c5a", "#24678a", "#a4c3ca", "#9fc8d5", "#1f5076",
        ],
        [
            "#020b1d", "#0756b8", "#1ec8ff", "#ddfbff", "#eafbff", "#168dff",
        ],
    ),
    finish(
        "Violet ember",
        2,
        [1.12, 0.58, 4.7, 0.73, 1.28],
        [
            "#0b0310", "#2b1748", "#593078", "#9b78a8", "#bca6c2", "#593273",
        ],
        [
            "#100016", "#4a0e8f", "#a52eff", "#f1a7ff", "#ffd6ff", "#a52eff",
        ],
    ),
    finish(
        "Refraction",
        0,
        [0.76, 0.46, 3.65, 0.58, 1.2],
        [
            "#0f0b16", "#403552", "#776990", "#aea4bd", "#c9c4d1", "#6e6185",
        ],
        [
            "#1b102b", "#7056a8", "#bfa5f5", "#f1e8ff", "#ffffff", "#b18cff",
        ],
    ),
    finish(
        "Pewter",
        1,
        [1.12, 0.3, 3., 0.5, 1.08],
        [
            "#b8bcba", "#666b69", "#9ea3a1", "#282b2d", "#d1d5d3", "#78898f",
        ],
        [
            "#fbfcfb", "#7f8683", "#d6dad8", "#33373a", "#ffffff", "#bdefff",
        ],
    ),
];

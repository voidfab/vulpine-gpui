//! SHDR-32 (orbkit, MIT): a galaxy marched as gas and dust inside the ball. Ported from orbkit's `orbs/orbs/shdr-32.tsx` (GLSL ES 1.0 to WGSL); the
//! MIT notice is `libs/gpui/gpui-orb-styles/LICENSE-orbkit`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "galaxy",
    label: "Galaxy",
    name: "Galaxy",
    note: "a galaxy marched as gas and dust inside the ball",
    provenance: Provenance::Orbkit("shdr-32"),
    labs: true,
    frag: include_str!("galaxy.wgsl"),
    params: &[
        ParamDef::rate("spin", "Disc turn", 0.0, 3.0, 0.01, 0.06),
        ParamDef::rate("churn", "Gas churn", 0.0, 5.0, 0.02, 0.25),
        ParamDef::rate("beat", "Core beat", 0.0, 12.0, 0.05, 0.8),
        ParamDef::rate("twinkle", "Twinkle rate", 0.0, 12.0, 0.05, 1.2),
        ParamDef::new("camDist", "Camera distance", 1.0, 50.0, 0.3, 7.0),
        ParamDef::new("focal", "Lens", 0.15, 15.0, 0.05, 2.25),
        ParamDef::new("envRadius", "Envelope radius", 0.15, 15.0, 0.1, 2.6),
        ParamDef::new("tilt", "Tilt (0 edge-on)", 0.0, 1.5, 0.01, 0.85),
        ParamDef::new("arms", "Arm count", 1.0, 6.0, 1.0, 2.0),
        ParamDef::new("wind", "Arm winding", 0.0, 8.0, 0.05, 3.4),
        ParamDef::new("ragged", "Arm fray", 0.0, 12.0, 0.05, 3.0),
        ParamDef::new("armSharp", "Arm sharpness", 0.3, 8.0, 0.05, 2.2),
        ParamDef::new("falloff", "Disc falloff", 0.3, 12.0, 0.05, 1.7),
        ParamDef::new("thick", "Disc thickness", 0.01, 1.0, 0.005, 0.035),
        ParamDef::new("bulge", "Core tightness", 2.0, 200.0, 1.0, 40.0),
        ParamDef::new("core", "Core density", 0.0, 20.0, 0.1, 5.0),
        ParamDef::new("turbScale", "Turbulence scale", 0.5, 30.0, 0.1, 9.0),
        ParamDef::new("threshold", "Clumping", 0.0, 1.0, 0.01, 0.35),
        ParamDef::new("density", "Gas density", 0.1, 40.0, 0.1, 14.0),
        ParamDef::new("absorb", "Dust absorption", 0.0, 20.0, 0.1, 3.5),
        ParamDef::new("stars", "Stars", 0.0, 10.0, 0.05, 1.2),
        ParamDef::new("starDensity", "Star density", 0.0, 1.0, 0.01, 0.5),
        ParamDef::new("starScale", "Star scale", 5.0, 200.0, 1.0, 48.0),
        ParamDef::new("hueReach", "Hue reach", 0.15, 1.5, 0.01, 0.6),
        ParamDef::new("pulse", "Beat depth", 0.0, 3.0, 0.01, 0.2),
        ParamDef::new("breathe", "Disc breathing", 0.0, 2.0, 0.01, 0.0),
        ParamDef::new("exposure", "Exposure", 0.05, 50.0, 0.05, 1.1),
        ParamDef::new("contrast", "Contrast", 0.15, 6.0, 0.05, 1.15),
        ParamDef::new("saturation", "Saturation", 0.0, 4.0, 0.02, 1.35),
        ParamDef::new("alphaGain", "Alpha gain", 0.05, 15.0, 0.1, 2.0),
        ParamDef::new("fill", "Night fill", 0.0, 1.0, 0.01, 0.85),
        ParamDef::new("rim", "Rim light", 0.0, 3.0, 0.015, 0.35),
        ParamDef::new("edge", "Edge sharpness", 0.0, 1.0, 0.01, 1.0),
        ParamDef::new("edgeFade", "Halo falloff", 0.1, 3.0, 0.015, 0.98),
        // The listening and speaking weights (each is 1 in its own state; they glide on the driver's spring) and the
        // voice's onsets (pinned by the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
    ],
    // Six stops: the overall tint, the core the bulge whitens toward, the inner and outer arm colours the ramp runs
    // between, the night the ball is filled with, and the glass rim.
    colors: &[
        ColorDef::new("tint", "Tint", "#ffffff"),
        ColorDef::new("core", "Core", "#fff3d6"),
        ColorDef::new("inner", "Inner arms", "#7fb4ff"),
        ColorDef::new("outer", "Outer arms", "#c46bff"),
        ColorDef::new("deep", "Night", "#04050f"),
        ColorDef::new("rim", "Rim", "#8fb0ff"),
    ],
    // Staged on the TILT first — each state is a different view of the disc — then on the clocks and amplitudes. A
    // tipping disc is the biggest, most legible motion this orb has, so the state change itself is the tell. The arm
    // count and winding, the turbulence scale and the star scale all multiply a coordinate and are pinned.
    // Colours: blue into violet at rest, ice into cyan while searching, gold into rose while answering.
    presets: &[
        // listening: the disc turns face-on to you and winds its arms tighter, its core brightening with your level and
        // your syllables spiralling in
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("tilt", 0.5),
                ("armSharp", 2.8),
                // The disc turns and its gas churns while it listens (idle's turn and a churn of 0.15 left it near
                // still in a quiet room); thinking keeps its own face-on whirlpool and quicker beat.
                ("spin", 0.65),
                ("churn", 1.5),
                ("twinkle", 2.4),
            ],
            colors: &[],
        },
        // at rest: the spiral seen about halfway between edge-on and face-on. A slow turn, the gas barely boiling, a
        // lazy shallow beat on the core.
        StatePreset {
            state: Idle,
            params: &[
                ("tilt", 0.85),
                ("spin", 0.06),
                ("churn", 0.25),
                ("beat", 0.8),
                ("twinkle", 1.2),
                ("pulse", 0.2),
                ("breathe", 0.0),
                ("ragged", 3.0),
                ("armSharp", 2.2),
                ("thick", 0.035),
                ("threshold", 0.35),
                ("density", 14.0),
                ("core", 5.0),
                ("absorb", 3.5),
                ("stars", 1.2),
                ("exposure", 1.1),
                ("contrast", 1.15),
                ("saturation", 1.35),
            ],
            colors: &[
                ("tint", "#ffffff"),
                ("core", "#fff3d6"),
                ("inner", "#7fb4ff"),
                ("outer", "#c46bff"),
                ("deep", "#04050f"),
                ("rim", "#8fb0ff"),
            ],
        },
        // searching: the disc swings FACE-ON and becomes a whirlpool. The arms fray to nothing and the gas boils at
        // six times rest on a thicker disc, sparser clumping and heavier absorption, so what is left is filaments and
        // shadow spinning at seven times rest, with the core held down. Cold.
        StatePreset {
            state: Thinking,
            params: &[
                ("tilt", 1.45),
                ("spin", 0.45),
                ("churn", 1.6),
                ("beat", 2.4),
                ("twinkle", 4.5),
                ("pulse", 0.25),
                ("breathe", 0.0),
                ("ragged", 8.0),
                ("armSharp", 1.0),
                ("thick", 0.07),
                ("threshold", 0.5),
                ("density", 20.0),
                ("core", 3.0),
                ("absorb", 6.0),
                ("stars", 1.8),
                ("exposure", 1.05),
                ("contrast", 1.3),
                ("saturation", 1.2),
            ],
            colors: &[
                ("tint", "#ffffff"),
                ("core", "#e6f0ff"),
                ("inner", "#6fb0ff"),
                ("outer", "#4fe3ff"),
                ("deep", "#030614"),
                ("rim", "#7fa8ff"),
            ],
        },
        // answering: the disc swings FACE-ON and lights up — the full spiral, arms sharp and wide, the core flaring
        // on a hard beat (depth five times rest on a clock six times as fast) and the whole disc swelling and drawing
        // back on the same wave. Dense gas, cleared dust, so all of it glows, at a lower knee. Hot.
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("tilt", 1.3),
                ("spin", 0.2),
                ("churn", 0.6),
                ("beat", 4.8),
                ("twinkle", 2.4),
                ("pulse", 1.0),
                ("breathe", 0.45),
                ("ragged", 2.0),
                ("armSharp", 1.8),
                ("thick", 0.04),
                ("threshold", 0.25),
                ("density", 18.0),
                ("core", 12.0),
                ("absorb", 1.6),
                ("stars", 2.0),
                ("exposure", 0.75),
                ("contrast", 1.05),
                ("saturation", 1.6),
            ],
            colors: &[
                ("tint", "#ffffff"),
                ("core", "#fff4c8"),
                ("inner", "#ffa63c"),
                ("outer", "#ff3f8e"),
                ("deep", "#0a0508"),
                ("rim", "#ffb98a"),
            ],
        },
    ],
};

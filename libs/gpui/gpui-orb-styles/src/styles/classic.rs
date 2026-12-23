//! The classic disc: the Glyph's overlay orb, this repository's own. A host that ports the Glyph's drive (the orb
//! window) pins every param each frame; the presets below are its poses (Orb.tsx's `orbPose`) for a host that lets the
//! registry's driver run it, with `time` and `animation` as rates the driver integrates.
//!
//! The disc is the Fold, a plate creased along the Vulpine mark's V and inked in the tint pair through an ordered
//! dither (see classic.wgsl). The fragment reads the two clocks, the pose's steady values (`calm`, `glow`), the level
//! (`voice`), thinking's `furl` and speaking's `say`: a voice pleats the plate and never lifts its light, and thinking
//! ticks one ridge round the fan. The web disc's params (the petal offsets, the volumes, `listen`, `energy`, `open`)
//! stay in the schema, pinned by the drive, for a host that reads them. The looks it had are kept in src/fixtures
//! (classic_signal_before_quiet, classic_before_fold, classic_before_polish).

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

/// The disc's radius over the canvas's half-height: a `circleGeometry` of 3.5 seen by R3F's default camera (fov 75, at
/// z 5), 3.5 / (5 tan 37.5°).
pub const DISC_RADIUS: f32 = 0.912_260_4;

/// The seven petal offsets OrbUI's disc draws (`splitmix32(1000)`, × 2π).
pub const PETAL_OFFSETS: [f32; 7] = [
    1.326_180_1,
    2.765_493_2,
    1.252_748,
    3.091_004_4,
    4.680_023_7,
    4.991_456,
    4.888_776_3,
];

pub static STYLE: OrbStyle = OrbStyle {
    id: "classic",
    label: "Classic",
    name: "Classic",
    note: "the Fold: a blue plate creased along the mark's V, inked through an ordered dither",
    provenance: Provenance::Vulpine,
    labs: true,
    frag: include_str!("classic.wgsl"),
    params: &[
        ParamDef::new("o0", "Petal 1", 0.0, 6.3, 0.01, PETAL_OFFSETS[0]),
        ParamDef::new("o1", "Petal 2", 0.0, 6.3, 0.01, PETAL_OFFSETS[1]),
        ParamDef::new("o2", "Petal 3", 0.0, 6.3, 0.01, PETAL_OFFSETS[2]),
        ParamDef::new("o3", "Petal 4", 0.0, 6.3, 0.01, PETAL_OFFSETS[3]),
        ParamDef::new("o4", "Petal 5", 0.0, 6.3, 0.01, PETAL_OFFSETS[4]),
        ParamDef::new("o5", "Petal 6", 0.0, 6.3, 0.01, PETAL_OFFSETS[5]),
        ParamDef::new("o6", "Petal 7", 0.0, 6.3, 0.01, PETAL_OFFSETS[6]),
        // `uTime = 6 + time × 0.9` and `uAnimation = 0.1 + time × 0.6 + rotation × 0.05` on the page: rates here.
        ParamDef::rate("time", "Petal drift", 0.0, 3.0, 0.01, 0.0),
        ParamDef::rate("animation", "Wobble", 0.0, 3.0, 0.01, 0.0),
        // The swell (`uInputVolume`), `energy × 0.8` (`uOutputVolume`), the core (`uListen`) and the brightness.
        ParamDef::new("input_volume", "Swell", 0.0, 1.0, 0.01, 0.12),
        ParamDef::new("output_volume", "Wobble depth", 0.0, 1.0, 0.01, 0.272),
        ParamDef::new("listen", "Core", 0.0, 1.0, 0.01, 0.05),
        ParamDef::new("energy", "Energy", 0.0, 1.2, 0.01, 0.34),
        ParamDef::new("small", "Drawn small", 0.0, 1.0, 1.0, 0.0),
        ParamDef::new("radius", "Radius", 0.2, 1.0, 0.01, DISC_RADIUS),
        // What the fragment reads. The pose's steady brightness, hub and reach (the energy, the core and the swell
        // without the level's gain or thinking's breath), the level itself (it tilts and pleats the leaves and ruffles
        // the rim, and never lifts the light) and thinking's furl (the fan wound into a spiral).
        ParamDef::new("calm", "Light", 0.0, 1.2, 0.01, 0.34),
        ParamDef::new("glow", "Hub", 0.0, 1.0, 0.01, 0.05),
        ParamDef::new("open", "Reach", 0.0, 1.0, 0.01, 0.12),
        ParamDef::new("voice", "Voice", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("furl", "Furl", 0.0, 1.0, 0.01, 0.0),
        // Speaking (the plate's own voice pleats it whole; a voice heard pleats it a little), the ordered dither
        // between the inks (0 a smooth ramp) and the warm pilot where the creases meet.
        ParamDef::new("say", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("dither", "Dither", 0.0, 1.0, 0.01, 1.0),
        ParamDef::new("pilot", "Pilot", 0.0, 1.0, 0.01, 1.0),
    ],
    colors: &[
        // Vulpi blue: the brand's accent on dark over its accent on light.
        ColorDef::new("color1", "Tint", "#5fd6ff"),
        ColorDef::new("color2", "Deep", "#1257c2"),
    ],
    presets: &[
        // orbPose: idle (still).
        StatePreset {
            state: Idle,
            params: &[
                ("input_volume", 0.12),
                ("output_volume", 0.272),
                ("listen", 0.05),
                ("energy", 0.34),
                ("calm", 0.34),
                ("glow", 0.05),
                ("open", 0.12),
            ],
            colors: &[],
        },
        // listening: flow 0.35, spin 0.14.
        StatePreset {
            state: Listening,
            params: &[
                ("time", 0.315),
                ("animation", 0.217),
                ("input_volume", 0.3),
                ("output_volume", 0.496),
                ("listen", 0.46),
                ("energy", 0.62),
                ("calm", 0.62),
                ("glow", 0.46),
                ("open", 0.3),
            ],
            colors: &[],
        },
        // thinking: flow 1.5, spin 0.9 (the breath is the host's).
        StatePreset {
            state: Thinking,
            params: &[
                ("time", 1.35),
                ("animation", 0.945),
                ("input_volume", 0.18),
                ("output_volume", 0.4),
                ("listen", 0.24),
                ("energy", 0.5),
                ("calm", 0.5),
                ("glow", 0.24),
                ("open", 0.18),
                ("furl", 1.0),
            ],
            colors: &[],
        },
        // speaking: flow 0.5, spin 0.26.
        StatePreset {
            state: Speaking,
            params: &[
                ("time", 0.45),
                ("animation", 0.313),
                ("input_volume", 0.34),
                ("output_volume", 0.64),
                ("listen", 0.5),
                ("energy", 0.8),
                ("calm", 0.8),
                ("glow", 0.5),
                ("open", 0.34),
                ("say", 1.0),
            ],
            colors: &[],
        },
    ],
};

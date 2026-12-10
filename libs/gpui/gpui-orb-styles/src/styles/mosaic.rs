//! Mosaic: voice-ring's pixel, "a ball of square pixels, halftone shaded; a voice bulges it and lights it in rings",
//! ported from Libraries.dev's packages/voice-ring (src/engine/pixel.ts and what it calls in core.ts; MIT, Copyright
//! (c) 2026 Jakub Antalik; the notice is `LICENSE-voice-ring`). Upstream calls it "pixel"; the Glyph's Look picker
//! already has a Pixel look (vulpine_gpui_looks::paint::PaintMode::Pixel), so this one is Mosaic.
//!
//! A sphere sampled on a fixed grid (17 cells across, fewer on a small orb), each cell a square pixel: the lit side big
//! and dense, the shadow side small and faint, the limb fading; a soft texture drifts over the ball so it turns under
//! the grid. The voice bulges the outline and lights the ball in rings from the centre out, the lows in the middle and
//! the highs at the rim (the face's spectrum, `voice_s0` .. `voice_s7`, `crate::voice_shape`). Drawn per pixel (`mosaic.wgsl`).
//!
//! The states: at rest the ball still; listening the user's voice lights its rings, and in a quiet room slow rings
//! ripple out through them (on the bar); thinking the texture spins and a scan line sweeps pole to pole; speaking the
//! agent's voice lights them. Opal colours it from the centre out.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "mosaic",
    label: "Mosaic",
    name: "Mosaic",
    note: "a ball of square halftone pixels that the voice lights in rings from the centre out",
    provenance: Provenance::Port("voice-ring"),
    labs: true,
    frag: concat!(
        include_str!("../opal.wgsl"),
        include_str!("voice_ring.wgsl"),
        include_str!("mosaic.wgsl")
    ),
    params: &[
        // The voice clock (upstream's `drive`, orb seconds): the driver runs it with the agent's level, on top of the
        // ambient pace the shader adds (upstream's driveGain x speed, 1.6 x 1.2).
        ParamDef::rate("drive", "Voice pace", 0.0, 12.0, 0.01, 1.92),
        // Thinking's turn of the texture (upstream's processing spin, 2.1 rad an orb second at its tuned speed).
        ParamDef::rate("spin", "Spin", 0.0, 8.0, 0.01, 0.0),
        // Upstream's knobs: the texture's own turn, the light's share, the texture's, the limb's fade, the ink's
        // strength, the gap between pixels, the pixels' size (its dotSize) and how far the voice grows and bulges it.
        ParamDef::new("turn", "Texture turn", 0.0, 1.0, 0.01, 0.12),
        ParamDef::new("shade", "Shading", 0.0, 1.0, 0.01, 0.7),
        ParamDef::new("texture", "Texture", 0.0, 1.0, 0.01, 0.35),
        ParamDef::new("fade", "Limb fade", 0.0, 2.0, 0.01, 1.3),
        ParamDef::new("strength", "Ink", 0.2, 2.0, 0.01, 1.38),
        ParamDef::new("gap", "Gap", 0.0, 0.8, 0.01, 0.24),
        ParamDef::new("size", "Pixel size", 0.2, 1.5, 0.01, 0.55),
        ParamDef::new("zoom", "Voice grow", 0.0, 0.6, 0.01, 0.3),
        ParamDef::new("deform", "Bulge", 0.0, 3.0, 0.01, 1.7),
        // The voice's three bands and its spectrum, pinned by the face (`crate::voice_shape`).
        ParamDef::new("voice_lo", "Lows", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_mid", "Mids", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_hi", "Highs", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_s0", "Ring 1", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_s1", "Ring 2", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_s2", "Ring 3", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_s3", "Ring 4", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_s4", "Ring 5", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_s5", "Ring 6", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_s6", "Ring 7", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_s7", "Ring 8", 0.0, 1.0, 0.01, 0.0),
        // How far upstream's frame is magnified, as its radius in the stage's half side (upstream's own: 0.72).
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.76),
        // Ink (0, upstream's grey on the dark substrate) or Opal (1, the ported spectrum,
        // src/opal.rs).
        ParamDef::new("palette", "Opal", 0.0, 1.0, 1.0, 1.0),
        // Opal's ramp (0 the gold crown, 1 the vulpine orange beside the coral, 2 the orange crown), its wide colour
        // (pinned by OrbFace::set_wide_gamut), its grade and its sway.
        ParamDef::new("ramp", "Ramp", 0.0, 2.0, 1.0, 1.0),
        ParamDef::new("wide", "Wide colour", 0.0, 1.0, 1.0, 0.0),
        ParamDef::new("hue", "Hue turn", -180.0, 180.0, 1.0, 0.0),
        ParamDef::new("chroma", "Colourfulness", 0.0, 2.0, 0.01, 1.0),
        ParamDef::new("drift", "Colour drift", 0.0, 2.0, 0.01, 1.0),
        // The dark glass the marks lie on: its radius (the registry's body) and its opacity.
        ParamDef::new("glass", "Glass radius", 0.3, 1.0, 0.01, 0.9),
        ParamDef::new("ground", "Glass", 0.0, 1.0, 0.01, 1.0),
        // The state weights, the voice's onsets and the mic off (`face::MUTE`: Opal's colours live in the WGSL).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("mute", "Mic off", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        // Opal's vulpine stop (#ff5a00 on an 8-bit surface; its Display P3 twin pinned on a wide one) and the ink.
        ColorDef::new("vulpine", "Vulpine orange", "#ff5a00"),
        ColorDef::new("ink", "Ink", "#ffffff"),
    ],
    presets: &[
        StatePreset {
            state: Idle,
            params: &[],
            colors: &[],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("hue", -28.0)],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[("think", 1.0), ("drive", 4.0), ("spin", 3.3)],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("hue", 18.0)],
            colors: &[],
        },
    ],
};

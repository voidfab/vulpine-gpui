//! Aura (Libraries.dev prioritised): voice-ring's aura, "a voice-reactive ring of light", ported from Libraries.dev's
//! packages/voice-ring (src/engine/aura.ts, core.ts's skinField and light.ts's painter; MIT, Copyright (c) 2026 Jakub
//! Antalik; the notice is `LICENSE-voice-ring`).
//!
//! Six rings lean a few degrees off the view axis, each on its own heading, bundled into one glassy ribbon that
//! thickens where they part; one skin field bends them together; a conic spectrum (gold at the top, coral, pink,
//! violet, blue) runs round it through a halo, a bloom, chromatic fringes, a crisp core and a white hot spot, added as
//! light is. The web draws 6 rings of 140 segments in about eleven canvas stroke passes; this draws the same figure per
//! pixel (`aura.wgsl`). Upstream's `orbit` and `sash` are this crate's Orbits and Ribbon; its `signal` (a tumbling
//! great-circle wireframe) is not this crate's Signal (a banded lit sphere), and is not ported.
//!
//! The states, on upstream's own motion: at rest the ribbon as upstream draws it; listening, the spectrum turned a
//! little cooler and the user's level bending, swelling and brightening it; thinking, upstream's processing (the ring
//! drawn in a touch, brighter, a bigger halo, the spectrum spun round and the hot spot swept), faded in and out by the
//! thinking weight; speaking, a touch warmer, the agent's level driving it and its voice clock. As upstream splits it,
//! the shape breathes with the phrase (the swell and the skin's lobes on the face's slow envelopes) and the light
//! follows the syllables (half the fast level, half the slow one). And while it waits or thinks it bends toward the
//! pointer like a membrane (upstream's hover bend, `crate::hover`), its far side put.
//!
//! Aura is a curtain of light bent into a hoop. The six rings are the folds of one pleated veil; between them the veil
//! hangs, seen through, as bright as the path through it (thin face on, piled into a line edge on), combed with slanted
//! rays that stream along it, each pleat its own way. Live and quiet the rays stream and the pleats slide past each
//! other; a voice bends the hoop, sharpens the rays and runs them faster; thinking draws it in and runs every ray one
//! way with the spectrum. The voice no longer swells or brightens it (the Mercury method: no pulse, a fixed
//! silhouette): upstream's two answers stay as knobs (`zoom` 0.17 and `lift` 1 are upstream's), and with `veil` 0
//! beside them Aura is the frame it was, byte for byte (`aura_veil_tests`). Opal, the colouring, is untouched.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "aura",
    label: "Aura",
    name: "Aura",
    note: "a curtain of light bent into a hoop: six bright folds, a veil combed with rays between them, a spectrum running round it; the voice bends it and runs its rays",
    provenance: Provenance::Port("voice-ring"),
    labs: true,
    // Opal (the spectrum and light painter, `crate::opal`) first, then the skin field (`skin.wgsl`, its own file so
    // Meridian bends on the same text), then the rings.
    frag: concat!(
        include_str!("../opal.wgsl"),
        include_str!("../skin.wgsl"),
        include_str!("aura.wgsl")
    ),
    params: &[
        // The voice clock (upstream's `drive`, orb seconds): the driver runs it with the agent's level, on top of the
        // ambient pace the shader adds.
        ParamDef::rate("drive", "Voice pace", 0.0, 8.0, 0.01, 3.2),
        // Thinking's turn of the spectrum, in turns (upstream's processing spin, 2.1 rad a second at its tuned speed).
        ParamDef::rate("spin", "Spin", 0.0, 6.0, 0.01, 0.0),
        // The rest radius, in the stage's half side (upstream's 0.56 of half, scaled so the halo meets the stage).
        ParamDef::new("radius", "Radius", 0.3, 1.0, 0.01, 0.69),
        // How far the phrase swells the hoop. Off: the voice bends Aura, it does not pump it (upstream's is 0.17).
        ParamDef::new("zoom", "Swell", 0.0, 0.5, 0.01, 0.0),
        ParamDef::new("deform", "Bend", 0.0, 3.0, 0.01, 1.45),
        ParamDef::new("bulge", "Bulge size", 0.3, 4.0, 0.01, 1.75),
        ParamDef::new("lean", "Lean", 0.0, 1.5, 0.01, 0.91),
        ParamDef::new("gap", "Ring gap", 0.0, 0.1, 0.001, 0.02),
        // The core's width, in rest radii (upstream's 1.85 px line at the Glyph's stage).
        ParamDef::new("line", "Line", 0.005, 0.08, 0.001, 0.026),
        ParamDef::new("brightness", "Brightness", 0.2, 2.0, 0.01, 0.78),
        ParamDef::new("halo", "Halo", 0.0, 2.0, 0.01, 0.5),
        ParamDef::new("bloom", "Bloom", 0.0, 2.0, 0.01, 0.55),
        ParamDef::new("bloom_size", "Bloom size", 0.2, 3.0, 0.01, 1.4),
        ParamDef::new("glow_size", "Glow size", 0.2, 2.0, 0.01, 1.0),
        // The glow's blur, in rest radii (upstream's 3.7 px softness).
        ParamDef::new("soft", "Softness", 0.0, 0.2, 0.001, 0.041),
        ParamDef::new("fringe", "Fringe", 0.0, 3.0, 0.01, 1.0),
        ParamDef::new("spec", "Highlight", 0.0, 3.0, 0.01, 1.4),
        ParamDef::new("spec_size", "Highlight size", 0.2, 2.0, 0.01, 1.0),
        ParamDef::new("core", "Core", 0.0, 2.0, 0.01, 1.0),
        // The spectrum's grade (upstream's look.hue and look.chroma), and how far its start sways with the clocks.
        ParamDef::new("hue", "Hue turn", -180.0, 180.0, 1.0, 0.0),
        ParamDef::new("chroma", "Colourfulness", 0.0, 2.0, 0.01, 1.0),
        ParamDef::new("drift", "Colour drift", 0.0, 2.0, 0.01, 1.0),
        // Opal's ramp (a quantizer no state moves): 0 upstream's gold crown, 1 the vulpine orange beside the coral, 2 the
        // vulpine orange as the crown.
        ParamDef::new("ramp", "Ramp", 0.0, 2.0, 1.0, 1.0),
        // 1 when the host draws into a float target a P3 window shows (OrbFace::set_wide_gamut pins it): the spectrum
        // stays in Display P3 instead of clipping to sRGB.
        ParamDef::new("wide", "Wide colour", 0.0, 1.0, 1.0, 0.0),
        // The dark glass the light lies on (the dotted looks' glass): its radius, the registry's body, and its opacity
        // (0 the bare light, as upstream draws it on its page). Off as it ships, the light alone over what lies under
        // the face; its ring is then light, not a body, and is exempt from the same-size band (`alive_tests`).
        ParamDef::new("glass", "Glass radius", 0.3, 1.0, 0.01, 0.9),
        ParamDef::new("ground", "Glass", 0.0, 1.0, 0.01, 0.0),
        // The state weights (each 1 in its own state, gliding on the driver's spring), the voice's onsets (pinned by
        // the face) and the mic off (`face::MUTE`): the fringes and the hot spot are WGSL colours, so it greys itself.
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("mute", "Mic off", 0.0, 1.0, 0.01, 0.0),
        // The voice's shape the face pins (`crate::voice_shape`): the highs on the fast envelope for the fine ripple,
        // the phrase level and its two lower bands on the slow one (voice.ts's 0.35 s up, 0.9 s down) for the swell and
        // the broad lobes, so the shape breathes with phrases while the light follows syllables. Each 0 at rest and
        // under Reduce Motion.
        ParamDef::new("voice_hi", "Highs", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_soft", "Phrase", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_soft_lo", "Phrase lows", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("voice_soft_mid", "Phrase mids", 0.0, 1.0, 0.01, 0.0),
        // The hover bend the face pins (`crate::hover`): the eased pointer in the stage's units and how much it bends
        // the ring (0 none; upstream's 0.55 near the rim while the face waits or thinks).
        ParamDef::new("pointer_x", "Pointer x", -2.0, 2.0, 0.01, 0.0),
        ParamDef::new("pointer_y", "Pointer y", -2.0, 2.0, 0.01, 0.0),
        ParamDef::new("pointer_amount", "Hover bend", 0.0, 0.9, 0.01, 0.0),
        // The veil between the folds (its light where a sheet is seen face on, as a share of the frame's full light; 0
        // draws the six lines alone, as Aura was), and how much of upstream's brightening on the voice is let through
        // (0 none: the light holds while the voice bends the hoop and runs the rays; 1 upstream's).
        ParamDef::new("veil", "Veil", 0.0, 0.4, 0.01, 0.15),
        ParamDef::new("lift", "Voice glow", 0.0, 1.0, 0.01, 0.0),
    ],
    // Opal's stops clockwise from the crown (aura.ts's SPECTRUM, the gold Opal's own), and the vulpine orange
    // (#ff5a00 on an 8-bit surface; its Display P3 twin pinned on a wide one).
    colors: &[
        ColorDef::new("vulpine", "Vulpine orange", "#ff5a00"),
        ColorDef::new("coral", "Coral", "#ff6e78"),
        ColorDef::new("pink", "Pink", "#ff50aa"),
        ColorDef::new("violet", "Violet", "#be50ff"),
        ColorDef::new("blue", "Blue", "#5a5cff"),
        ColorDef::new("azure", "Azure", "#3c84ff"),
        ColorDef::new("lilac", "Lilac", "#aa5aff"),
        ColorDef::new("rose", "Rose", "#f068a5"),
    ],
    presets: &[
        StatePreset {
            state: Idle,
            params: &[],
            colors: &[],
        },
        StatePreset {
            state: Listening,
            params: &[("listen", 1.0), ("hue", -28.0), ("brightness", 0.86)],
            colors: &[],
        },
        StatePreset {
            state: Thinking,
            params: &[("think", 1.0), ("spin", 0.7)],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[("talk", 1.0), ("hue", 18.0), ("brightness", 0.9)],
            colors: &[],
        },
    ],
};

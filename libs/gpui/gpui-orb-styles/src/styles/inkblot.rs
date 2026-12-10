//! Inkblot (this repository's): SHDR-29's LED tile wall folded into a mirrored inkblot that hides a speaking fox
//! head, obstructed like a Rorschach blot. The wall, the tiles and the blob field are
//! SHDR-29's (orbkit, MIT; the notice is `libs/gpui/gpui-orb-styles/LICENSE-orbkit`), SHDR-29 itself is unchanged; what
//! this variant adds is in `inkblot.wgsl`, each part under its own comment.
//!
//! The face reads the same inputs as every style: its presence is a per-state param (`face`), so it glides with the
//! state; the input level sharpens it, the output level opens its jaw, and Reduce Motion draws it still and faint.
//!
//! The look kept (white LEDs and confetti on a dark wall, a mirrored blot, the fox in it) on the Mercury method: the
//! blot is a few broad masses with an edge that wicks tile by tile, stirred by an area-keeping stir in place of rolling
//! round the ball, and the voice no longer pumps the panel. The look as it was is kept whole under
//! `src/fixtures/breathing_four_before_quiet`.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "inkblot",
    label: "Inkblot",
    name: "Inkblot",
    note: "the LED wall folded into a mirrored inkblot, a fox face surfacing in it to listen and speak",
    provenance: Provenance::Vulpine,
    labs: false,
    frag: include_str!("inkblot.wgsl"),
    params: &[
        // SHDR-29's schema, in its order.
        ParamDef::rate("drift", "Drift", 0.0, 10.0, 0.05, 0.4),
        ParamDef::rate("churn", "Churn", 0.0, 10.0, 0.05, 0.5),
        ParamDef::new("swirl", "Fluidity", 0.0, 3.0, 0.015, 1.1),
        ParamDef::rate("shuffle", "Shuffle", 0.0, 20.0, 0.1, 0.6),
        ParamDef::new("pulse", "Pulse depth", 0.0, 2.0, 0.01, 0.0),
        // 0 as it ships (the roll fed new ink into view: the wall's breath); the knob stays.
        ParamDef::rate("spin", "Roll", 0.0, 5.0, 0.03, 0.0),
        ParamDef::new("radius", "Radius", 0.15, 3.0, 0.015, 0.9),
        ParamDef::new("cells", "Tile grid", 16.0, 160.0, 2.0, 48.0),
        ParamDef::new("scale", "Blob scale", 0.3, 10.0, 0.1, 1.3),
        ParamDef::new("coverage", "Coverage", 0.0, 1.2, 0.01, 0.52),
        ParamDef::new("confetti", "Confetti", 0.0, 1.0, 0.01, 0.18),
        // 0.25 (0.6 lit the wall's upper half and left its lower half dark: a split, not a blot).
        ParamDef::new("light", "Key light", 0.0, 3.0, 0.015, 0.25),
        ParamDef::new("gain", "Panel gain", 0.05, 5.0, 0.05, 1.0),
        ParamDef::new("contrast", "Contrast", 0.15, 10.0, 0.05, 1.0),
        // The listening and speaking weights (each is 1 in its own state; they glide on the driver's spring) and the
        // voice's onsets (pinned by the face, `face::KICK`).
        ParamDef::new("listen", "Listening", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("kick", "Onset", 0.0, 1.0, 0.01, 0.0),
        // Join fix: the thinking weight, for the loading scan (1 while thinking, gliding)
        ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
        // The fold and the hidden face.
        ParamDef::new("fold", "Fold", 0.0, 1.0, 0.01, 1.0),
        ParamDef::new("face", "Face", 0.0, 1.0, 0.01, 0.2),
        ParamDef::new("size", "Face size", 0.4, 1.6, 0.01, 0.95),
        ParamDef::new("ink", "Ragged ink", 0.0, 2.0, 0.01, 0.8),
        ParamDef::new("obscure", "Obscured", 0.0, 1.0, 0.01, 0.8),
        ParamDef::rate("surface", "Surfacing", 0.0, 4.0, 0.02, 0.15),
        ParamDef::new("jaw", "Jaw", 0.0, 2.0, 0.01, 1.0),
        ParamDef::new("bleed", "Ink bleed", 0.0, 3.0, 0.01, 1.0),
        ParamDef::new("bloom", "Rim bloom", 0.0, 2.0, 0.01, 0.6),
        // The area-keeping stir of the folded sheet, and how far the blot's edge wicks tile by tile.
        ParamDef::new("stir", "Stir", 0.0, 2.0, 0.01, 1.0),
        ParamDef::new("feather", "Wicking", 0.0, 0.5, 0.005, 0.05),
    ],
    colors: &[
        ColorDef::new("lit", "Lit tile", "#fff2dd"),
        ColorDef::new("wall", "Wall", "#161616"),
    ],
    // The face's presence staged on the stirred blot: idle shows it faintly and mostly sunk, the user speaking brings
    // it up (the mic sharpens it in the shader), thinking dissolves it back into the wall LED by LED under the loading
    // wipe and a quicker stir, and speaking holds it up while the voice works the jaw. The lit tile's white leans with
    // the state (warm, cool, lilac, amber).
    presets: &[
        // idle: the blot is stirred slowly; the face is faint and mostly under it
        StatePreset {
            state: Idle,
            params: &[
                ("drift", 0.4),
                ("churn", 0.5),
                ("shuffle", 0.6),
                ("pulse", 0.0),
                ("spin", 0.0),
                ("coverage", 0.52),
                ("gain", 1.0),
                ("face", 0.2),
                ("ink", 0.8),
                ("obscure", 0.8),
                ("surface", 0.15),
            ],
            colors: &[("lit", "#fff2dd")],
        },
        // listening: the face comes up through the blot to listen
        StatePreset {
            state: Listening,
            params: &[
                ("listen", 1.0),
                ("drift", 0.25),
                ("churn", 0.4),
                ("coverage", 0.5),
                ("face", 0.8),
                ("ink", 0.55),
                ("obscure", 0.6),
                ("surface", 0.35),
            ],
            colors: &[("lit", "#eaf4ff")],
        },
        // thinking: the stir quickens, the confetti reshuffles, and the face dissolves back into the wall
        StatePreset {
            state: Thinking,
            params: &[
                ("think", 1.0),
                ("drift", 0.1),
                ("churn", 1.9),
                ("shuffle", 5.0),
                ("pulse", 0.0),
                ("spin", 0.0),
                ("coverage", 0.5),
                ("gain", 1.0),
                ("face", 0.0),
                ("ink", 1.2),
                ("surface", 0.6),
            ],
            colors: &[("lit", "#ece2ff")],
        },
        // speaking: the face holds up and the voice opens its jaw
        StatePreset {
            state: Speaking,
            params: &[
                ("talk", 1.0),
                ("drift", 0.45),
                ("churn", 0.9),
                ("shuffle", 1.2),
                ("pulse", 0.0),
                ("spin", 0.0),
                ("coverage", 0.5),
                ("gain", 1.0),
                ("face", 0.95),
                ("ink", 0.6),
                ("obscure", 0.6),
                ("surface", 0.4),
            ],
            colors: &[("lit", "#ffe6c4")],
        },
    ],
};

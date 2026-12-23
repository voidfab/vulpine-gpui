//! The Iris: a lens aperture instead of a glass ball, this repository's own (MIT). Nine blades around a glowing core
//! open with the operator's voice while listening, close to a narrow opening and turn while the assistant thinks,
//! bloom wide and pulse with its voice while it speaks, and rest half open at idle. The anatomy and the states are the
//! Glyph's web face: its reference, not its pixels.
//!
//! The face drives it ([`crate::face::iris`]): every param is pinned each frame, as the classic disc's are. The presets
//! below are its poses for a host that lets the registry's driver run it instead, with the blade turn, the thinking
//! reticle's sweep and the ember's drift as rates the driver integrates.
//!
//! The Iris is a lantern eye, lit from within. While a session is live the core is a fire that drifts outward in slow
//! patches, runs light along the fibres and lights the nine blades one after another, while the lens holds dead centre;
//! a voice draws it. At idle, with the mic off and under Reduce Motion the fire is banked and the Iris draws exactly as
//! it did before.

use crate::OrbState::{Idle, Listening, Speaking, Thinking};
use crate::{ColorDef, OrbStyle, ParamDef, Provenance, StatePreset};

pub static STYLE: OrbStyle = OrbStyle {
    id: "iris",
    label: "Iris",
    name: "Iris",
    note: "a lens aperture lit from within: nine blades around a banked ember, a machined bezel, its fire walking the blades and running the fibers",
    provenance: Provenance::Vulpine,
    labs: false,
    frag: include_str!("iris.wgsl"),
    params: &[
        // The aperture: 0 shut, 1 wide (the web's `open`, with the micro-animations' offsets on top).
        ParamDef::new("open", "Opening", 0.0, 1.15, 0.01, 0.5),
        // The blade ring's turn, radians (a rate on the driver: thinking turns it).
        ParamDef::rate("rotation", "Blade turn", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("glow", "Core glow", 0.0, 1.6, 0.01, 0.55),
        ParamDef::new("halo", "Halo", 0.0, 1.6, 0.01, 0.0),
        // How far the mic-off fade has gone (the colours are faded by the face; this dims the core's heat).
        ParamDef::new("grey", "Mic off", 0.0, 1.0, 0.01, 0.0),
        // The glance, face units (148 across): the blades and the core shift inside the bezel.
        ParamDef::new("look_x", "Glance x", -6.0, 6.0, 0.01, 0.0),
        ParamDef::new("look_y", "Glance y", -6.0, 6.0, 0.01, 0.0),
        // The reticle's search along the fibres: how much, and where its arcs are, radians (a rate on the driver).
        ParamDef::new("ret_search", "Reticle search", 0.0, 1.0, 0.01, 0.0),
        ParamDef::rate("ret_angle", "Reticle sweep", 0.0, 7.0, 0.01, 0.0),
        // The specular sweep across the bezel ring: where it is (0..1 across the top arc) and how bright.
        ParamDef::new("sweep", "Sweep place", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("sweep_amt", "Sweep", 0.0, 1.0, 0.01, 0.0),
        // The speaking pulse: syllable onsets light the limbus.
        ParamDef::new("pulse", "Pulse", 0.0, 1.0, 0.01, 0.0),
        // The chromatic fringe at the bezel's outer edge and the catchlight on the glass.
        ParamDef::new("fringe", "Fringe", 0.0, 1.0, 0.01, 1.0),
        ParamDef::new("catch", "Catchlight", 0.0, 1.0, 0.01, 1.0),
        ParamDef::new("small", "Drawn small", 0.0, 1.0, 1.0, 0.0),
        // The Iris lab: yaw and pitch (radians) with the layers' parallax, the dolly (lean in), the surface (0
        // machined, 1 ceramic, 2 carbon weave, 3 bioluminescent, 4 holographic film), the glimmer's scale, and the
        // three lab effects (lens flare, caustics with their clock, scan-light's place and brightness). Their defaults
        // draw the Iris as it was.
        ParamDef::new("tilt_x", "Yaw", -0.6, 0.6, 0.01, 0.0),
        ParamDef::new("tilt_y", "Pitch", -0.6, 0.6, 0.01, 0.0),
        ParamDef::new("dolly", "Lean in", -1.0, 1.0, 0.01, 0.0),
        ParamDef::new("texture", "Surface", 0.0, 4.0, 1.0, 0.0),
        ParamDef::new("glimmer", "Glimmer", 0.0, 2.0, 0.01, 1.0),
        ParamDef::new("flare", "Lens flare", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("caustic", "Caustics", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("lab_time", "Caustic clock", 0.0, 1000.0, 0.01, 0.0),
        ParamDef::new("scan_at", "Scan place", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("scan_amt", "Scan-light", 0.0, 1.0, 0.01, 0.0),
        // The reticle's tightening ring (where it is, 0 at the fibres' outer edge to 1 near the centre, and how bright)
        // and its lock (speaking).
        ParamDef::new("ret_ring", "Reticle ring", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("ret_ring_amt", "Reticle tighten", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("ret_lock", "Reticle lock", 0.0, 1.2, 0.01, 0.0),
        // The thinking reticle's variant (0 the three arcs, 1 the Reticulating splines) and the splines' target lock
        // (`face::iris::reticle`): the sweep head's place round the core in fibres (continuous, wrapped at 60), its
        // comet tail's length in fibres, and the lock flash as the search hands off to the speaking lock.
        ParamDef::new("ret_style", "Reticle variant", 0.0, 1.0, 1.0, 0.0),
        ParamDef::new("ret_head", "Sweep head", 0.0, 60.0, 0.01, 0.0),
        ParamDef::new("ret_tail", "Sweep tail", 0.0, 12.0, 0.01, 3.0),
        ParamDef::new("ret_flash", "Lock flash", 0.0, 1.0, 0.01, 0.0),
        // The ember (`face::iris::ember`): how awake the fire behind the blades is (0 at idle, with the mic off and
        // under Reduce Motion: the Iris then draws as it did before) and its clock (a rate on the driver; the face
        // wraps it, and a voice only quickens it).
        ParamDef::new("fire", "Ember", 0.0, 1.0, 0.01, 0.0),
        ParamDef::rate("fire_t", "Ember drift", 0.0, 3.0, 0.01, 0.0),
        ParamDef::new("ret_work", "Tool search", 0.0, 1.0, 0.01, 0.0),
        ParamDef::new("ret_range", "Result lamps", 0.0, 3.0, 1.0, 0.0),
        ParamDef::new("ret_pull", "Result sweep", 0.0, 1.0, 0.01, 0.0),
    ],
    colors: &[
        // The Glyph's `steady` mood: the light and the ember. The field (the bezel and the blades' dark) is the ember
        // at a tenth, in the fragment, so the mic-off fade of the two colours greys it too.
        ColorDef::new("ink", "Light", "#e8c48c"),
        ColorDef::new("ember", "Ember", "#b47830"),
        // The target-lock red: the Reticulating splines' sweep and its lock flash, readable on the dark glass.
        ColorDef::new("lock", "Target lock", "#ff3b2f"),
    ],
    presets: &[
        // irisPose: idle, half open.
        StatePreset {
            state: Idle,
            params: &[("open", 0.5), ("glow", 0.55), ("halo", 0.0)],
            colors: &[],
        },
        StatePreset {
            state: Listening,
            params: &[
                ("open", 0.56),
                ("glow", 0.6),
                ("halo", 0.12),
                ("fire", 1.0),
                ("fire_t", 0.55),
            ],
            colors: &[],
        },
        // thinking: a narrow opening that turns (0.55 rad/s), the reticle searching along the fibres.
        StatePreset {
            state: Thinking,
            params: &[
                ("open", 0.32),
                ("glow", 0.85),
                ("halo", 0.12),
                ("rotation", 0.55),
                ("ret_search", 1.0),
                ("ret_angle", 2.0),
                ("fire", 0.6),
                ("fire_t", 0.95),
            ],
            colors: &[],
        },
        StatePreset {
            state: Speaking,
            params: &[
                ("open", 0.8),
                ("glow", 0.85),
                ("halo", 0.28),
                ("ret_lock", 1.0),
                ("fire", 1.0),
                ("fire_t", 0.8),
            ],
            colors: &[],
        },
    ],
};

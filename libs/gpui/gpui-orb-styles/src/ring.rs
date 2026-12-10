//! The ring light on the faces that are not orbs. The Glyph's web faces wear a lit rim whose brightness says the
//! phase, a soft halo, an arc that fills while the person speaks and a comet that runs the rim while the assistant
//! thinks (`avatar/FaceLayer.tsx`, `faceLayer.css`, with a switch). The orbs draw their own ring; a face gets this
//! one, in the mood's ink.
//!
//! The pure half here ([`look`]: the page's `ringStrength` and `faceGlowLevel`, the arc, the comet) is a function of
//! what the face already knows ([`crate::FaceInputs`]) plus the switch and the voice-activity progress ([`Ring`]), so a
//! test reads it. [`crate::render::RingPass`] draws it over the face, inside the face's own stage: the native window is
//! the face's stage, so the ring sits on the stage's edge, not four points outside it as the page's does.
//!
//! Nothing here is vulpine's: three colours, a phase and two numbers in, one block of floats out.

use crate::face::FaceInputs;
use crate::tint::Triad;
use crate::Phase;

/// The ring light's switch and its one live input: the page's `vad` (how far the turn is from being taken, 0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub vad: f32,
}

/// Seconds a turn of the comet takes (`face-ring-sweep`, 1.8 s linear).
pub const COMET_SECONDS: f64 = 1.8;

/// The mic-off ink (the page's `118 111 100`) and the steady ink a face without a mood wears.
const MUTED_INK: [u8; 3] = [118, 111, 100];
const STEADY_INK: [u8; 3] = [232, 196, 140];

/// What the ring draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingLook {
    /// sRGB 0..1.
    pub ink: [f32; 3],
    /// The rim's brightness and the halo's, 0..1.
    pub rim: f32,
    pub halo: f32,
    /// How much of the rim the arc lights, from the top clockwise (0..1), while the person speaks.
    pub arc: Option<f32>,
    /// Whether the comet runs the rim (thinking, the mic on).
    pub comet: bool,
}

/// `ringStrength`: how bright the rim and the halo are in a phase.
fn strength(phase: Phase, audio: bool) -> (f32, f32) {
    if !audio {
        return (0.22, 0.0);
    }
    match phase {
        Phase::Listening => (0.55, 0.28),
        Phase::Armed => (0.9, 0.5),
        Phase::Thinking => (0.3, 0.18),
        Phase::Speaking => (0.7, 0.42),
        Phase::Idle => (0.34, 0.1),
    }
}

/// The ring the face draws, or none when the switch is off or the face is not one (an orb draws its own ring).
pub fn look(inputs: &FaceInputs) -> Option<RingLook> {
    let ring = inputs.ring?;
    crate::faces::of(inputs.style)?;
    let audio = inputs.audio_enabled;
    let (rim, halo) = strength(inputs.phase, audio);
    // `faceGlowLevel`: the assistant's voice while it speaks, the mic otherwise.
    let level = (if !audio {
        0.0
    } else if inputs.phase == Phase::Speaking {
        inputs.output
    } else {
        inputs.input
    })
    .clamp(0.0, 1.0) as f32;
    let ink = if !audio {
        MUTED_INK
    } else {
        inputs.mood.map_or(STEADY_INK, |Triad { ink, .. }| ink)
    };
    let listening = audio && matches!(inputs.phase, Phase::Listening | Phase::Armed);
    let vad = if ring.vad.is_finite() {
        ring.vad.clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some(RingLook {
        ink: ink.map(|c| f32::from(c) / 255.0),
        rim: (rim + level * 0.2).min(1.0),
        halo: (halo + level * 0.3).min(1.0),
        arc: listening.then_some(1.0 - vad),
        comet: audio && inputs.phase == Phase::Thinking,
    })
}

/// Floats in the block (`RingUniforms` in `ring.wgsl`).
pub const RING_FLOATS: usize = 16;

/// The uniform block for `look` on a `res`-pixel target: the stage's corner (a share of the side), one point in
/// pixels, and the comet's turn at `now` (0..1; held at the top under Reduce Motion).
pub fn uniforms(
    look: &RingLook,
    corner: f32,
    px: f32,
    now: f64,
    reduced: bool,
) -> [f32; RING_FLOATS] {
    let turn = if reduced {
        0.0
    } else {
        (now / COMET_SECONDS).fract() as f32
    };
    let mut u = [0.0; RING_FLOATS];
    u[2] = corner;
    u[3] = px;
    u[4..7].copy_from_slice(&look.ink);
    u[7] = look.rim;
    u[8] = look.halo;
    u[9] = look.arc.unwrap_or(-1.0);
    u[10] = if look.comet { turn } else { -1.0 };
    u
}

/// Whether the ring needs another frame: only the comet moves, and not under Reduce Motion.
pub fn moving(look: &RingLook, reduced: bool) -> bool {
    look.comet && !reduced
}

/// The block as bytes.
pub fn to_bytes(block: &[f32; RING_FLOATS]) -> Vec<u8> {
    block.iter().flat_map(|f| f.to_ne_bytes()).collect()
}

pub const RING_WGSL: &str = include_str!("ring.wgsl");

#[cfg(test)]
#[path = "ring_tests.rs"]
mod tests;

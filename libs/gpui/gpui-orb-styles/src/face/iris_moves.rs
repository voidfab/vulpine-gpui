//! The Iris's micro-animations as a table (moved out of face/iris.rs to keep that file under its ceiling): what moves,
//! on which element, for how long, on which curve, and why. The receipt prints it.

/// One micro-animation: what moves, on which element, for how long, on which curve, and why.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub name: &'static str,
    pub element: &'static str,
    /// The trigger: the signal that starts it.
    pub trigger: &'static str,
    /// Each segment's length, seconds, and its easing's name.
    pub segments: &'static [(f64, &'static str)],
    pub why: &'static str,
}

/// The Iris's micro-animations (the receipt prints this table).
pub const MOVES: [Move; 14] = [
    Move {
        name: "idle breath",
        element: "pupil (the aperture)",
        trigger: "arriving at idle from any other phase",
        segments: &[(0.36, "easeInOutSine"), (0.40, "easeInOutSine")],
        why: "one slow out-breath as the turn ends, then rest: the face exhales instead of freezing",
    },
    Move {
        name: "listening dilation",
        element: "pupil",
        trigger: "entering listening or armed",
        segments: &[(0.14, "easeOutCubic"), (0.26, "easeInOutSine")],
        why: "the pupil widens a touch beyond its pose and settles: attention, before the mic level takes over",
    },
    Move {
        name: "reticle search",
        element: "the core's fibres (behind the blades)",
        trigger: "the thinking phase: three lit arcs, each with a trailing smear, turn a third of a turn every 360 ms \
                  on average on a speed that surges and eases every 720 ms and never stops (it was a 240 ms sweep, \
                  then 120 ms hold ticked); they fade in and out over 240 ms",
        segments: &[(0.36, "surge (1 - cos)"), (0.36, "ease (1 - cos)")],
        why: "not the whole surface pulsing but a target being acquired: searching while it thinks, and never the second \
              hand on a watch",
    },
    Move {
        name: "target lock sweep (Reticulating splines)",
        element: "the core's fibres (behind the blades)",
        trigger: "the thinking phase with the splines chosen: a head glides round the fibres on a continuous clock, \
                  each lap quicker (1.8 s closing on 1.05 s), a comet tail cooling behind it, a spark running out \
                  along each fibre it crosses, and four brackets closing from behind the blades onto the lock's ticks \
                  ; it fades in and out over 240 ms",
        segments: &[(0.24, "easeOutCubic")],
        why: "a sci-fi target being acquired, not a watch's second hand: the head never steps, the \
              fibres flare as it passes and cool after, and the laps tighten toward the lock",
    },
    Move {
        name: "lock flash",
        element: "the core's fibres and the lock ring",
        trigger: "thinking into speaking with the search showing: one bloom that hands off to the speaking lock (at \
                  most one every 340 ms)",
        segments: &[(0.12, "easeOutCubic"), (0.28, "easeInOutSine")],
        why: "the target acquired: the search collapses into the lock with one flash, then the lock alone",
    },
    Move {
        name: "reticle tighten",
        element: "the core's fibres (behind the blades)",
        trigger: "entering listening, and each onset of the speaker's level (at most one every 340 ms): a ring closes \
                  in on the centre",
        segments: &[(0.30, "easeOutCubic")],
        why: "tightening on the speaker, a beat per syllable you say",
    },
    Move {
        name: "reticle lock",
        element: "the core's fibres (behind the blades)",
        trigger: "speaking: a ring and four ticks snap in (out in 240 ms when it stops; it changes direction at most \
                  every 170 ms, so it never strobes)",
        segments: &[(0.16, "easeOutBack"), (0.24, "easeOutCubic")],
        why: "locked on: the target is acquired and it answers",
    },
    Move {
        name: "speaking pulse",
        element: "the limbus (the aperture's inner edge) and the spill",
        trigger: "syllable onsets in the output level, at most one every 340 ms (rise 30 ms, then 300 ms out)",
        segments: &[(0.30, "easeOutCubic")],
        why: "each syllable lights the rim, so the voice is seen where the eye looks; three a second at most (WCAG \
              2.3.1)",
    },
    Move {
        name: "mic-off fade",
        element: "the whole palette (the shared warm grey) and the core's heat",
        trigger: "the mic switch",
        segments: &[(0.30, "easeInOutCubic")],
        why: "the same grey every style fades to, on a deliberate curve rather than a snap",
    },
    Move {
        name: "recentre",
        element: "blades and core inside the bezel; the catchlight follows",
        trigger: "leaving thinking (idle, listening and speaking look straight out)",
        segments: &[(0.32, "easeOutCubic")],
        why: "a near-centre offset reads as a mistake; the eye is exactly centred unless it means it",
    },
    Move {
        name: "thinking wander",
        element: "blades and core inside the bezel; the catchlight follows",
        trigger: "the thinking phase: saccades between fixations held 0.85 s, a slow drift on top",
        segments: &[(0.12, "easeOutCubic")],
        why: "a deliberate, large enough look-around reads as thought; a static small offset read as off-centre",
    },
    Move {
        name: "specular sweep",
        element: "the machined bezel ring",
        trigger: "a change of phase with the mic on, when no sweep is crossing (a fast change never restarts one)",
        segments: &[(0.30, "easeInOutSine"), (0.30, "easeInOutSine")],
        why: "a glint crossing the metal marks the change once and is gone",
    },
    Move {
        name: "wake reflex",
        element: "pupil",
        trigger: "OrbFace::wake: it dilates in the dark, holds until the shutter's last ring opens, then constricts",
        segments: &[
            (0.12, "easeOutCubic"),
            (0.18, "easeOutCubic"),
            (0.22, "easeInOutSine"),
        ],
        why: "dark-adapted, the pupil constricts past its pose as light floods in and settles: a light reflex",
    },
    Move {
        name: "mood tint",
        element: "the light and the ember (the whole palette)",
        trigger: "a new tint pair from the host's mood, when the host lets the Iris follow it",
        segments: &[(0.30, "easeInOutCubic")],
        why: "the Glyph's mood recolours the Iris as it does the web face, on the same curve as the mic-off fade",
    },
];

//! The Iris's ember (0.19 levels a second): the fire behind the blades. It wakes when a session goes live (any phase
//! but idle, the mic on), burns while the session is live, and banks again at idle and with the mic off; under Reduce
//! Motion it never wakes. It is the one thing on the Iris that moves without a signal driving it, so a listening face
//! in a quiet room is not at rest. The fragment draws it from two params (`fire`, `fire_t`); a voice quickens the clock
//! and brightens nothing.

use super::{Tween, EASE_IN_OUT_SINE};
use crate::face::classic::approach;
use crate::face::Phase;

/// The fire's wake and its banking, seconds.
pub const WAKE_S: f64 = 0.7;
/// The ember's own step, seconds: with nothing else moving (a quiet room) a host draws the face this often, not every
/// display frame (`OrbFace::slow_step`). Twelve pictures a second: the fire drifts slowly, and a listening Glyph then
/// costs a fifth of a display's frames.
pub const STEP_S: f64 = 1.0 / 12.0;
/// The longest stretch one step of the clock covers, seconds: a host on the slow step is two steps late at worst; a
/// longer gap (a window hidden, a machine asleep) is not played back.
pub const LONGEST_S: f64 = 2.0 * STEP_S;
/// Where the clock wraps: the fragment reads it at 0.5, 0.85 and 0.9 of its rate into noise that loops every 64 cells
/// (`IR_LOOP` in iris.wgsl), and 1280 is the least clock at which all three have gone a whole number of loops (10, 17
/// and 18), so a wrap moves nothing. Unwrapped, the clock's f32 would coarsen the noise after some hours.
pub const LOOP: f64 = 1280.0;
/// How much a full voice quickens the drift, clock units a second on top of the phase's own.
pub const DRAUGHT_RATE: f64 = 1.4;

/// How high the fire burns in a phase while live: full, but lower while it thinks (the reticle's search is that
/// state's light, and the eye's saccades would drag a bright fire about).
pub fn height(phase: Phase) -> f64 {
    if phase == Phase::Thinking {
        0.6
    } else {
        1.0
    }
}

/// The drift's own speed in a phase, clock units a second (the fragment moves a patch about half a core's width for
/// each): steady while it listens, quicker while it thinks and speaks.
pub fn rate(phase: Phase) -> f64 {
    match phase {
        Phase::Thinking => 0.95,
        Phase::Speaking => 0.8,
        Phase::Idle | Phase::Listening | Phase::Armed => 0.55,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ember {
    /// How awake the fire is, 0 banked to 1.
    glow: Tween,
    /// The drift's clock; it only ever runs forward, and holds while the fire is banked.
    clock: f64,
    /// The voice drawing the fire, 0..1 (the phase's own level, eased).
    draught: f64,
}

impl Ember {
    pub(crate) fn banked() -> Ember {
        Ember {
            glow: Tween::at(0.0, WAKE_S, EASE_IN_OUT_SINE),
            clock: 0.0,
            draught: 0.0,
        }
    }

    /// Reduce Motion: banked at once.
    pub(crate) fn land(&mut self) {
        self.glow.land(0.0);
        self.draught = 0.0;
    }

    /// One frame: `live` wakes it, `level` (the voice the phase follows) draws it.
    pub(crate) fn step(&mut self, live: bool, phase: Phase, level: f64, dt: f64, at: f64) {
        self.glow.toward(if live { height(phase) } else { 0.0 }, at);
        self.draught = approach(self.draught, if live { level } else { 0.0 }, dt, 0.25);
        if !self.at_rest(at) {
            self.clock =
                (self.clock + dt * (rate(phase) + DRAUGHT_RATE * self.draught)).rem_euclid(LOOP);
        } else {
            self.draught = 0.0;
        }
    }

    /// Banked and done fading: nothing of it is drawn and nothing moves.
    pub(crate) fn at_rest(&self, at: f64) -> bool {
        self.glow.done(at) && self.glow.to == 0.0
    }

    /// `fire` and `fire_t` as the fragment reads them.
    pub(crate) fn params(&self, at: f64) -> [f64; 2] {
        let glow = if self.glow.done(at) {
            self.glow.to
        } else {
            self.glow.value(at)
        };
        [glow.clamp(0.0, 1.0), self.clock]
    }
}

#[cfg(test)]
#[path = "iris_ember_tests.rs"]
mod tests;

//! How often a backdrop needs its next frame. A host used to ask the display for a frame on every vsync while
//! [`Backdrop::resting`] said no, so the LED face's idle breath repainted at the display's full rate (119 to 120 frames
//! a second on a ProMotion panel) for a 4.8 s swell whose colours move about a code value a frame at most.
//!
//! [`Backdrop::cadence`] says what the motion needs: nothing ([`Refresh::Rest`]), every frame the display gives while
//! anything else moves (a growth, a crossfade, a slew, a level, the sweep), or one frame every [`Refresh::Every`]
//! seconds while only the settled idle breath moves. That pace is read from the breath's curve: the breath's fastest
//! colour change (any channel, 8-bit code values a second, [`Backdrop::breath_rate`]) over [`BREATH_STEP`], so no
//! breathing cell's colour moves more than one code value between two frames in the flat look. An 8-bit display
//! shows nothing finer than a code value, so the paced breath shows the pictures the display-rate one shows, each at
//! most one frame's interval late. The looks that threshold the level (dither, ASCII) flip a cell's dots or glyph at
//! the same levels, a frame late at most.
//!
//! Library-shaped: the cadence is a value; the host owns the timer.

use super::form::{BREATH_MID, BREATH_SWING, COLOR_MS, MODE_MS};
use super::{Backdrop, Form, MotionPreference, Rhythm};

/// How often a backdrop wants its next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refresh {
    /// Nothing moves: no frame until the input changes.
    Rest,
    /// Something moves at more than the breath's pace: every frame the display gives.
    EveryFrame,
    /// Only the settled idle breath moves: one frame every `seconds` shows the same breath.
    Every { seconds: f32 },
}

impl Refresh {
    /// Whether any frame is wanted.
    #[must_use]
    pub fn moving(self) -> bool {
        self != Refresh::Rest
    }
}

/// The most an 8-bit colour channel of a breathing cell moves between two paced frames: one code value, the finest
/// step an 8-bit display shows.
pub const BREATH_STEP: f32 = 1.0;
/// The paced breath's frames a second are held between these. The default breath's curve needs 11 (9.6 code values a
/// second at its steepest; the table is `pace_tests`' budget test); the floor of 15 keeps a frame's timer and vsync
/// wait (up to a vsync past the interval) clear of a live verdict's 10 frames a second, at 0.6 code values a frame.
/// Over the ceiling pacing saves little on a 60 Hz panel.
pub const BREATH_FPS_MIN: f32 = 15.0;
pub const BREATH_FPS_MAX: f32 = 60.0;
/// The curve is read at this many intensities across the breath's range.
const SAMPLES: usize = 64;

impl Backdrop {
    /// Whether the picture follows the clock now (a breath, the sweep): it then moves whatever one step did.
    pub(super) fn clock_driven(&self) -> bool {
        if self.motion == MotionPreference::Reduced || !self.active || self.presence <= 0.0 {
            return false;
        }
        match self.tune.form {
            Form::States => {
                let clocked =
                    |m: Rhythm| matches!(m, Rhythm::Breath | Rhythm::Sweep | Rhythm::Outward);
                clocked(self.mode) || (self.since * 1000.0 < MODE_MS && clocked(self.from_mode))
            }
            // The centre breath (radial, arms) and the base breath (columns) run whenever the backdrop is active.
            Form::Radial | Form::Arms | Form::Columns | Form::Mirrored => true,
        }
    }

    /// Whether only the idle breath moves: the per-state form settled into it (the crossfades done, every cell on its
    /// target, the growth still).
    fn breath_only(&self) -> bool {
        self.tune.form == Form::States
            && self.mode == Rhythm::Breath
            && self.motion == MotionPreference::Full
            && self.settled
            && self.since * 1000.0 >= MODE_MS.max(COLOR_MS)
    }

    /// How often the backdrop wants its next frame, after the last [`Backdrop::step`].
    #[must_use]
    pub fn cadence(&self) -> Refresh {
        if self.resting() {
            Refresh::Rest
        } else if self.breath_only() {
            Refresh::Every {
                seconds: 1.0 / self.breath_fps(),
            }
        } else {
            Refresh::EveryFrame
        }
    }

    /// The idle breath's fastest colour change: 8-bit code values a second, the steepest channel of the breath's
    /// palette across the breath's intensities times the breath's fastest swing.
    #[must_use]
    pub fn breath_rate(&self) -> f32 {
        let tint = &self.tints[Rhythm::Breath.index()];
        let lo = BREATH_MID - BREATH_SWING;
        let hi = (BREATH_MID + BREATH_SWING).min(Rhythm::Breath.peak());
        let span = (hi - lo) / SAMPLES as f32;
        let code = |g: f32| {
            let c = tint.at(g);
            [c.r, c.g, c.b].map(|v| v.clamp(0.0, 1.0) * 255.0)
        };
        let mut steepest = 0.0f32;
        let mut before = code(lo);
        for i in 1..=SAMPLES {
            let now = code(lo + span * i as f32);
            for (a, b) in now.iter().zip(&before) {
                steepest = steepest.max((a - b).abs() / span);
            }
            before = now;
        }
        let swing_per_s = BREATH_SWING * std::f32::consts::TAU / self.tune.breath_s.max(1e-3);
        steepest * swing_per_s
    }

    /// The paced breath's frames a second: [`Backdrop::breath_rate`] over [`BREATH_STEP`] with a tenth to spare (the
    /// curve is sampled), rounded up, held to [`BREATH_FPS_MIN`]..[`BREATH_FPS_MAX`].
    #[must_use]
    pub fn breath_fps(&self) -> f32 {
        (self.breath_rate() * 1.1 / BREATH_STEP)
            .ceil()
            .clamp(BREATH_FPS_MIN, BREATH_FPS_MAX)
    }
}

#[cfg(test)]
#[path = "pace_tests.rs"]
mod tests;

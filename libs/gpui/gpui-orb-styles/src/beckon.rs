//! The beckon: the face raises a hand.
//!
//! A host that has something for the person (a line announced, a notice) asks the face to beckon: the face, resting at
//! idle with the mic on, wakes into its attentive pose and nods twice, then settles back on its own. It is a cue and
//! nothing else: the face is not listening and not speaking, so it never follows a level, and it ends by itself in
//! under two seconds. The library knows nothing of why a host asks: a host bumps [`crate::FaceInputs::beckon`] (a
//! count, so a second ask while the face rests is a second cue) and the face does the rest.
//!
//! What it is made of, so every style and the classic disc and the Iris answer it with what they already draw: the
//! attentive pose is the face's [`crate::Phase::Armed`] (the classic disc's brighter pose; a style that declares `armed`
//! glows, the rest read as listening), and the two nods are two pulses of the input level that rise past the onset
//! follower, so a style that declares `kick` strikes on each. The pulses are at least [`NOD_GAP`] seconds apart, so
//! nothing blinks faster than three a second (WCAG 2.3.1).
//!
//! **Reduce Motion** keeps the cue and drops the motion: the face holds the attentive pose for [`STILL_HOLD`] seconds
//! with no pulse, then returns, so a person who asked for stillness still sees that Fox has something for them.
//! **The mic off** is asleep behind the shutter: no cue. **Any other phase** (listening, thinking, speaking) already
//! says Fox is busy with the person, so the cue yields to it and is dropped.

use crate::face::Phase;

/// The two nods' length, seconds: each is a raised cosine of this width.
pub const NOD: f64 = 0.5;
/// The start of the second nod, seconds after the first's: at least a third of a second (three a second at most).
pub const NOD_GAP: f64 = 0.65;
/// The second nod's height against the first's.
pub const SECOND_NOD: f64 = 0.7;
/// The input level a full nod reaches.
pub const NOD_LEVEL: f64 = 0.9;
/// How long the attentive pose holds with motion, seconds from the ask: past the second nod, so the face settles
/// instead of cutting off.
pub const HOLD: f64 = NOD_GAP + NOD + 0.25;
/// How long it holds under Reduce Motion.
pub const STILL_HOLD: f64 = 1.8;
/// The longest a cue runs, seconds.
pub const MAX: f64 = STILL_HOLD;

/// One frame of a cue in progress: the face is drawn attentive, with this input level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cue {
    pub level: f64,
}

/// A raised-cosine bump of width [`NOD`] starting at `from`, 0 outside it.
fn bump(age: f64, from: f64) -> f64 {
    let x = (age - from) / NOD;
    if (0.0..1.0).contains(&x) {
        0.5 - 0.5 * (std::f64::consts::TAU * x).cos()
    } else {
        0.0
    }
}

/// The cue's input level `age` seconds after the ask, and whether the cue still holds the face. Under `still` the
/// level is always 0.
pub fn at(age: f64, still: bool) -> Option<Cue> {
    if !age.is_finite() || age < 0.0 {
        return None;
    }
    if still {
        return (age < STILL_HOLD).then_some(Cue { level: 0.0 });
    }
    if age >= HOLD {
        return None;
    }
    let level = NOD_LEVEL * bump(age, 0.0).max(SECOND_NOD * bump(age, NOD_GAP));
    Some(Cue { level })
}

/// The cue's state in a face: the count it last saw and when the cue it plays began.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Beckon {
    seen: u64,
    since: Option<f64>,
}

impl Beckon {
    /// A face that starts on `seen`: a count the host already had is not a new ask.
    pub fn new(seen: u64) -> Beckon {
        Beckon { seen, since: None }
    }

    /// The cue at `now` for the host's `count`, `phase`, mic switch and Reduce Motion; `None` when there is none to
    /// draw (and the face is drawn as the host asked).
    pub fn step(
        &mut self,
        count: u64,
        phase: Phase,
        audio_enabled: bool,
        still: bool,
        now: f64,
    ) -> Option<Cue> {
        if count != self.seen {
            self.seen = count;
            // asleep or busy: the ask is dropped, not kept for later
            self.since = (audio_enabled && phase == Phase::Idle).then_some(now);
        }
        let since = self.since?;
        if !audio_enabled || phase != Phase::Idle {
            self.since = None;
            return None;
        }
        let cue = at(now - since, still);
        if cue.is_none() {
            self.since = None;
        }
        cue
    }

    /// Whether a cue is in progress (the face is not at rest).
    pub fn active(&self) -> bool {
        self.since.is_some()
    }
}

#[cfg(test)]
#[path = "beckon_tests.rs"]
mod tests;

//! The delight beat: the face chuckles back.
//!
//! A host whose person just laughed asks the face for a delight beat: the face, resting or listening with the mic on,
//! warms its colours and gives three quick bounces that fall away, a little "ha-ha-ha", then settles back on its own.
//! It is a beat and nothing else: it never follows a level and ends by itself in under a second and a half. The
//! library knows nothing of why a host asks: a host bumps [`crate::FaceInputs::delight`] (a count, so a second ask is a
//! second beat) and the face does the rest.
//!
//! What it is made of, so every style and the classic disc and the Iris answer it with what they already draw: the
//! face is drawn speaking (the registry's speaking state, the classic disc's speaking pose) with three pulses of the
//! voice level, so a style that reads the output signal bounces on each; and the host's tint pair is warmed toward
//! [`WARM`] on a rise-and-fall envelope (the classic disc and a Iris that follows the tint draw it; the registry's
//! styles wear their own palettes and show the bounces). The pulses are [`GAP`] seconds apart, so nothing blinks
//! faster than three a second (WCAG 2.3.1).
//!
//! **Reduce Motion** keeps the beat and drops the motion: the face holds the warm pair, attentive and still, for
//! [`STILL_HOLD`] seconds with no pulse. **The mic off** is asleep behind the shutter: no beat. **Thinking or
//! speaking** already says Fox is busy, so the beat yields and is dropped. A beat that starts at idle or listening
//! keeps playing if the host's phase moves between those two.

use crate::face::Phase;

/// Each bounce's length, seconds: a raised cosine of this width.
pub const BOUNCE: f64 = 0.3;
/// The start of each bounce after the one before, seconds: at least a third of a second (three a second at most).
pub const GAP: f64 = 0.36;
/// The three bounces' heights against the first's: a laugh that falls away.
pub const HEIGHTS: [f64; 3] = [1.0, 0.72, 0.48];
/// The voice level a full bounce reaches.
pub const BOUNCE_LEVEL: f64 = 0.85;
/// How long the beat holds with motion, seconds from the ask: past the last bounce, so the face settles.
pub const HOLD: f64 = 2.0 * GAP + BOUNCE + 0.2;
/// How long it holds under Reduce Motion.
pub const STILL_HOLD: f64 = 1.6;
/// The longest a beat runs, seconds.
pub const MAX: f64 = STILL_HOLD;
/// The warm colour the tint pair leans toward (a fox orange, sRGB).
pub const WARM: [u8; 3] = [0xff, 0x9a, 0x4d];
/// How far the tint pair leans toward [`WARM`] at the beat's peak.
pub const WARMTH: f64 = 0.5;

/// One frame of a beat in progress: the face is drawn speaking (attentive under Reduce Motion) with this voice level,
/// its tint pair leaning `warmth` of the way toward [`WARM`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    pub level: f64,
    pub warmth: f64,
    pub still: bool,
}

impl Beat {
    /// The phase the face is drawn in for this beat.
    pub fn phase(&self) -> Phase {
        if self.still {
            Phase::Armed
        } else {
            Phase::Speaking
        }
    }

    /// The host's `[tint, deep]` pair leaned toward [`WARM`] by the beat's warmth.
    pub fn colors(&self, colors: [[u8; 3]; 2]) -> [[u8; 3]; 2] {
        let w = self.warmth.clamp(0.0, 1.0);
        colors.map(|c| {
            std::array::from_fn(|i| {
                let (from, to) = (f64::from(c[i]), f64::from(WARM[i]));
                (from + (to - from) * w).round().clamp(0.0, 255.0) as u8
            })
        })
    }
}

/// A raised-cosine bump of width [`BOUNCE`] starting at `from`, 0 outside it.
fn bump(age: f64, from: f64) -> f64 {
    let x = (age - from) / BOUNCE;
    if (0.0..1.0).contains(&x) {
        0.5 - 0.5 * (std::f64::consts::TAU * x).cos()
    } else {
        0.0
    }
}

/// The beat `age` seconds after the ask, and whether it still holds the face. Under `still` the level is always 0 and
/// the warmth is held.
pub fn at(age: f64, still: bool) -> Option<Beat> {
    if !age.is_finite() || age < 0.0 {
        return None;
    }
    if still {
        return (age < STILL_HOLD).then_some(Beat {
            level: 0.0,
            warmth: WARMTH,
            still: true,
        });
    }
    if age >= HOLD {
        return None;
    }
    let level = HEIGHTS
        .iter()
        .enumerate()
        .map(|(k, h)| h * bump(age, k as f64 * GAP))
        .fold(0.0, f64::max);
    // Warmth rises over the first bounce and eases off by the end of the hold.
    let warmth = WARMTH * (age / (BOUNCE * 0.5)).min(1.0) * (1.0 - (age / HOLD).powi(2));
    Some(Beat {
        level: BOUNCE_LEVEL * level,
        warmth,
        still: false,
    })
}

/// Whether a beat may start, or keep playing, in `phase`.
fn open(phase: Phase) -> bool {
    matches!(phase, Phase::Idle | Phase::Listening)
}

/// The beat's state in a face: the count it last saw and when the beat it plays began.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Delight {
    seen: u64,
    since: Option<f64>,
}

impl Delight {
    /// A face that starts on `seen`: a count the host already had is not a new ask.
    pub fn new(seen: u64) -> Delight {
        Delight { seen, since: None }
    }

    /// The beat at `now` for the host's `count`, `phase`, mic switch and Reduce Motion; `None` when there is none to
    /// draw (and the face is drawn as the host asked).
    pub fn step(
        &mut self,
        count: u64,
        phase: Phase,
        audio_enabled: bool,
        still: bool,
        now: f64,
    ) -> Option<Beat> {
        if count != self.seen {
            self.seen = count;
            // asleep or busy: the ask is dropped, not kept for later
            self.since = (audio_enabled && open(phase)).then_some(now);
        }
        let since = self.since?;
        if !audio_enabled || !open(phase) {
            self.since = None;
            return None;
        }
        let beat = at(now - since, still);
        if beat.is_none() {
            self.since = None;
        }
        beat
    }

    /// The second the beat in progress began (a burst fires on it), if there is one.
    pub fn since(&self) -> Option<f64> {
        self.since
    }

    /// Whether a beat is in progress (the face is not at rest).
    pub fn active(&self) -> bool {
        self.since.is_some()
    }
}

#[cfg(test)]
#[path = "delight_tests.rs"]
mod tests;

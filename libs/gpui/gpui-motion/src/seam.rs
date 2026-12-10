//! The loop seam gate: whether a loop (an orb's breath, a Vulpi clip, a showcase reel) plays round without a jump where
//! its end meets its start. A player loops a clip, so seamless is a property of its timeline: in [`Strictness::Strict`]
//! every track's value at t = 0 must be its value at t = end; in [`Strictness::Wrapped`] a wrap fade (an opacity track
//! over the whole loop) must be dark at both ends, which masks everything else. Either way the loop's length must be a
//! whole number of frames, or the player shows a part frame at the seam.
//!
//! After takumi-motion's checkLoopSeam and fadeWrap (src/loop.ts; MIT, Copyright (c) 2026 elcoosp; the notice is in
//! `LICENSE-takumi-motion` beside this crate), re-derived over this crate's [`Keyframes`]: a [`Timeline`] is named
//! tracks over one period, and [`check`] answers a [`SeamReport`] with a diff per track that does not meet and a note
//! phrased as the fix. Pure: nothing here draws or asks for a frame.

use crate::easing::Easing;
use crate::timeline::{Keyframes, Stop};

/// How a loop's seam is judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strictness {
    /// Every track meets itself across the seam.
    Strict,
    /// A wrap fade hides the seam: it must be dark at both ends.
    Wrapped,
}

/// One track that does not meet itself across the seam.
#[derive(Clone, Debug, PartialEq)]
pub struct SeamDiff {
    pub track: String,
    pub at_start: f64,
    pub at_end: f64,
    /// `at_end - at_start` (strict), or the brighter end of the wrap (wrapped).
    pub delta: f64,
}

/// What [`check`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct SeamReport {
    pub seamless: bool,
    pub mode: Strictness,
    pub diffs: Vec<SeamDiff>,
    /// Each problem in words, phrased as its fix.
    pub notes: Vec<String>,
}

/// A loop: named tracks over one period (seconds), and the wrap track's name when a wrap fade masks the seam.
#[derive(Clone, Debug, PartialEq)]
pub struct Timeline {
    period: f64,
    tracks: Vec<(String, Keyframes)>,
    wrap: Option<String>,
}

impl Timeline {
    /// A loop `period` seconds long, with no tracks yet.
    pub fn new(period: f64) -> Timeline {
        Timeline {
            period: period.max(0.0),
            tracks: Vec::new(),
            wrap: None,
        }
    }

    /// Adds a track (`target/property`, say) read from the loop's start.
    pub fn track(mut self, name: impl Into<String>, keyframes: Keyframes) -> Timeline {
        self.tracks.push((name.into(), keyframes));
        self
    }

    /// Wraps the loop in a fade: `name` is an opacity over the whole period that rises from 0 over `in_secs` and falls
    /// back to 0 over the last `out_secs`, so the seam sits in the dark. A fade of 0 s is a cut, and the check says so.
    pub fn wrapped(mut self, name: impl Into<String>, in_secs: f64, out_secs: f64) -> Timeline {
        let name = name.into();
        let p = self.period.max(f64::MIN_POSITIVE);
        let rise = (in_secs.max(0.0) / p).min(1.0);
        let fall = 1.0 - (out_secs.max(0.0) / p).min(1.0);
        let wrap = Keyframes::new(
            [
                Stop::eased(0.0, if rise > 0.0 { 0.0 } else { 1.0 }, Easing::EaseOut),
                Stop::new(rise, 1.0),
                Stop::eased(fall, 1.0, Easing::EaseIn),
                Stop::new(1.0, if fall < 1.0 { 0.0 } else { 1.0 }),
            ],
            self.period,
        );
        self.tracks.push((name.clone(), wrap));
        self.wrap = Some(name);
        self
    }

    pub fn period(&self) -> f64 {
        self.period
    }
}

/// Strict tracks may differ across the seam by this much (a millionth); the wrap must be darker than this at both ends.
const STRICT_TOLERANCE: f64 = 1e-6;
const WRAP_TOLERANCE: f64 = 0.02;

/// Whether `timeline` loops without a jump when played at `fps`.
pub fn check(timeline: &Timeline, fps: f64) -> SeamReport {
    let mut diffs = Vec::new();
    let mut notes = Vec::new();
    let period = timeline.period;
    let frames = period * fps;
    if !(frames.is_finite() && frames >= 1.0 && (frames - frames.round()).abs() <= 1e-6) {
        notes.push(format!(
            "The loop is {period} s, {frames:.2} frames at {fps} fps: make it a whole number of frames so the player shows no part frame at the seam."
        ));
    }
    let mode = if timeline.wrap.is_some() {
        Strictness::Wrapped
    } else {
        Strictness::Strict
    };
    match &timeline.wrap {
        Some(name) => {
            let found = timeline.tracks.iter().find(|(n, _)| n == name);
            match found {
                Some((_, wrap)) => {
                    let (a, b) = (wrap.value(0.0), wrap.value(period));
                    if a > WRAP_TOLERANCE || b > WRAP_TOLERANCE {
                        diffs.push(SeamDiff {
                            track: name.clone(),
                            at_start: a,
                            at_end: b,
                            delta: a.max(b),
                        });
                        notes.push(format!(
                            "The wrap fade must be dark at both ends (it is {a:.3} at the start and {b:.3} at the end): give it a fade in and a fade out longer than 0 s."
                        ));
                    }
                }
                None => notes.push(format!(
                    "The wrap track {name} is missing: add it, or check the loop strictly."
                )),
            }
        }
        None => {
            for (name, track) in &timeline.tracks {
                let (a, b) = (track.value(0.0), track.value(period));
                if (a - b).abs() > STRICT_TOLERANCE {
                    diffs.push(SeamDiff {
                        track: name.clone(),
                        at_start: a,
                        at_end: b,
                        delta: b - a,
                    });
                }
            }
            if !diffs.is_empty() {
                notes.push(
                    "Every track must end where it began: give a repeating track a period that divides the loop, or wrap an entrance in a fade (Timeline::wrapped)."
                        .to_string(),
                );
            }
        }
    }
    SeamReport {
        seamless: diffs.is_empty() && notes.is_empty(),
        mode,
        diffs,
        notes,
    }
}

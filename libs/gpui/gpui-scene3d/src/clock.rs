//! A clip on the played-audio clock (the idea of gpui-rustel's stage, re-derived: no code of it is here). A reply's
//! clips are sampled at the time the voice has actually played, not advanced by each frame's `dt`, so a paused reply
//! holds the pose and a seek lands it exactly where the voice is.
//!
//! - [`clip_time`]: the one rule every loader's avatar applies to its playing clip, `Play::At` included.
//! - [`Hop`]: a hop anchored to an onset on the same clock (a syllable's attack, a beat): its lift depends only on the
//!   time since the onset, so it too freezes with the voice and replays the same.

use crate::avatar::Play;

/// The clip's time after a step of `dt` seconds from `t` under `play`, for a clip `duration` seconds long: a clip
/// played once stops on its end, a looped one wraps, a held one stays, and `Play::At` is sampled at its own seconds
/// (wrapped by the clip's length, a negative time held at its start; `dt` does nothing to it).
pub fn clip_time(play: Play, t: f32, dt: f32, duration: f32) -> f32 {
    let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
    let duration = if duration.is_finite() {
        duration.max(0.0)
    } else {
        0.0
    };
    match play {
        Play::Hold => t,
        Play::Once => (t + dt).min(duration),
        Play::Loop if duration > 0.0 => (t + dt) % duration,
        Play::Loop => 0.0,
        // before the voice has started (a negative time) the clip is at its start; past its end it wraps
        Play::At { seconds } if seconds.is_finite() && duration > 0.0 => {
            seconds.max(0.0) % duration
        }
        Play::At { .. } => 0.0,
    }
}

/// A hop of `height` over `seconds`, anchored to an onset on the played-audio clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hop {
    pub height: f32,
    pub seconds: f32,
}

impl Hop {
    /// The lift at `now` for an onset at `onset` (both on the same clock): 0 before the onset and after the hop, a
    /// parabola between with its top, `height`, half way.
    pub fn lift(&self, onset: f32, now: f32) -> f32 {
        let u = (now - onset) / self.seconds;
        if !(self.seconds > 0.0 && u.is_finite() && (0.0..=1.0).contains(&u)) {
            return 0.0;
        }
        4.0 * self.height * u * (1.0 - u)
    }

    /// The lift at `now` from the latest of `onsets` (ascending) at or before it.
    pub fn lift_from(&self, onsets: &[f32], now: f32) -> f32 {
        let at = onsets.partition_point(|o| *o <= now);
        at.checked_sub(1).map_or(0.0, |i| self.lift(onsets[i], now))
    }
}

#[cfg(test)]
#[path = "clock_tests.rs"]
mod tests;

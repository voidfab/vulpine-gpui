//! Metronome: a status ring that turns 30 times a second on display frames and rests when none is drawn, after
//! cornercase-gpui's working ring (MIT OR Apache-2.0; the rule re-derived, no code ported).
//!
//! A ring that redraws on every display frame costs a 120 Hz window four times what the eye needs; one on a 30/s
//! wall-clock timer lands a frame off now and then, so it stutters. [`next_frame`] draws on the display frame nearest
//! each thirtieth of a second instead: it draws once the time since the last draw, plus half a display frame, reaches
//! the period, so a 120 Hz display draws every 4th frame and a 60 Hz one every 2nd. With no ring live it rests at once.
//!
//! [`Metronome`] keeps the times for a host: the host calls [`Metronome::drawing`] when it paints a ring and [`Metronome::tick`] on
//! each display frame it was given; `tick` answers [`FrameCall::Draw`] (repaint the ring now), [`FrameCall::Wait`] (ask the next
//! display frame, draw nothing) or [`FrameCall::Rest`] (ask nothing: no ring is live, or the last frame drew none, so the
//! ring is off screen). Library-shaped: times in, no toolkit.

use std::cell::Cell;
use std::time::{Duration, Instant};

/// A thirtieth of a second: the ring's period.
pub const PERIOD: Duration = Duration::from_nanos(33_333_333);

/// What to do on a display frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameCall {
    /// Ask the next display frame and draw nothing.
    Wait,
    /// Draw the ring now (and ask the next display frame).
    Draw,
    /// Ask nothing.
    Rest,
}

/// The rule: `since_drawn` since the ring last drew, `since_seen` since the display frame before this one (one display
/// frame), `period` between draws, `live` rings shown.
pub fn next_frame(
    since_drawn: Duration,
    since_seen: Duration,
    period: Duration,
    live: usize,
) -> FrameCall {
    if live == 0 {
        return FrameCall::Rest;
    }
    if since_drawn + since_seen / 2 >= period {
        FrameCall::Draw
    } else {
        FrameCall::Wait
    }
}

/// A ring's beat (see the module): its last draw, the last display frame, and whether a ring was painted since the last
/// draw was asked.
#[derive(Debug, Default)]
pub struct Metronome {
    period: Cell<Option<Duration>>,
    drawn: Cell<Option<Instant>>,
    seen: Cell<Option<Instant>>,
    drew: Cell<bool>,
}

impl Metronome {
    /// A beat at [`PERIOD`].
    pub fn new() -> Metronome {
        Metronome::default()
    }

    /// A beat at `period` between draws.
    pub fn every(period: Duration) -> Metronome {
        let beat = Metronome::default();
        beat.period.set(Some(period));
        beat
    }

    /// A ring was painted at `now`.
    pub fn drawing(&self, now: Instant) {
        self.drew.set(true);
        if self.drawn.get().is_none() {
            self.drawn.set(Some(now));
        }
    }

    /// A display frame at `now` with `live` rings shown: draw, wait or rest. It rests when no ring is live, or when the
    /// repaint the last [`FrameCall::Draw`] asked for drew no ring (the ring left the screen). The first frame after a rest
    /// waits a display frame to learn its length.
    pub fn tick(&self, now: Instant, live: usize) -> FrameCall {
        if live == 0 || !self.drew.get() {
            self.seen.set(None);
            self.drawn.set(None);
            return FrameCall::Rest;
        }
        let seen = self.seen.replace(Some(now));
        let (Some(seen), Some(drawn)) = (seen, self.drawn.get()) else {
            return FrameCall::Wait;
        };
        let period = self.period.get().unwrap_or(PERIOD);
        let next = next_frame(
            now.saturating_duration_since(drawn),
            now.saturating_duration_since(seen),
            period,
            live,
        );
        if next == FrameCall::Draw {
            self.drawn.set(Some(now));
            self.drew.set(false);
        }
        next
    }
}

#[cfg(test)]
#[path = "beat_tests.rs"]
mod tests;

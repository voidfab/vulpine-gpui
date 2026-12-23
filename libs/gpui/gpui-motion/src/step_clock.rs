//! Two clocks for a host that draws motion and also tells ages: [`StepClock`], motion's time, which moves on by the
//! wall time between two reads with each step cut to a cap, and [`Clocks`], that step clock beside an age clock on
//! the wall.
//!
//! Motion must not jump: after a stall (a hidden window, a slow frame, a page left idle) a fade, a pass or a grow-in
//! that read the wall clock would land at its end in one frame. On a step clock the stall costs one capped step and
//! the motion carries on from where it stood. Ages must not lie: a state ten minutes old reads ten minutes old however
//! long the window drew nothing, so an age is read off the wall. [`Clocks`] keeps both, and pins both at one moment
//! when a gate or a film holds them ([`Clocks::hold`]).
//!
//! The step clock moved here from vulpine-gpui-charts' `chart::settle`, so the kit's fades and the charts read
//! one type; the charts re-export it. Library-shaped: times in, no toolkit.

use std::time::{Duration, Instant};

/// The longest step a [`StepClock`] takes by default: a stall costs one 50 ms step of motion (liveline's
/// MAX_DELTA_MS). It sits above a 30 fps frame (33.3 ms), so at 30 and at 120 fps the same moment of motion is reached.
pub const STEP_CAP: Duration = Duration::from_millis(50);

/// Motion's time, which moves on by the time between two reads with each step cut to a cap ([`STEP_CAP`] by default),
/// so a stall costs one capped step of motion instead of jumping it to its end. A gate or a film pins it
/// ([`StepClock::pin`]) at the moment it names, or steps it by a frame ([`StepClock::advance`]); a window ticks it on
/// the wall clock ([`StepClock::tick`]). Below about 20 fps motion runs slower than the wall instead of skipping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepClock {
    at: Duration,
    last: Option<Instant>,
    cap: Duration,
}

impl Default for StepClock {
    fn default() -> StepClock {
        StepClock::new()
    }
}

impl StepClock {
    /// At time zero, the next tick taking no step, each step cut to [`STEP_CAP`].
    pub const fn new() -> StepClock {
        StepClock::capped(STEP_CAP)
    }

    /// Each step cut to `cap`.
    pub const fn capped(cap: Duration) -> StepClock {
        StepClock {
            at: Duration::ZERO,
            last: None,
            cap,
        }
    }

    /// The time now: what every motion on this clock reads.
    pub fn now(&self) -> Duration {
        self.at
    }

    /// The longest step.
    pub fn cap(&self) -> Duration {
        self.cap
    }

    /// Moves on by the wall time since the last tick, cut to the cap (the first tick, and the first after a pin, take
    /// no step); answers the step taken.
    pub fn tick(&mut self, now: Instant) -> Duration {
        let dt = self
            .last
            .map_or(Duration::ZERO, |at| now.saturating_duration_since(at));
        self.last = Some(now);
        self.advance(dt)
    }

    /// Moves on by `dt` cut to the cap (a gate's frame; a longer `dt` is a stall); answers the step taken.
    pub fn advance(&mut self, dt: Duration) -> Duration {
        let step = dt.min(self.cap);
        self.at += step;
        step
    }

    /// Pins the time at `at` (a gate or a film drawing the moment it names): no cap, and the next
    /// [`StepClock::tick`] takes no step.
    pub fn pin(&mut self, at: Duration) {
        self.at = at;
        self.last = None;
    }
}

/// A motion clock and an age clock, read at wall moments (see the module). Seconds, from the first read.
#[derive(Clone, Copy, Debug)]
pub struct Clocks {
    motion: StepClock,
    epoch: Option<Instant>,
    held: Option<f64>,
}

impl Clocks {
    /// Both at zero; the first read starts them (const, so a process can keep one in a static).
    pub const fn new() -> Clocks {
        Clocks {
            motion: StepClock::new(),
            epoch: None,
            held: None,
        }
    }

    /// Motion's time at the wall moment `now`, seconds: each read moves it on by the wall time since the read before,
    /// cut to [`STEP_CAP`]. Held: the held moment.
    pub fn motion_at(&mut self, now: Instant) -> f64 {
        if let Some(held) = self.held {
            return held;
        }
        self.epoch.get_or_insert(now);
        self.motion.tick(now);
        self.motion.now().as_secs_f64()
    }

    /// The age clock at the wall moment `now`, seconds since the first read, however long nothing was drawn. Held: the
    /// held moment.
    pub fn age_at(&mut self, now: Instant) -> f64 {
        if let Some(held) = self.held {
            return held;
        }
        let epoch = *self.epoch.get_or_insert(now);
        now.saturating_duration_since(epoch).as_secs_f64()
    }

    /// Holds both clocks at `secs` (a gate or a film drawing the moment it names); `None` lets them run again. Motion
    /// runs on from where it stood before the hold (the held time does not count), so a fade resumes, not jumps.
    pub fn hold(&mut self, secs: Option<f64>) {
        self.held = secs;
        if secs.is_none() {
            let at = self.motion.now();
            self.motion.pin(at);
        }
    }

    /// The held moment, if a gate or a film holds the clocks.
    pub fn held(&self) -> Option<f64> {
        self.held
    }
}

impl Default for Clocks {
    fn default() -> Clocks {
        Clocks::new()
    }
}

#[cfg(test)]
#[path = "step_clock_tests.rs"]
mod tests;

//! A value with a rate: a puppeteer that decides at 2 to 5 Hz sends where a value is and how fast it moves, and the
//! renderer draws every frame in between from that one decision. The value is held inside its bounds and moves for at
//! most its horizon after the decision, so a decision that never comes again cannot run the value away, and
//! [`Rated::settles_at`] tells the host when to stop asking for frames.

use std::time::{Duration, Instant};

/// Admit a tick at most once per `interval` on average. Slightly late ticks
/// retain the original phase. After a missed frame, start a fresh period
/// instead of trying to repay a backlog. Pass zero for an uncapped clock.
pub fn frame_is_due(now: Instant, interval: Duration, deadline: &mut Option<Instant>) -> bool {
    if interval.is_zero() {
        *deadline = None;
        return true;
    }
    let due = deadline.unwrap_or(now);
    if now < due {
        return false;
    }
    let anchor = if now.duration_since(due) >= interval {
        now
    } else {
        due
    };
    *deadline = anchor.checked_add(interval);
    true
}

/// `value` at time `at` (seconds, the caller's clock), moving `rate` a second, inside `lo..=hi`, for at most
/// `horizon` seconds after `at`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rated {
    value: f64,
    rate: f64,
    at: f64,
    lo: f64,
    hi: f64,
    horizon: f64,
}

impl Rated {
    /// No bounds and no horizon until [`Rated::bounded`] and [`Rated::horizon`] set them; a rate that is not a
    /// finite number is no rate (the value is held).
    pub fn new(value: f64, rate: f64, at: f64) -> Self {
        Self {
            value,
            rate: if rate.is_finite() { rate } else { 0.0 },
            at,
            lo: f64::NEG_INFINITY,
            hi: f64::INFINITY,
            horizon: f64::INFINITY,
        }
    }

    /// The value never leaves `lo..=hi` (a value sent outside is brought in at once).
    pub fn bounded(mut self, lo: f64, hi: f64) -> Self {
        self.lo = lo.min(hi);
        self.hi = hi.max(lo);
        self
    }

    /// The value moves for at most `seconds` after its decision, then holds where it reached.
    pub fn horizon(mut self, seconds: f64) -> Self {
        self.horizon = seconds.max(0.0);
        self
    }

    /// The value at `t`: `value + rate × (t − at)`, the elapsed time inside `0..=horizon`, the value inside its
    /// bounds. Before `at` (a skewed clock) it is the decision's value.
    pub fn value(&self, t: f64) -> f64 {
        let elapsed = (t - self.at).clamp(0.0, self.horizon);
        let elapsed = if elapsed.is_finite() { elapsed } else { 0.0 };
        (self.value + self.rate * elapsed).clamp(self.lo, self.hi)
    }

    /// When the value stops changing: at its horizon, or earlier where it reaches a bound; at `at` with no rate.
    pub fn settles_at(&self) -> f64 {
        if self.rate == 0.0 {
            return self.at;
        }
        let start = self.value.clamp(self.lo, self.hi);
        let bound = if self.rate > 0.0 { self.hi } else { self.lo };
        let to_bound = (bound - start) / self.rate;
        self.at + to_bound.max(0.0).min(self.horizon)
    }

    /// Whether the value is still changing at `t` (the host asks for a frame while it is).
    pub fn moving(&self, t: f64) -> bool {
        t < self.settles_at()
    }
}

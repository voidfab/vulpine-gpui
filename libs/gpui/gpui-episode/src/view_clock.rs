//! The view's two clocks of frames: what the live stage's frames cost on the producer ([`DrawClock`]) and the frames a
//! second the corner counter shows ([`Counter`]).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use super::COUNTER_FADE_S;

/// How long the view's timer waits for `seconds`: 5 ms at least and an hour at most, whatever the number (none at all
/// waits 5 ms).
pub(super) fn timer_wait(seconds: f64) -> Duration {
    // `max` first: it takes the 5 ms over a NaN, which `clamp` would keep
    Duration::from_secs_f64(
        seconds
            .max(0.005)
            .clamp(0.005, crate::story::MAX_TAG_SECONDS),
    )
}

/// The live stage's frames, what each cost on the producer (the tags, the board's pointer and frame, the render and
/// the present's encoding), ns: the last [`DrawClock::KEEP`], oldest first.
#[derive(Debug, Default)]
pub struct DrawClock {
    rows: Mutex<VecDeque<u64>>,
    drawn: std::sync::atomic::AtomicU64,
}

impl DrawClock {
    /// How many frames are kept.
    pub const KEEP: usize = 2048;

    pub(super) fn push(&self, ns: u64) {
        self.drawn
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut rows) = self.rows.lock() {
            if rows.len() >= Self::KEEP {
                rows.pop_front();
            }
            rows.push_back(ns);
        }
    }

    /// Every frame drawn since the stage opened (kept or not).
    pub fn drawn(&self) -> u64 {
        self.drawn.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The kept frames' costs, ns, oldest first.
    pub fn rows(&self) -> Vec<u64> {
        self.rows
            .lock()
            .map(|r| r.iter().copied().collect())
            .unwrap_or_default()
    }
}

/// The frames a second the corner shows, from the stage's frame count sampled on the view's clock.
#[derive(Debug, Default)]
pub(super) struct Counter {
    samples: Vec<(f64, u64)>,
    /// When the frame count last changed, and the count then.
    changed: Option<(f64, u64)>,
    pub(super) zero_since: Option<f64>,
    pub(super) rate: f64,
}

impl Counter {
    pub(super) fn sample(&mut self, now: f64, frames: u64) {
        if !now.is_finite() {
            return;
        }
        if self.changed.is_none_or(|(_, count)| count != frames) {
            self.changed = Some((now, frames));
        }
        self.samples.push((now, frames));
        self.samples.retain(|(t, _)| now - t <= 1.0);
        let (t0, f0) = self.samples[0];
        self.rate = if now - t0 > 0.05 {
            frames.saturating_sub(f0) as f64 / (now - t0)
        } else {
            self.rate
        };
        // from the last change, not the oldest sample kept: a late timer may leave none between 0.95 s and 1 s old
        if self.changed.is_some_and(|(at, _)| now - at >= 0.95) {
            self.rate = 0.0;
            self.zero_since.get_or_insert(now);
        } else {
            self.zero_since = None;
        }
    }

    /// The counter's opacity: whole while frames are drawn, fading over [`COUNTER_FADE_S`] once at 0.
    pub(super) fn alpha(&self, now: f64) -> f64 {
        match self.zero_since {
            Some(t) => (1.0 - (now - t) / COUNTER_FADE_S).clamp(0.0, 1.0),
            None => 1.0,
        }
    }
}

/// Whether a tick of a live view paints: always, but for a settled screen's next settled tick with no news of an error.
#[derive(Debug, Default)]
pub(super) struct Settled {
    still: bool,
    said: Option<String>,
}

impl Settled {
    /// Takes a tick (`still`: nothing on screen moves or changed) and the error the view shows now.
    pub(super) fn paints(&mut self, still: bool, error: Option<&str>) -> bool {
        let news = self.said.as_deref() != error;
        if news {
            self.said = error.map(str::to_owned);
        }
        let paints = news || !(still && self.still);
        self.still = still;
        paints
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counter_reaches_zero_and_fades_on_a_timer_that_wakes_late() {
        // a quarter-second timer that is always a little late, over a stage that stopped drawing
        let mut counter = Counter::default();
        let mut now = 0.0;
        while now < 1.2 {
            counter.sample(now, 7);
            now += 0.262;
        }
        counter.sample(now, 7);
        assert_eq!(counter.rate, 0.0);
        let since = counter.zero_since.expect("0 frames a second is seen");
        assert_eq!(counter.alpha(since + COUNTER_FADE_S), 0.0);
        counter.sample(now + 0.262, 8);
        assert_eq!(counter.zero_since, None, "a frame brings it back");
    }

    #[test]
    fn the_timer_waits_a_time_whatever_the_number() {
        for (seconds, ms) in [
            (0.25, 250),
            (0.0, 5),
            (-1.0, 5),
            (f64::NAN, 5),
            (f64::INFINITY, 3_600_000),
            (1e20, 3_600_000),
        ] {
            assert_eq!(timer_wait(seconds), Duration::from_millis(ms), "{seconds}");
        }
    }

    #[test]
    fn the_counter_takes_a_time_that_is_no_number_and_a_count_that_falls() {
        let mut counter = Counter::default();
        counter.sample(f64::NAN, 3);
        counter.sample(0.0, 9);
        counter.sample(0.5, 4);
        assert!(counter.rate.is_finite() && counter.rate >= 0.0);
    }

    #[test]
    fn an_error_said_on_a_settled_screen_is_painted_once() {
        let mut settled = Settled::default();
        assert!(settled.paints(false, None));
        assert!(settled.paints(true, None), "the tick that settles");
        assert!(!settled.paints(true, None), "a settled poll paints nothing");
        assert!(settled.paints(true, Some("no such choice")), "a new error");
        assert!(
            !settled.paints(true, Some("no such choice")),
            "said already"
        );
        assert!(settled.paints(true, Some("another")), "another error");
        assert!(settled.paints(true, None), "and its going");
    }
}

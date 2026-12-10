//! The submission deadline: a watched scene's frame the GPU has not finished within its bound stops the view on its
//! last picture, and the view names itself.
//!
//! One device serves every view in a window and Apple's GPUs never preempt inside a draw (lithos-metal measured a
//! second queue waiting 1.2 s behind one long dispatch), so a frame that never finishes freezes every surface on the
//! device until the OS's GPU watchdog resets it. A host's loop guard bounds the loops a
//! model's shader can write; this is the backstop for what it cannot see (a finite shader far too heavy, a driver
//! fault). Two known shapes: ez-ffmpeg's wedge watchdog (`wgpu_frame_filter.rs:672-683`: work submitted,
//! no completion within the bound, give up) and Splash's `CommandWatchdog` (a deadline that progress resets).
//!
//! The producer records each frame it submits ([`Deadline::submitted`]) and hands wgpu's
//! `Queue::on_submitted_work_done` a callback that marks it done; at every turn, and on a timer while a frame is out,
//! it polls the device and asks [`Deadline::check`]. A frame that finishes resets the clock to the next one still out.
//! This is pure bookkeeping on a clock the caller passes in, so it is tested without a GPU.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What the frames in flight say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// No frame is out.
    Clear,
    /// A frame is out and still within its bound: look again at this time.
    Waiting(Instant),
    /// The oldest frame out has not finished after `waited` (at least the bound): the view stops.
    Missed { frame: u64, waited: Duration },
}

/// A watched view's frames in flight.
#[derive(Debug)]
pub(crate) struct Deadline {
    bound: Duration,
    /// The last frame number handed out (frames count from 1).
    last: u64,
    /// The newest frame the GPU reported finished (0: none yet). wgpu's callback writes it from its own thread.
    done: Arc<AtomicU64>,
    /// Frames submitted and not yet seen finished, oldest first, with when each was submitted.
    out: VecDeque<(u64, Instant)>,
}

impl Deadline {
    pub fn new(bound: Duration) -> Deadline {
        Deadline {
            bound,
            last: 0,
            done: Arc::new(AtomicU64::new(0)),
            out: VecDeque::new(),
        }
    }

    pub fn bound(&self) -> Duration {
        self.bound
    }

    /// A frame was submitted at `now`: its number, and the mark its completion callback sets
    /// ([`Deadline::finish`]).
    pub fn submitted(&mut self, now: Instant) -> (u64, Arc<AtomicU64>) {
        self.last += 1;
        self.out.push_back((self.last, now));
        (self.last, self.done.clone())
    }

    /// The completion callback's work: every frame up to `frame` has finished (the queue finishes in order).
    pub fn finish(done: &AtomicU64, frame: u64) {
        done.fetch_max(frame, Relaxed);
    }

    /// The frames out at `now` against the bound.
    pub fn check(&mut self, now: Instant) -> Verdict {
        let done = self.done.load(Relaxed);
        while self.out.front().is_some_and(|&(frame, _)| frame <= done) {
            self.out.pop_front();
        }
        match self.out.front() {
            None => Verdict::Clear,
            Some(&(frame, at)) => {
                let waited = now.saturating_duration_since(at);
                if waited >= self.bound {
                    Verdict::Missed { frame, waited }
                } else {
                    Verdict::Waiting(at + self.bound)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUND: Duration = Duration::from_secs(2);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn nothing_out_is_clear() {
        let mut d = Deadline::new(BOUND);
        assert_eq!(d.check(Instant::now()), Verdict::Clear);
    }

    #[test]
    fn a_frame_that_finishes_in_time_clears_its_clock() {
        let t0 = Instant::now();
        let mut d = Deadline::new(BOUND);
        let (frame, done) = d.submitted(t0);
        assert_eq!(frame, 1);
        assert_eq!(d.check(t0 + ms(16)), Verdict::Waiting(t0 + BOUND));
        // wgpu's callback, from its own thread
        Deadline::finish(&done, frame);
        assert_eq!(d.check(t0 + ms(17)), Verdict::Clear);
        // long after, nothing is out: still clear (a view at rest is never stopped)
        assert_eq!(d.check(t0 + ms(60_000)), Verdict::Clear);
    }

    #[test]
    fn a_frame_never_finished_misses_at_the_bound_and_names_itself() {
        let t0 = Instant::now();
        let mut d = Deadline::new(BOUND);
        let (first, done) = d.submitted(t0);
        Deadline::finish(&done, first);
        let (wedged, _) = d.submitted(t0 + ms(16));
        assert_eq!(
            d.check(t0 + ms(16) + BOUND - ms(1)),
            Verdict::Waiting(t0 + ms(16) + BOUND)
        );
        assert_eq!(
            d.check(t0 + ms(16) + BOUND),
            Verdict::Missed {
                frame: wedged,
                waited: BOUND
            }
        );
    }

    #[test]
    fn progress_resets_the_clock_to_the_next_frame_out() {
        // two frames in flight (the surface's latency); the first finishes late but in time, the second's own
        // submission time is its clock (Splash's progress reset)
        let t0 = Instant::now();
        let mut d = Deadline::new(BOUND);
        let (a, done) = d.submitted(t0);
        let (b, _) = d.submitted(t0 + ms(1_500));
        Deadline::finish(&done, a);
        assert_eq!(
            d.check(t0 + ms(2_100)),
            Verdict::Waiting(t0 + ms(1_500) + BOUND)
        );
        Deadline::finish(&done, b);
        assert_eq!(d.check(t0 + ms(9_000)), Verdict::Clear);
    }

    #[test]
    fn a_later_completion_covers_every_earlier_frame() {
        // on_submitted_work_done covers all work submitted before it: the newest mark clears the older frames
        let t0 = Instant::now();
        let mut d = Deadline::new(BOUND);
        let (_, done) = d.submitted(t0);
        let _ = d.submitted(t0 + ms(16));
        let (c, _) = d.submitted(t0 + ms(32));
        Deadline::finish(&done, c);
        // a callback that runs late (an older frame's) never moves the mark back
        Deadline::finish(&done, 1);
        assert_eq!(d.check(t0 + ms(10_000)), Verdict::Clear);
    }
}

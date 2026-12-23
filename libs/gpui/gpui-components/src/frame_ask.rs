//! The frames a part asks for, counted on a clock a test drives, and the time
//! a pure call takes, so each part's cost is a measured number rather than a claim. Every animated part in this kit
//! answers one question, "how long until you need your next frame?" (`None` when at rest); [`frames_over`] walks a
//! span of time asking it and counts the frames, the way a window's run loop would. [`time_per_call`] is the median
//! of a few timed batches of a pure call.
//!
//! Shared by the reveal planner's shimmer, the skeleton's pulse and crossfade, the web panel's level of detail and
//! any host part with a `next_frame` of its own. Std only.

use std::time::{Duration, Instant};

/// The shortest gap between two frames the walk allows (a 120 Hz display's), ms: a part that asks for "now" gets the
/// next refresh, never a second frame in the same one.
pub const MIN_GAP_MS: f64 = 1000.0 / 120.0;

/// The frames asked between `from_ms` and `to_ms` (exclusive): `next(now)` says how many ms until the next frame is
/// wanted, or `None` at rest, which ends the walk (a part at rest asks nothing until something outside it changes).
pub fn frames_over(from_ms: f64, to_ms: f64, mut next: impl FnMut(f64) -> Option<f64>) -> u32 {
    let mut now = from_ms;
    let mut frames = 0;
    while let Some(wait) = next(now) {
        now += wait.max(MIN_GAP_MS);
        if now >= to_ms {
            break;
        }
        frames += 1;
    }
    frames
}

/// The median time of one call of `f`, over five batches of `iters` calls (after one warm batch).
pub fn time_per_call(iters: u32, mut f: impl FnMut()) -> Duration {
    let iters = iters.max(1);
    for _ in 0..iters {
        f();
    }
    let mut batches: Vec<Duration> = (0..5)
        .map(|_| {
            let started = Instant::now();
            for _ in 0..iters {
                f();
            }
            started.elapsed() / iters
        })
        .collect();
    batches.sort();
    batches[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_at_rest_asks_no_frame() {
        assert_eq!(frames_over(0.0, 1000.0, |_| None), 0);
    }

    #[test]
    fn a_ten_hertz_part_asks_ten_frames_a_second() {
        // The first frame lands at 100 ms; the walk ends at 1 s (exclusive): 9 inside, the tenth is the boundary.
        assert_eq!(frames_over(0.0, 1000.0, |now| Some(100.0 - now % 100.0)), 9);
        assert_eq!(
            frames_over(0.0, 1000.1, |now| Some(100.0 - now % 100.0)),
            10
        );
    }

    #[test]
    fn a_part_that_asks_for_now_gets_the_next_refresh_only() {
        let frames = frames_over(0.0, 1000.0, |_| Some(0.0));
        assert!((119..=120).contains(&frames), "120 Hz at most: {frames}");
    }

    #[test]
    fn a_part_that_settles_stops_asking() {
        let frames = frames_over(0.0, 10_000.0, |now| (now < 500.0).then_some(16.0));
        assert!((30..=32).contains(&frames), "{frames}");
    }

    #[test]
    fn a_timed_call_is_measured() {
        let mut n = 0u64;
        let t = time_per_call(100, || n = n.wrapping_add(1));
        assert!(t < Duration::from_millis(1));
        assert!(n >= 600);
    }
}

//! Stick to the bottom: a scrolling list follows its tail on a spring, and asks for no frame once the spring rests. One
//! follow for every native list: the conversation window's log and the Admin's event timeline each carried a copy
//! of it once.
//!
//! The host calls [`Follow::content_moved`] after a layout that moved the bottom, [`Follow::tick`] in each frame it
//! asked for, and [`Follow::user_scrolled`] when the reader scrolls; it asks its toolkit for a frame only while
//! [`Follow::wants_frame`] (or [`Follow::next_wake`] is [`Wake::Frame`]). A reader who scrolls up stops the follow
//! until they come back to the bottom or turn it on again ([`Follow::set_following`]: "Latest ↓", "Follow tail").
//!
//! Offsets are GPUI's: 0 at the top, more negative further down; the bottom is `-(content - viewport)`
//! ([`bottom`]).

use crate::spring::SpringConfig;
use crate::stepper::{Stepper, Wake};

const KEY: &str = "follow.scroll";

/// How close to the bottom still counts as at the bottom (points).
pub const AT_BOTTOM: f64 = 4.0;

/// How a follow moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FollowConfig {
    /// The spring to the tail. Critically damped in both windows, so it never passes the last line.
    pub spring: SpringConfig,
    /// A tail further than this from the view is jumped to, not sprung to (`None`: always spring). A flood moves the
    /// tail a screen or more per batch, and a spring only lags behind it (admin-popout measured it holding the window
    /// to about 24 frames a second).
    pub snap_beyond: Option<f64>,
}

impl FollowConfig {
    /// The conversation window's log: about a quarter second to settle, always sprung (a reply grows a line at a
    /// time).
    pub fn log() -> Self {
        FollowConfig {
            spring: SpringConfig::from_response(0.25, 1.0).with_rest(0.5, 5.0),
            snap_beyond: None,
        }
    }

    /// A high-rate list (the Admin's event timeline): about a fifth of a second to settle, and a tail more than 600
    /// points away is jumped to.
    pub fn feed() -> Self {
        FollowConfig {
            spring: SpringConfig::from_response(0.2, 1.0).with_rest(0.5, 5.0),
            snap_beyond: Some(600.0),
        }
    }
}

/// What a moved tail asks of the list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TailStep {
    /// Nothing: not following, or already there.
    Still,
    /// A spring runs: ask for a frame.
    Spring,
    /// Set the offset to this at once (a far tail, or reduce-motion).
    Jump(f64),
}

impl TailStep {
    /// Whether the host asks for a frame.
    pub fn wants_frame(self) -> bool {
        self == TailStep::Spring
    }
}

/// The bottom offset of a list `content` points tall in a `viewport` points tall.
pub fn bottom(content: f64, viewport: f64) -> f64 {
    -(content - viewport).max(0.0)
}

/// A follow-tail: one spring on a [`Stepper`], and whether the reader lets it follow.
#[derive(Debug)]
pub struct Follow {
    stepper: Stepper<&'static str>,
    following: bool,
    config: FollowConfig,
}

impl Follow {
    /// Following from the start; `reduce_motion` makes every move a jump.
    pub fn new(config: FollowConfig, reduce_motion: bool) -> Self {
        Follow {
            stepper: Stepper::new(reduce_motion),
            following: true,
            config,
        }
    }

    pub fn config(&self) -> FollowConfig {
        self.config
    }

    pub fn following(&self) -> bool {
        self.following
    }

    /// The bottom moved to `bottom` while the view is at `at`. While following, spring there (keeping the velocity
    /// of a spring already running), or jump when it is further than [`FollowConfig::snap_beyond`].
    pub fn content_moved(&mut self, at: f64, bottom: f64, now: f64) -> TailStep {
        if !self.following {
            return TailStep::Still;
        }
        let animating = self.stepper.is_animating(&KEY);
        if let Some(beyond) = self.config.snap_beyond {
            let from = if animating {
                self.stepper.value(&KEY).unwrap_or(at)
            } else {
                at
            };
            if (from - bottom).abs() > beyond {
                self.drop_spring();
                return TailStep::Jump(bottom);
            }
        }
        if !animating {
            if (at - bottom).abs() < 0.5 {
                return TailStep::Still;
            }
            self.stepper.set(KEY, at);
        }
        self.stepper.spring_to(KEY, bottom, self.config.spring, now);
        if self.stepper.needs_frame() {
            TailStep::Spring
        } else {
            // Reduce-motion snapped it: the host sets the offset itself.
            self.drop_spring();
            TailStep::Jump(bottom)
        }
    }

    /// One frame: the offset to show, or `None` when nothing moves.
    pub fn tick(&mut self, now: f64) -> Option<f64> {
        if !self.stepper.is_animating(&KEY) {
            return None;
        }
        self.stepper.step(now);
        self.stepper.value(&KEY)
    }

    /// True while the spring moves: the only time the host asks for a frame.
    pub fn wants_frame(&self) -> bool {
        self.stepper.needs_frame()
    }

    /// The stepper's answer: [`Wake::Frame`] while the spring moves, else [`Wake::Idle`].
    pub fn next_wake(&self) -> Wake {
        self.stepper.next_wake()
    }

    /// The reader scrolled to `at`: away from the bottom stops the follow, back to it resumes it.
    pub fn user_scrolled(&mut self, at: f64, bottom: f64) {
        self.following = (at - bottom).abs() <= AT_BOTTOM;
        self.drop_spring();
    }

    /// The switch ("Latest ↓", "Follow tail"): on follows again from `at` to `bottom`; off stops in place.
    pub fn set_following(&mut self, on: bool, at: f64, bottom: f64, now: f64) -> TailStep {
        if on {
            self.following = true;
            self.content_moved(at, bottom, now)
        } else {
            self.following = false;
            self.drop_spring();
            TailStep::Still
        }
    }

    fn drop_spring(&mut self) {
        self.stepper.stop(&KEY);
        self.stepper.remove(&KEY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the follow at `hz` from `t0` until it rests: the frames asked for, the last offset, the time.
    fn settle_at(follow: &mut Follow, t0: f64, hz: f64) -> (usize, f64, f64) {
        let (mut frames, mut t, mut last) = (0, t0, f64::NAN);
        while follow.wants_frame() {
            t += 1.0 / hz;
            if let Some(y) = follow.tick(t) {
                last = y;
            }
            frames += 1;
            assert!(frames < 600, "the spring never settled");
        }
        (frames, last, t)
    }

    fn settle(follow: &mut Follow, t0: f64) -> (usize, f64, f64) {
        settle_at(follow, t0, 60.0)
    }

    #[test]
    fn the_log_springs_to_the_new_bottom_and_then_asks_for_nothing() {
        let mut follow = Follow::new(FollowConfig::log(), false);
        assert_eq!(follow.content_moved(0.0, -400.0, 0.0), TailStep::Spring);
        assert_eq!(follow.next_wake(), Wake::Frame);
        let (frames, last, t) = settle(&mut follow, 0.0);
        assert!(frames > 5 && frames < 60, "{frames}");
        assert_eq!(last, -400.0, "it rests exactly on the bottom");
        // At rest: 5 s more at 60 Hz ask for no frame.
        for i in 0..300 {
            assert_eq!(follow.tick(t + i as f64 / 60.0), None);
            assert!(!follow.wants_frame());
        }
        assert_eq!(follow.next_wake(), Wake::Idle);
    }

    #[test]
    fn the_log_never_overshoots_the_last_line() {
        let mut follow = Follow::new(FollowConfig::log(), false);
        follow.content_moved(0.0, -1000.0, 0.0);
        let mut t = 0.0;
        while follow.wants_frame() {
            t += 1.0 / 120.0;
            if let Some(y) = follow.tick(t) {
                assert!(y >= -1000.0 - 0.5, "{y} past the bottom");
            }
        }
    }

    #[test]
    fn the_log_never_jumps_a_far_tail() {
        let mut follow = Follow::new(FollowConfig::log(), false);
        assert_eq!(follow.content_moved(0.0, -5_000.0, 0.0), TailStep::Spring);
    }

    #[test]
    fn a_growing_tail_retargets_without_a_jump() {
        let mut follow = Follow::new(FollowConfig::log(), false);
        follow.content_moved(0.0, -100.0, 0.0);
        let mid = follow.tick(0.05).unwrap();
        // The bottom moves again mid-flight: the value carries on from where it was.
        follow.content_moved(mid, -300.0, 0.05);
        let next = follow.tick(0.06).unwrap();
        assert!((next - mid).abs() < 30.0, "{mid} -> {next}");
        let (_, last, _) = settle(&mut follow, 0.06);
        assert_eq!(last, -300.0);
    }

    #[test]
    fn already_at_the_bottom_is_no_motion() {
        let mut follow = Follow::new(FollowConfig::log(), false);
        assert_eq!(follow.content_moved(-400.2, -400.0, 0.0), TailStep::Still);
        assert!(!follow.wants_frame());
    }

    #[test]
    fn the_feed_springs_to_the_tail_then_asks_for_nothing() {
        let mut follow = Follow::new(FollowConfig::feed(), false);
        assert_eq!(follow.content_moved(0.0, -440.0, 0.0), TailStep::Spring);
        let (frames, last, t) = settle(&mut follow, 0.0);
        assert!(frames > 3 && frames < 60, "{frames}");
        assert_eq!(last, -440.0);
        for i in 0..300 {
            assert_eq!(follow.tick(t + i as f64 / 60.0), None);
            assert!(!follow.wants_frame(), "a frame asked at rest");
        }
    }

    #[test]
    fn a_trickle_springs_without_a_jump_or_overshoot() {
        let mut follow = Follow::new(FollowConfig::feed(), false);
        let mut at = 0.0;
        let mut t = 0.0;
        // Ten rows a second of 22 points, a batch every 100 ms.
        for batch in 1..=30 {
            let tail = bottom(batch as f64 * 22.0 + 700.0, 700.0);
            assert_ne!(follow.content_moved(at, tail, t), TailStep::Jump(tail));
            for _ in 0..6 {
                t += 1.0 / 60.0;
                if let Some(y) = follow.tick(t) {
                    assert!(y >= tail - 0.5, "{y} past the tail {tail}");
                    assert!((y - at).abs() < 60.0, "a jump from {at} to {y}");
                    at = y;
                }
            }
        }
        let (_, last, _) = settle(&mut follow, t);
        assert_eq!(last, bottom(30.0 * 22.0 + 700.0, 700.0));
    }

    #[test]
    fn a_flood_jumps_to_the_tail_and_asks_for_no_frame() {
        let mut follow = Follow::new(FollowConfig::feed(), false);
        // 5,000 rows a second at 60 batches: 84 rows of 22 points a batch.
        let tail = bottom(84.0 * 22.0 + 700.0, 700.0);
        assert_eq!(follow.content_moved(0.0, tail, 0.0), TailStep::Jump(tail));
        assert!(!follow.wants_frame());
        // A spring already running toward a near tail is dropped when the tail runs a screen ahead.
        assert_eq!(
            follow.content_moved(tail, tail - 100.0, 0.1),
            TailStep::Spring
        );
        assert_eq!(
            follow.content_moved(tail, tail - 2_000.0, 0.11),
            TailStep::Jump(tail - 2_000.0)
        );
        assert!(!follow.wants_frame());
    }

    #[test]
    fn a_short_list_has_its_bottom_at_the_top() {
        assert_eq!(bottom(100.0, 700.0), 0.0);
        assert_eq!(bottom(1000.0, 700.0), -300.0);
    }

    // ---- both

    #[test]
    fn scrolling_up_stops_the_follow_and_the_switch_resumes_it() {
        for config in [FollowConfig::log(), FollowConfig::feed()] {
            let mut follow = Follow::new(config, false);
            follow.user_scrolled(-50.0, -400.0);
            assert!(!follow.following());
            assert_eq!(
                follow.content_moved(-50.0, -500.0, 0.0),
                TailStep::Still,
                "no frame while reading back"
            );
            assert_eq!(
                follow.set_following(true, -50.0, -500.0, 0.0),
                TailStep::Spring
            );
            assert!(follow.following());
            assert_eq!(
                follow.set_following(false, -60.0, -500.0, 0.1),
                TailStep::Still
            );
            assert!(!follow.wants_frame());
            follow.user_scrolled(-498.0, -500.0);
            assert!(follow.following(), "within 4 points is the bottom");
        }
    }

    #[test]
    fn reduce_motion_jumps_and_asks_for_no_frame() {
        for config in [FollowConfig::log(), FollowConfig::feed()] {
            let mut follow = Follow::new(config, true);
            // The convo window's copy answered `false` here and never moved the log under reduce-motion: the shared
            // follow says where to jump.
            assert_eq!(
                follow.content_moved(0.0, -400.0, 0.0),
                TailStep::Jump(-400.0)
            );
            assert_eq!(follow.tick(0.016), None);
            assert_eq!(follow.next_wake(), Wake::Idle);
        }
    }

    #[test]
    fn the_same_curve_at_60_and_120_hz() {
        let mut a = Follow::new(FollowConfig::log(), false);
        let mut b = Follow::new(FollowConfig::log(), false);
        a.content_moved(0.0, -600.0, 0.0);
        b.content_moved(0.0, -600.0, 0.0);
        let (fa, la, ta) = settle_at(&mut a, 0.0, 60.0);
        let (fb, lb, tb) = settle_at(&mut b, 0.0, 120.0);
        assert_eq!((la, lb), (-600.0, -600.0));
        assert!((ta - tb).abs() < 1.0 / 60.0 + 1e-9, "{ta} vs {tb}");
        assert!(fb > fa, "more frames at 120 Hz: {fa} vs {fb}");
    }
}

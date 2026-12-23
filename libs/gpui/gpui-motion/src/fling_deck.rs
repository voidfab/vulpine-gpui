//! A fling deck: pages side by side that a hand drags and throws. The deck's position is counted in pages (0 is the
//! first page, 1.5 is halfway between the second and the third), so the same deck serves any page width; the host
//! multiplies by its width to place each page.
//!
//! - [`FlingDeck::grab`], [`FlingDeck::drag_by`] and [`FlingDeck::release`]: a drag follows the hand one to one inside
//!   the deck and stretches past either end (a rubber band); a release throws it on [`crate::coast::Coast`], whose
//!   spring lands it on the page nearest where the throw would glide to. So a drag past half a page lands on the next
//!   page, and a quick flick of a few pixels does too.
//! - [`FlingDeck::step`]: an arrow key's page, thrown with a page's worth of speed, so held keys stack throws.
//! - [`FlingDeck::position`] and [`FlingDeck::needs_frame`]: a pure function of the clock the host gives (seconds), and
//!   no frame once the deck rests on a page (0 frames at rest).
//!
//! Our own code; no toolkit and no colors.

use crate::coast::{Coast, Throw};
use crate::spring::SpringConfig;

/// How long the throw takes to lose about two thirds of its speed, in seconds: short, so a flick lands fast.
pub const TIME_CONSTANT: f64 = 0.11;
/// The landing spring: stiff and a touch under critical, so a page arrives with a hair of overshoot.
pub const LANDING: SpringConfig = SpringConfig {
    stiffness: 900.0,
    damping: 54.0,
    mass: 1.0,
    rest_delta: 0.0005,
    rest_speed: 0.002,
};
/// A release faster than this (pages a second) carries to the next page in its direction, however short its glide.
pub const FLICK: f64 = 1.2;
/// How far past an end a drag may stretch, in pages, however far the hand goes.
pub const STRETCH: f64 = 0.22;
/// The speed samples a release reads: the last this many seconds of the drag.
const WINDOW: f64 = 0.08;
/// A key's throw, in pages a second: about one page of glide on [`TIME_CONSTANT`].
const KEY_SPEED: f64 = 1.0 / TIME_CONSTANT;

#[derive(Clone, Debug, PartialEq)]
enum Hold {
    /// At rest on a page, or between pages under the hand.
    Still(f64),
    /// Under the hand: the raw (unstretched) position and the recent samples.
    Drag { raw: f64, samples: Vec<(f64, f64)> },
    /// Let go.
    Thrown(Throw),
}

/// Pages side by side, dragged and thrown.
#[derive(Clone, Debug, PartialEq)]
pub struct FlingDeck {
    pages: usize,
    hold: Hold,
    coast: Coast,
}

impl FlingDeck {
    /// A deck of `pages` (at least one) resting on the first.
    pub fn new(pages: usize) -> FlingDeck {
        let coast = Coast::new(TIME_CONSTANT)
            .expect("a positive time constant")
            .spring(LANDING);
        FlingDeck {
            pages: pages.max(1),
            hold: Hold::Still(0.0),
            coast,
        }
    }

    pub fn pages(&self) -> usize {
        self.pages
    }

    fn last(&self) -> f64 {
        (self.pages - 1) as f64
    }

    /// Past an end, the drag's raw overshoot `over` (pages) shown as a stretch that never passes [`STRETCH`].
    fn stretch(&self, raw: f64) -> f64 {
        let band = |over: f64| STRETCH * (1.0 - (-over / STRETCH).exp());
        if raw < 0.0 {
            -band(-raw)
        } else if raw > self.last() {
            self.last() + band(raw - self.last())
        } else {
            raw
        }
    }

    /// The deck's position at `t`, in pages.
    pub fn position(&self, t: f64) -> f64 {
        match &self.hold {
            Hold::Still(at) => *at,
            Hold::Drag { raw, .. } => self.stretch(*raw),
            Hold::Thrown(throw) => throw.position(t),
        }
    }

    /// The deck's speed at `t`, in pages a second (0 under a still hand).
    pub fn velocity(&self, t: f64) -> f64 {
        match &self.hold {
            Hold::Thrown(throw) => throw.velocity(t),
            Hold::Drag { samples, .. } => speed(samples),
            Hold::Still(_) => 0.0,
        }
    }

    /// The page the deck shows or is landing on.
    pub fn page(&self, t: f64) -> usize {
        let at = match &self.hold {
            Hold::Thrown(throw) => throw.target(),
            _ => self.position(t),
        };
        at.round().clamp(0.0, self.last()) as usize
    }

    /// Whether the deck is under the hand.
    pub fn is_dragging(&self) -> bool {
        matches!(self.hold, Hold::Drag { .. })
    }

    /// Whether a later frame differs: a throw in flight. A held deck moves only when the hand does.
    pub fn needs_frame(&self, t: f64) -> bool {
        match &self.hold {
            Hold::Thrown(throw) => !throw.is_settled(t),
            _ => false,
        }
    }

    /// The hand takes the deck at `t`, wherever it is (a throw in flight is caught).
    pub fn grab(&mut self, t: f64) {
        let at = self.position(t);
        self.hold = Hold::Drag {
            raw: at,
            samples: vec![(t, at)],
        };
    }

    /// The hand moves the deck by `pages` at `t` (positive goes toward later pages). Grabs first if it was not held.
    pub fn drag_by(&mut self, pages: f64, t: f64) {
        if !self.is_dragging() {
            self.grab(t);
        }
        if let Hold::Drag { raw, samples } = &mut self.hold {
            *raw += if pages.is_finite() { pages } else { 0.0 };
            samples.push((t, *raw));
            samples.retain(|(at, _)| t - at <= WINDOW);
        }
    }

    /// The hand lets go at `t`: the deck is thrown with the drag's speed and lands on a page. Answers that page.
    pub fn release(&mut self, t: f64) -> usize {
        let (from, velocity) = match &self.hold {
            Hold::Drag { raw, samples } => {
                let samples_live: Vec<(f64, f64)> = samples
                    .iter()
                    .copied()
                    .filter(|(at, _)| t - at <= WINDOW)
                    .collect();
                (self.stretch(*raw), speed(&samples_live))
            }
            _ => return self.page(t),
        };
        self.throw(from, velocity, t)
    }

    fn throw(&mut self, from: f64, velocity: f64, t: f64) -> usize {
        let mut target = self.coast.rest(from, velocity).round();
        // A flick carries to the next page even when its glide falls short of half a page.
        if velocity > FLICK {
            target = target.max(from.floor() + 1.0);
        } else if velocity < -FLICK {
            target = target.min(from.ceil() - 1.0);
        }
        let points = [target.clamp(0.0, self.last())];
        let throw = self.coast.release_to_nearest(from, velocity, &points, t);
        self.hold = Hold::Thrown(throw);
        self.page(t)
    }

    /// A key's step: `pages` toward later pages (negative earlier), thrown so it lands on the page that many over.
    pub fn step(&mut self, pages: i32, t: f64) -> usize {
        let from = self.position(t);
        let base = self.page(t) as f64;
        let target = (base + f64::from(pages)).clamp(0.0, self.last());
        let speed = self.velocity(t) + (target - from) * KEY_SPEED;
        let points = [target];
        self.hold = Hold::Thrown(self.coast.release_to_nearest(from, speed, &points, t));
        self.page(t)
    }

    /// Lands on `page` from wherever the deck is, keeping its speed.
    pub fn go_to(&mut self, page: usize, t: f64) -> usize {
        let delta = page.min(self.pages - 1) as i32 - self.page(t) as i32;
        self.step(delta, t)
    }

    /// Rests on `page` at once (a capture's start, Reduce Motion).
    pub fn set(&mut self, page: usize) {
        self.hold = Hold::Still(page.min(self.pages - 1) as f64);
    }
}

/// The speed through recent `(time, position)` samples: the first to the last, 0 when they span no time.
fn speed(samples: &[(f64, f64)]) -> f64 {
    match (samples.first(), samples.last()) {
        (Some((t0, p0)), Some((t1, p1))) if t1 - t0 > 1e-4 => (p1 - p0) / (t1 - t0),
        _ => 0.0,
    }
}

#[cfg(test)]
#[path = "fling_deck_tests.rs"]
mod tests;

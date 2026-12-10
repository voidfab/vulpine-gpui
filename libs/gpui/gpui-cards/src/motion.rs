//! The card's entrance through libs/gpui/gpui-motion: Vigil's `pnlIn` (opacity 0 to 1 and 6 px up to rest over 0.2 s,
//! `cubic-bezier(0.2, 0.7, 0.3, 1)`; none when the system asks for reduced motion) as one tween per card on a
//! [`Stepper`]. The host asks GPUI for a frame only while [`Entrances::wake`] is `Wake::Frame`; once every card is at
//! rest it asks for none, so a window of settled cards draws nothing until something changes.

use std::hash::Hash;
use std::time::Instant;

use vulpine_gpui_motion::{Easing, Stepper, Wake};

/// Where a card is in its entrance (Vigil's `pnlIn`: from 0 opacity and 6 px low to rest). [`CardEntrance::REST`] is a
/// card that does not move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardEntrance {
    pub opacity: f32,
    pub rise: f32,
}

impl CardEntrance {
    pub const REST: CardEntrance = CardEntrance {
        opacity: 1.0,
        rise: 0.0,
    };
}

/// Vigil's entrance: 0.2 s.
pub const ENTRANCE_SECONDS: f64 = 0.2;
/// Vigil's entrance curve.
pub const ENTRANCE_EASING: Easing = Easing::CubicBezier(0.2, 0.7, 0.3, 1.0);
/// How far below its rest a card starts (px).
pub const ENTRANCE_RISE: f32 = 6.0;

/// Every card's entrance on one clock, keyed by the host's card key.
pub struct Entrances<K> {
    stepper: Stepper<K>,
    clock: Instant,
}

impl<K: Eq + Hash + Clone> Entrances<K> {
    /// `reduce_motion`: the system's setting (`vulpine_gpui_motion::system_prefers_reduced_motion()` on macOS); with it on,
    /// a card appears at rest.
    pub fn new(reduce_motion: bool) -> Self {
        Entrances {
            stepper: Stepper::new(reduce_motion),
            clock: Instant::now(),
        }
    }

    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    /// A card arrives: it starts hidden and low and moves to rest.
    pub fn enter(&mut self, key: K) {
        let now = self.now();
        self.stepper.set(key.clone(), 0.0);
        self.stepper
            .tween_to(key, 1.0, ENTRANCE_SECONDS, ENTRANCE_EASING, now);
    }

    /// Advance every entrance to now; true while something still moves.
    pub fn step(&mut self) -> bool {
        let now = self.now();
        self.stepper.step(now)
    }

    /// What the host does next (`Frame`: ask for one frame; `Idle`: nothing).
    pub fn wake(&self) -> Wake {
        self.stepper.next_wake()
    }

    /// Where a card is in its entrance (a card never entered is at rest).
    pub fn entrance(&self, key: &K) -> CardEntrance {
        match self.stepper.value(key) {
            Some(progress) => {
                let p = progress.clamp(0.0, 1.0) as f32;
                CardEntrance {
                    opacity: p,
                    rise: ENTRANCE_RISE * (1.0 - p),
                }
            }
            None => CardEntrance::REST,
        }
    }

    /// Change the reduce-motion setting (a moving card snaps to rest when it turns on).
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.stepper.set_reduce_motion(on);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_enters_then_asks_for_nothing() {
        let mut e: Entrances<u32> = Entrances::new(false);
        assert_eq!(e.wake(), Wake::Idle, "nothing entered, nothing to draw");
        e.enter(1);
        assert_eq!(e.wake(), Wake::Frame);
        let start = e.entrance(&1);
        assert!(start.opacity < 0.05 && start.rise > 5.5, "{start:?}");
        let begun = Instant::now();
        while e.step() {
            assert!(
                begun.elapsed().as_secs_f64() < 2.0,
                "the entrance never settled"
            );
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        assert_eq!(e.entrance(&1), CardEntrance::REST);
        assert_eq!(e.wake(), Wake::Idle, "a settled card asks for no frame");
    }

    #[test]
    fn reduced_motion_puts_a_card_at_rest_at_once() {
        let mut e: Entrances<u32> = Entrances::new(true);
        e.enter(7);
        e.step();
        assert_eq!(e.entrance(&7), CardEntrance::REST);
        assert_eq!(e.wake(), Wake::Idle);
    }
}

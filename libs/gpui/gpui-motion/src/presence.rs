//! Presence: an element that enters and exits, and a hover that fades in and out, as curves of time. No toolkit: the
//! host reads [`Presence::amount`] in each frame it draws, keeps the element mounted while [`Presence::mounted`] says
//! so (an exit stays on screen until its fade ends, then unmounts), asks for another frame only while
//! [`Presence::needs_frame`] says so, and for nothing once it rests (0 frames at rest).
//!
//! - One linear value 0..1 moves toward the target at the rate its span sets; the easing curve maps it to the amount
//!   drawn. A turn mid-fade starts from where the value is and takes only the distance left, so nothing jumps and a
//!   fade that is half done needs half the time to go back.
//! - Reduce Motion lands at once (no frame asked); turned on mid-fade, it lands where the fade was heading.
//! - A dropdown, a confirm card or a toast uses [`Presence::new`]; a list row's hover tint [`Presence::hover`]
//!   (150 ms each way). The curves are re-derived from the CSS easing set ([`Easing::CubicBezier`]); no code from the
//!   technique's source (pipeliner, MIT) is ported.
//! - [`Presence::with_easings`] runs each way on its own curve in time order instead, as a CSS transition does, and
//!   [`Presence::in_character`] takes a motion character's lengths and curves: from rest each way is a
//!   [`crate::Stepper`]'s tween of its length to the bit (the conversation window's Latest button rode one).

use crate::character::Character;
use crate::easing::Easing;

/// A hover tint's fade, each way.
pub const HOVER_SECS: f64 = 0.15;
/// A menu, card or toast's enter.
pub const ENTER_SECS: f64 = 0.16;
/// ...and its exit, quicker than the enter (a thing that goes should not linger).
pub const EXIT_SECS: f64 = 0.10;

/// The one curve every fade runs on (CSS `cubic-bezier(0.4, 0, 0.2, 1)`): it eases both ways, so an exit does not lurch.
const EASING: Easing = Easing::CubicBezier(0.4, 0.0, 0.2, 1.0);

/// How long a full fade (0 to 1 or back) takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    pub secs: f64,
}

impl Curve {
    pub const fn new(secs: f64) -> Curve {
        Curve { secs }
    }
}

/// Where the element stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Gone,
    Entering,
    Present,
    Exiting,
}

#[derive(Clone, Debug)]
pub struct Presence {
    enter: Curve,
    exit: Curve,
    open: bool,
    from: f64,
    at: f64,
    span: f64,
    reduce: bool,
    /// [`Presence::with_easings`]: the enter's and the exit's curves in time order; `from` is then the amount drawn at
    /// the last turn, not the linear value.
    ways: Option<(Easing, Easing)>,
}

impl Presence {
    pub const fn new(enter: Curve, exit: Curve) -> Presence {
        Presence {
            enter,
            exit,
            open: false,
            from: 0.0,
            at: 0.0,
            span: 0.0,
            reduce: false,
            ways: None,
        }
    }

    /// The same presence with each way on its own curve, in time order (CSS's `transition-timing-function`): the
    /// enter draws `enter(t)` and the exit `1 - exit(t)` as `t` runs 0 to 1 over the way's span. A turn mid-fade starts
    /// the new way from the amount drawn then and takes the share of its span that amount's distance to go asks for,
    /// so nothing jumps.
    pub const fn with_easings(mut self, enter: Easing, exit: Easing) -> Presence {
        self.ways = Some((enter, exit));
        self
    }

    /// A presence in a motion character: in over its `enter_secs` on its `fade` curve, out over its `exit_secs` on
    /// its `exit` curve.
    pub const fn in_character(character: Character) -> Presence {
        Presence::new(
            Curve::new(character.enter_secs),
            Curve::new(character.exit_secs),
        )
        .with_easings(character.fade, character.exit)
    }

    pub const fn hover() -> Presence {
        Presence::new(Curve::new(HOVER_SECS), Curve::new(HOVER_SECS))
    }

    pub fn open(&self) -> bool {
        self.open
    }

    fn target(&self) -> f64 {
        if self.open {
            1.0
        } else {
            0.0
        }
    }

    /// How far the running way has gone at `now`, 0..1 of its span; `None` once it has landed (or under Reduce
    /// Motion).
    fn way(&self, now: f64) -> Option<f64> {
        if self.reduce || self.span <= 0.0 || now >= self.at + self.span {
            return None;
        }
        Some(((now - self.at) / self.span).clamp(0.0, 1.0))
    }

    /// The linear value at `now`: from where the last turn left it toward the target, 0..1.
    fn linear(&self, now: f64) -> f64 {
        match self.way(now) {
            None => self.target(),
            Some(t) => self.from + (self.target() - self.from) * t,
        }
    }

    /// What a turn starts from and the fade's state is read off: the linear value on the shared curve, the amount
    /// drawn on per-way curves.
    fn value(&self, now: f64) -> f64 {
        if self.ways.is_some() {
            self.amount(now)
        } else {
            self.linear(now)
        }
    }

    /// Asks the element in (`true`) or out (`false`) at `now`; the same ask twice changes nothing.
    pub fn set_open(&mut self, open: bool, now: f64) {
        if open == self.open {
            return;
        }
        let here = self.value(now);
        self.open = open;
        self.from = here;
        self.at = now;
        let full = if open { self.enter } else { self.exit };
        self.span = full.secs * (self.target() - here).abs();
    }

    /// Reduce Motion on lands at once where the fade was heading; off leaves the element at rest there.
    pub fn set_reduce_motion(&mut self, on: bool, now: f64) {
        if on == self.reduce {
            return;
        }
        self.reduce = on;
        self.from = self.target();
        self.at = now;
        self.span = 0.0;
    }

    /// How much of the element to draw (its opacity, its rise): 0 gone, 1 present, eased between.
    pub fn amount(&self, now: f64) -> f64 {
        let Some((enter, exit)) = self.ways else {
            return EASING.apply(self.linear(now));
        };
        match self.way(now) {
            Some(t) if t < 1.0 => {
                let easing = if self.open { enter } else { exit };
                self.from + (self.target() - self.from) * easing.apply(t)
            }
            _ => self.target(),
        }
    }

    /// Whether the element is drawn: asked in, or still fading out.
    pub fn mounted(&self, now: f64) -> bool {
        self.open || self.value(now) > 0.0
    }

    /// Present only once the enter has run its span: on per-way curves the amount can read 1 a hair early (an
    /// overshooting curve, or the cubic-bezier solver landing on 1 within its precision) while a frame is still asked.
    pub fn phase(&self, now: f64) -> Phase {
        let v = self.value(now);
        match (self.open, v) {
            (true, _) if self.way(now).is_none() => Phase::Present,
            (true, _) => Phase::Entering,
            (false, v) if v > 0.0 => Phase::Exiting,
            (false, _) => Phase::Gone,
        }
    }

    /// Whether the host should ask another frame: only while a fade runs.
    pub fn needs_frame(&self, now: f64) -> bool {
        !self.reduce && self.span > 0.0 && now < self.at + self.span
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Stepper, Wake};

    const fn p() -> Presence {
        Presence::new(Curve::new(0.2), Curve::new(0.1))
    }

    #[test]
    fn an_exit_keeps_the_element_mounted_until_its_fade_ends_then_unmounts() {
        let mut p = p();
        assert!(!p.mounted(0.0), "a new presence is gone");
        p.set_open(true, 0.0);
        assert!(p.mounted(0.0), "an enter mounts at once");
        assert_eq!(p.amount(0.3), 1.0);
        p.set_open(false, 1.0);
        assert!(p.mounted(1.0), "the exit has not run yet");
        let mid = p.amount(1.05);
        assert!(p.mounted(1.05) && mid > 0.0 && mid < 1.0, "mid-exit {mid}");
        assert_eq!(p.phase(1.05), Phase::Exiting);
        assert!(p.mounted(1.0999), "still mounted a hair before the end");
        assert!(!p.mounted(1.1), "unmounted when the fade ends");
        assert_eq!(p.phase(1.1), Phase::Gone);
        assert_eq!(p.amount(1.1), 0.0);
    }

    #[test]
    fn at_rest_no_frame_is_asked_present_or_gone() {
        let mut p = p();
        assert!(!p.needs_frame(0.0), "gone asks nothing");
        p.set_open(true, 0.0);
        assert!(p.needs_frame(0.1), "entering asks");
        assert!(!p.needs_frame(0.2), "present asks nothing");
        assert_eq!(p.phase(5.0), Phase::Present);
        p.set_open(false, 6.0);
        assert!(p.needs_frame(6.05));
        assert!(!p.needs_frame(6.1), "gone asks nothing again");
    }

    #[test]
    fn a_hover_fade_takes_150_ms_each_way() {
        let mut h = Presence::hover();
        h.set_open(true, 0.0);
        let half = h.amount(0.075);
        assert!(half > 0.1 && half < 0.9, "half way in {half}");
        assert_eq!(h.amount(0.15), 1.0);
        assert!(h.needs_frame(0.149) && !h.needs_frame(0.15));
        h.set_open(false, 1.0);
        assert!(h.amount(1.075) < 1.0 && h.amount(1.075) > 0.0);
        assert_eq!(h.amount(1.15), 0.0);
    }

    #[test]
    fn turning_round_mid_fade_does_not_jump_and_takes_only_the_distance_left() {
        let mut p = p();
        p.set_open(true, 0.0);
        let before = p.amount(0.05);
        p.set_open(false, 0.05);
        let after = p.amount(0.05);
        assert!((before - after).abs() < 1e-9, "{before} jumped to {after}");
        assert!(p.amount(0.06) < after, "it heads back down");
        // A quarter of the way in needs a quarter of the exit span (0.1 s) to go back out.
        assert!(!p.mounted(0.05 + 0.025 + 1e-9), "{}", p.amount(0.0750001));
        assert!(p.mounted(0.05 + 0.02));
    }

    #[test]
    fn reduce_motion_lands_at_once_and_asks_nothing() {
        let mut p = p();
        p.set_reduce_motion(true, 0.0);
        p.set_open(true, 0.0);
        assert_eq!((p.amount(0.0), p.needs_frame(0.0)), (1.0, false));
        p.set_open(false, 1.0);
        assert_eq!(
            (p.mounted(1.0), p.amount(1.0), p.needs_frame(1.0)),
            (false, 0.0, false)
        );
        // Turned on mid-fade, it lands where the fade was heading.
        p.set_reduce_motion(false, 2.0);
        p.set_open(true, 2.0);
        p.set_reduce_motion(true, 2.05);
        assert_eq!((p.amount(2.05), p.needs_frame(2.05)), (1.0, false));
    }

    #[test]
    fn the_fade_is_monotonic_and_stays_in_zero_to_one() {
        let mut p = p();
        p.set_open(true, 0.0);
        let mut last = 0.0;
        for i in 0..=40 {
            let a = p.amount(f64::from(i) * 0.005);
            assert!((0.0..=1.0).contains(&a) && a >= last, "{a} after {last}");
            last = a;
        }
        assert_eq!(last, 1.0);
        assert_eq!(p.amount(-1.0), 0.0, "a clock that ran back holds the start");
    }

    /// A presence in a motion character runs each way on its own curve, in time order, exactly as the conversation
    /// window's Latest button did on a stepper's tween before it was lifted here: the same amount to the bit at every
    /// sampled time, a frame asked until the same instant, drawn while it is above 0.
    #[test]
    fn a_characters_presence_moves_as_a_steppers_tween_to_the_bit() {
        for c in Character::ALL {
            for start in [0.0, 1.0, 37.25] {
                let mut p = Presence::in_character(c);
                let mut s = Stepper::new(false);
                s.set((), 0.0);
                p.set_open(true, start);
                s.tween_to((), 1.0, c.enter_secs, c.fade, start);
                for i in 0..=40 {
                    let now = start + f64::from(i) * c.enter_secs / 32.0;
                    s.step(now);
                    let drawn = s.value(&()).unwrap();
                    assert_eq!(
                        p.amount(now).to_bits(),
                        drawn.to_bits(),
                        "{} in {now}",
                        c.key
                    );
                    let asks = s.next_wake() == Wake::Frame;
                    assert_eq!(p.needs_frame(now), asks, "{} in {now}", c.key);
                    assert!(p.mounted(now));
                }
                let out = start + 1.0;
                s.step(out);
                p.set_open(false, out);
                s.tween_to((), 0.0, c.exit_secs, c.exit, out);
                for i in 0..=40 {
                    let now = out + f64::from(i) * c.exit_secs / 32.0;
                    s.step(now);
                    let drawn = s.value(&()).unwrap();
                    assert_eq!(
                        p.amount(now).to_bits(),
                        drawn.to_bits(),
                        "{} out {now}",
                        c.key
                    );
                    let asks = s.next_wake() == Wake::Frame;
                    assert_eq!(p.needs_frame(now), asks, "{} out {now}", c.key);
                    assert_eq!(p.mounted(now), drawn > 0.0, "{} out {now}", c.key);
                }
            }
        }
    }

    /// A character's presence turned round mid-fade starts the new way from the amount drawn (no jump) and takes the
    /// share of that way's span the distance left asks for, as the shared curve does.
    #[test]
    fn a_characters_presence_turns_round_without_a_jump() {
        let c = Character::CALM;
        let mut p = Presence::in_character(c);
        p.set_open(true, 0.0);
        let before = p.amount(0.05);
        assert!(before > 0.0 && before < 1.0, "{before}");
        p.set_open(false, 0.05);
        assert!(
            (p.amount(0.05) - before).abs() < 1e-12,
            "{before} jumped to {}",
            p.amount(0.05)
        );
        assert!(p.amount(0.06) < before, "it heads back down");
        let end = 0.05 + c.exit_secs * before;
        assert!(p.mounted((0.05 + end) / 2.0), "drawn while it leaves");
        // A nanosecond before the end a frame is still asked; the amount there is at most a hair above 0 and may
        // already read 0 (the cubic-bezier solver lands the exit curve on 1 within its precision just before t = 1).
        assert!(p.needs_frame(end - 1e-9));
        assert!(
            (0.0..1e-6).contains(&p.amount(end - 1e-9)),
            "{}",
            p.amount(end - 1e-9)
        );
        assert!(!p.needs_frame(end + 1e-9) && !p.mounted(end + 1e-9));
        assert_eq!(p.amount(end + 1e-9), 0.0);
    }

    /// Present means the enter has landed: never while a frame is still asked for.
    #[test]
    fn a_characters_presence_is_present_only_once_no_frame_is_asked() {
        for c in Character::ALL {
            let mut p = Presence::in_character(c);
            p.set_open(true, 0.0);
            for i in 0..=40 {
                let now = f64::from(i) * c.enter_secs / 32.0;
                let present = p.phase(now) == Phase::Present;
                assert_eq!(present, !p.needs_frame(now), "{} at {now}", c.key);
            }
        }
    }

    #[test]
    fn a_characters_presence_lands_at_once_under_reduce_motion() {
        let mut p = Presence::in_character(Character::PLAYFUL);
        p.set_reduce_motion(true, 0.0);
        p.set_open(true, 0.0);
        assert_eq!((p.amount(0.0), p.needs_frame(0.0)), (1.0, false));
        p.set_open(false, 0.5);
        assert_eq!(
            (p.mounted(0.5), p.amount(0.5), p.needs_frame(0.5)),
            (false, 0.0, false)
        );
    }
}

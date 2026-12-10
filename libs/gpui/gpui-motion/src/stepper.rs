//! The stepper: many animated values under one clock, and the one rule the native views need from it — a frame is
//! asked for only while something moves. A settled spring, a finished tween and keyframes waiting out their delay
//! ask for none, so a window at rest draws nothing (the repeating `with_animation` trap measured at 36 % to
//! 99 % of a core is a loop that asks every frame whether or not anything changed).

use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;

use crate::easing::Easing;
use crate::spring::{Spring, SpringConfig};
use crate::timeline::{Keyframes, Tween};

/// What drives one value.
#[derive(Clone, Debug, PartialEq)]
pub enum Motion {
    Spring(Spring),
    Tween(Tween),
    Keyframes(Keyframes),
}

impl Motion {
    fn position(&self, t: f64) -> f64 {
        match self {
            Motion::Spring(spring) => spring.position(t),
            Motion::Tween(tween) => tween.value(t),
            Motion::Keyframes(frames) => frames.value(t),
        }
    }

    fn velocity(&self, t: f64) -> f64 {
        match self {
            Motion::Spring(spring) => spring.velocity(t),
            Motion::Tween(tween) => tween.velocity(t),
            Motion::Keyframes(frames) => frames.velocity(t),
        }
    }

    /// The value it comes to rest on once it is done.
    fn rest(&self) -> f64 {
        match self {
            Motion::Spring(spring) => spring.target(),
            Motion::Tween(tween) => tween.to,
            Motion::Keyframes(frames) => frames.rest_value(),
        }
    }

    fn is_done(&self, t: f64) -> bool {
        match self {
            Motion::Spring(spring) => spring.is_settled(t),
            Motion::Tween(tween) => tween.is_done(t),
            Motion::Keyframes(frames) => frames.is_done(t),
        }
    }

    /// When it starts to move (keyframes can wait out a delay; the rest move at once).
    fn begins(&self) -> f64 {
        match self {
            Motion::Spring(spring) => spring.start(),
            Motion::Tween(tween) => tween.start,
            Motion::Keyframes(frames) => frames.begins(),
        }
    }
}

/// What the host should do next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wake {
    /// Nothing moves and nothing is scheduled: draw nothing, set no timer.
    Idle,
    /// Something moves: ask for the next frame.
    Frame,
    /// Nothing moves until this time (seconds, the caller's clock): set a timer, not a frame loop.
    At(f64),
}

#[derive(Clone, Debug, PartialEq)]
struct Track {
    value: f64,
    velocity: f64,
    motion: Option<Motion>,
}

impl Track {
    fn at_rest(value: f64) -> Self {
        Self {
            value,
            velocity: 0.0,
            motion: None,
        }
    }

    /// Read the motion at `now`; a motion that is done is dropped and the value snaps exactly to its rest.
    fn advance(&mut self, now: f64) {
        let Some(motion) = &self.motion else { return };
        if motion.is_done(now) {
            self.value = motion.rest();
            self.velocity = 0.0;
            self.motion = None;
        } else {
            self.value = motion.position(now);
            self.velocity = motion.velocity(now);
        }
    }
}

/// Animated values keyed by `K` (a `&'static str`, an enum, an element id), on the caller's clock in seconds.
///
/// The host loop: after any change call [`Stepper::next_wake`]; on [`Wake::Frame`] ask the toolkit for one frame
/// and call [`Stepper::step`] in it; on [`Wake::At`] set a timer; on [`Wake::Idle`] do nothing at all.
#[derive(Clone, Debug)]
pub struct Stepper<K> {
    tracks: HashMap<K, Track>,
    reduce_motion: bool,
    now: f64,
}

impl<K: Eq + Hash + Clone> Stepper<K> {
    /// A stepper; `reduce_motion` is the user's setting (see [`crate::system_prefers_reduced_motion`] on macOS).
    pub fn new(reduce_motion: bool) -> Self {
        Self {
            tracks: HashMap::new(),
            reduce_motion,
            now: f64::NEG_INFINITY,
        }
    }

    pub fn reduce_motion(&self) -> bool {
        self.reduce_motion
    }

    /// Turn reduce-motion on or off. Turning it on snaps every moving value to where it would come to rest, so
    /// nothing is left mid-flight; from then on every new motion snaps at once.
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.reduce_motion = on;
        if on {
            for track in self.tracks.values_mut() {
                if let Some(motion) = track.motion.take() {
                    *track = Track::at_rest(motion.rest());
                }
            }
        }
    }

    /// Place a value at rest, stopping whatever moved it.
    pub fn set(&mut self, key: K, value: f64) {
        self.tracks.insert(key, Track::at_rest(value));
    }

    /// Spring `key` toward `target` from where it is at `now`, keeping its velocity: a value already springing is
    /// retargeted without a jump, and one in a tween or keyframes leaves them at their current speed. A key never
    /// [`set`](Stepper::set) starts at rest on `target`. Under reduce-motion the value snaps to `target`.
    pub fn spring_to(&mut self, key: K, target: f64, config: SpringConfig, now: f64) {
        self.observe(now);
        if self.reduce_motion {
            return self.set(key, target);
        }
        let track = self
            .tracks
            .entry(key)
            .or_insert_with(|| Track::at_rest(target));
        track.advance(now);
        let spring = match &track.motion {
            Some(Motion::Spring(spring)) => {
                let mut spring = *spring;
                spring.retarget_with(target, config, now);
                spring
            }
            _ => Spring::new(track.value, target, track.velocity, config, now),
        };
        track.motion = Some(Motion::Spring(spring));
        track.advance(now);
    }

    /// Tween `key` from where it is at `now` to `target` over `duration` seconds. Under reduce-motion, or with a
    /// zero duration, the value snaps to `target`.
    pub fn tween_to(&mut self, key: K, target: f64, duration: f64, easing: Easing, now: f64) {
        self.observe(now);
        if self.reduce_motion || duration <= 0.0 {
            return self.set(key, target);
        }
        let track = self
            .tracks
            .entry(key)
            .or_insert_with(|| Track::at_rest(target));
        track.advance(now);
        track.motion = Some(Motion::Tween(Tween::new(
            track.value,
            target,
            now,
            duration,
            easing,
        )));
        track.advance(now);
    }

    /// Play keyframes on `key` from `now` (after their delay). Under reduce-motion the value snaps to where the
    /// keyframes rest: the last stop, or the first for [`crate::Repeat::Forever`].
    pub fn play(&mut self, key: K, keyframes: Keyframes, now: f64) {
        self.observe(now);
        if self.reduce_motion {
            return self.set(key, keyframes.rest_value());
        }
        let mut track = Track::at_rest(keyframes.first());
        track.motion = Some(Motion::Keyframes(keyframes.starting_at(now)));
        track.advance(now);
        self.tracks.insert(key, track);
    }

    /// Stop `key` where it is (its last stepped value), at rest.
    pub fn stop<Q>(&mut self, key: &Q)
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        if let Some(track) = self.tracks.get_mut(key) {
            *track = Track::at_rest(track.value);
        }
    }

    /// Forget `key`.
    pub fn remove<Q>(&mut self, key: &Q)
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.tracks.remove(key);
    }

    /// Advance every value to `now` (call it once per frame). Motions that are done are dropped and their values
    /// snap exactly to rest. Returns [`Stepper::needs_frame`] after the step.
    pub fn step(&mut self, now: f64) -> bool {
        self.observe(now);
        for track in self.tracks.values_mut() {
            track.advance(now);
        }
        self.needs_frame()
    }

    /// True while any value moves at the last time seen. False when everything is at rest or only waiting out a
    /// delay: then the host asks for no frame.
    pub fn needs_frame(&self) -> bool {
        self.tracks
            .values()
            .filter_map(|track| track.motion.as_ref())
            .any(|motion| motion.begins() <= self.now)
    }

    /// The next thing the host has to do: a frame, a timer for the earliest delayed start, or nothing.
    pub fn next_wake(&self) -> Wake {
        if self.needs_frame() {
            return Wake::Frame;
        }
        self.tracks
            .values()
            .filter_map(|track| track.motion.as_ref())
            .map(Motion::begins)
            .min_by(f64::total_cmp)
            .map_or(Wake::Idle, Wake::At)
    }

    /// The value of `key` as of the last step.
    pub fn value<Q>(&self, key: &Q) -> Option<f64>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.tracks.get(key).map(|track| track.value)
    }

    /// The velocity of `key` (units per second) as of the last step; 0 at rest.
    pub fn velocity<Q>(&self, key: &Q) -> Option<f64>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.tracks.get(key).map(|track| track.velocity)
    }

    /// True while `key` has a motion (moving or waiting out a delay).
    pub fn is_animating<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.tracks
            .get(key)
            .is_some_and(|track| track.motion.is_some())
    }

    /// How many values have a motion.
    pub fn active(&self) -> usize {
        self.tracks
            .values()
            .filter(|track| track.motion.is_some())
            .count()
    }

    fn observe(&mut self, now: f64) {
        if now > self.now {
            self.now = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::{Repeat, Stop};

    #[test]
    fn reduce_motion_snaps_new_and_running_motion() {
        let mut stepper = Stepper::new(false);
        stepper.set("a", 0.0);
        stepper.spring_to("a", 10.0, SpringConfig::default(), 0.0);
        stepper.tween_to("b", 5.0, 1.0, Easing::Ease, 0.0);
        stepper.step(0.05);
        assert!(stepper.needs_frame());
        stepper.set_reduce_motion(true);
        assert!(!stepper.needs_frame());
        assert_eq!(stepper.value("a"), Some(10.0));
        assert_eq!(stepper.value("b"), Some(5.0));

        stepper.spring_to("a", -3.0, SpringConfig::default(), 0.1);
        stepper.tween_to("b", 7.0, 1.0, Easing::Linear, 0.1);
        let spin = Keyframes::new([Stop::new(0.0, 0.0), Stop::new(1.0, 360.0)], 1.0)
            .repeat(Repeat::Forever);
        stepper.play("spin", spin, 0.1);
        assert_eq!(stepper.next_wake(), Wake::Idle);
        assert_eq!(stepper.value("a"), Some(-3.0));
        assert_eq!(stepper.value("b"), Some(7.0));
        assert_eq!(
            stepper.value("spin"),
            Some(0.0),
            "a perpetual spin holds its rest pose"
        );
        assert!(stepper.reduce_motion());
    }

    #[test]
    fn a_delay_is_a_timer_not_a_frame_loop() {
        let mut stepper = Stepper::new(false);
        let blink = Keyframes::new(
            [
                Stop::new(0.0, 1.0),
                Stop::new(0.5, 0.0),
                Stop::new(1.0, 1.0),
            ],
            0.4,
        )
        .delay(2.0);
        stepper.play("cursor", blink, 10.0);
        assert!(!stepper.needs_frame());
        assert_eq!(stepper.next_wake(), Wake::At(12.0));
        assert!(stepper.is_animating("cursor"));
        assert!(stepper.step(12.0));
        assert!(stepper.step(12.2));
        assert!((stepper.value("cursor").unwrap() - 0.0).abs() < 1e-9);
        assert!(!stepper.step(12.4));
        assert_eq!(stepper.value("cursor"), Some(1.0));
        assert_eq!(stepper.next_wake(), Wake::Idle);
        assert_eq!(stepper.active(), 0);
    }

    #[test]
    fn a_tween_hands_its_speed_to_a_spring() {
        let mut stepper = Stepper::new(false);
        stepper.set("x", 0.0);
        stepper.tween_to("x", 100.0, 1.0, Easing::Linear, 0.0);
        stepper.step(0.5);
        let (x, v) = (stepper.value("x").unwrap(), stepper.velocity("x").unwrap());
        assert!((v - 100.0).abs() < 1e-3);
        stepper.spring_to("x", 0.0, SpringConfig::SNAPPY, 0.5);
        assert!((stepper.value("x").unwrap() - x).abs() < 1e-9);
        assert!((stepper.velocity("x").unwrap() - v).abs() < 1e-3);
    }

    #[test]
    fn stop_remove_and_unknown_keys() {
        let mut stepper: Stepper<u32> = Stepper::new(false);
        stepper.spring_to(1, 5.0, SpringConfig::default(), 0.0);
        assert_eq!(
            stepper.value(&1),
            Some(5.0),
            "an unknown key starts at rest on its target"
        );
        assert!(!stepper.needs_frame());
        stepper.set(2, 0.0);
        stepper.spring_to(2, 50.0, SpringConfig::default(), 0.0);
        stepper.step(0.1);
        let held = stepper.value(&2).unwrap();
        stepper.stop(&2);
        assert!(!stepper.needs_frame());
        assert_eq!(stepper.value(&2), Some(held));
        stepper.remove(&2);
        assert_eq!(stepper.value(&2), None);
        stepper.tween_to(3, 9.0, 0.0, Easing::Linear, 0.2);
        assert_eq!(stepper.value(&3), Some(9.0));
    }
}

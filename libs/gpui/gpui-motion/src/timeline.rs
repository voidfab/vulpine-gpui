//! Time-based motion: a tween (one eased segment) and keyframes (several eased segments over one duration, with a
//! delay and a repeat count). Both end, so both stop asking for frames, except keyframes told to repeat forever.

use crate::easing::Easing;

/// One eased move from `from` to `to`, starting at `start` (seconds, the caller's clock) for `duration` seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tween {
    pub from: f64,
    pub to: f64,
    pub start: f64,
    pub duration: f64,
    pub easing: Easing,
}

impl Tween {
    pub fn new(from: f64, to: f64, start: f64, duration: f64, easing: Easing) -> Self {
        Self {
            from,
            to,
            start,
            duration: duration.max(0.0),
            easing,
        }
    }

    fn progress(&self, t: f64) -> f64 {
        if self.duration <= 0.0 {
            return if t >= self.start { 1.0 } else { 0.0 };
        }
        ((t - self.start) / self.duration).clamp(0.0, 1.0)
    }

    pub fn value(&self, t: f64) -> f64 {
        let p = self.progress(t);
        if p >= 1.0 {
            return self.to;
        }
        self.from + (self.to - self.from) * self.easing.apply(p)
    }

    /// Units per second; 0 before the start and after the end.
    pub fn velocity(&self, t: f64) -> f64 {
        if self.duration <= 0.0 || t < self.start || t >= self.end() {
            return 0.0;
        }
        (self.to - self.from) * self.easing.slope(self.progress(t)) / self.duration
    }

    pub fn end(&self) -> f64 {
        self.start + self.duration
    }

    pub fn is_done(&self, t: f64) -> bool {
        t >= self.end()
    }
}

/// How many times keyframes play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    /// This many plays (at least one).
    Times(u32),
    /// Until removed: the stepper asks for frames the whole time, by design (a spinner is moving). Reduce-motion
    /// holds it at its first stop instead.
    Forever,
}

/// One keyframe: the value at `offset` (0 to 1 of the duration) and the easing of the segment that leaves it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub offset: f64,
    pub value: f64,
    pub easing: Easing,
}

impl Stop {
    pub fn new(offset: f64, value: f64) -> Self {
        Self {
            offset,
            value,
            easing: Easing::Linear,
        }
    }

    pub fn eased(offset: f64, value: f64, easing: Easing) -> Self {
        Self {
            offset,
            value,
            easing,
        }
    }
}

/// Keyframes: stops sorted by offset over `duration` seconds, after `delay`, played `repeat` times.
#[derive(Clone, Debug, PartialEq)]
pub struct Keyframes {
    stops: Vec<Stop>,
    pub duration: f64,
    pub delay: f64,
    pub repeat: Repeat,
    start: f64,
}

impl Keyframes {
    /// Stops are clamped into [0, 1] and sorted; an empty list holds 0. A list with no stop at 0 or at 1 holds its
    /// first and last value out to the ends, as CSS does.
    pub fn new(stops: impl IntoIterator<Item = Stop>, duration: f64) -> Self {
        let mut stops: Vec<Stop> = stops
            .into_iter()
            .map(|stop| Stop {
                offset: if stop.offset.is_nan() {
                    0.0
                } else {
                    stop.offset.clamp(0.0, 1.0)
                },
                ..stop
            })
            .collect();
        stops.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        if stops.is_empty() {
            stops.push(Stop::new(0.0, 0.0));
        }
        Self {
            stops,
            duration: duration.max(0.0),
            delay: 0.0,
            repeat: Repeat::Times(1),
            start: 0.0,
        }
    }

    pub fn delay(mut self, delay: f64) -> Self {
        self.delay = delay.max(0.0);
        self
    }

    pub fn repeat(mut self, repeat: Repeat) -> Self {
        self.repeat = match repeat {
            Repeat::Times(n) => Repeat::Times(n.max(1)),
            forever => forever,
        };
        self
    }

    /// The same keyframes started at `start` (the stepper sets this when it takes them).
    pub fn starting_at(mut self, start: f64) -> Self {
        self.start = start;
        self
    }

    /// When the first stop begins to move (start + delay).
    pub fn begins(&self) -> f64 {
        self.start + self.delay
    }

    /// When the last play ends; `None` for `Repeat::Forever`.
    pub fn end(&self) -> Option<f64> {
        match self.repeat {
            Repeat::Times(n) => Some(self.begins() + self.duration * n as f64),
            Repeat::Forever => None,
        }
    }

    pub fn first(&self) -> f64 {
        self.stops[0].value
    }

    pub fn last(&self) -> f64 {
        self.stops[self.stops.len() - 1].value
    }

    /// The value where the keyframes come to rest: the last stop (the first stop for `Forever`, its rest pose).
    pub fn rest_value(&self) -> f64 {
        match self.repeat {
            Repeat::Times(_) => self.last(),
            Repeat::Forever => self.first(),
        }
    }

    pub fn is_done(&self, t: f64) -> bool {
        self.end().is_some_and(|end| t >= end)
    }

    pub fn value(&self, t: f64) -> f64 {
        if t < self.begins() {
            return self.first();
        }
        if self.is_done(t) || self.duration <= 0.0 {
            return self.rest_value();
        }
        let elapsed = t - self.begins();
        self.value_at((elapsed / self.duration).fract())
    }

    /// Units per second, by a difference of the value inside the current play (so a repeat's wrap from the last
    /// stop back to the first never reads as a jump); 0 outside the plays.
    pub fn velocity(&self, t: f64) -> f64 {
        if t < self.begins() || self.is_done(t) || self.duration <= 0.0 {
            return 0.0;
        }
        let within = (t - self.begins()) % self.duration;
        let h = self.duration * 1e-5;
        let (a, b) = ((within - h).max(0.0), (within + h).min(self.duration));
        let at = |time: f64| self.value_at(time / self.duration);
        (at(b) - at(a)) / (b - a)
    }

    /// The value at `progress` (0 to 1) within one play.
    fn value_at(&self, progress: f64) -> f64 {
        let stops = &self.stops;
        if progress <= stops[0].offset {
            return stops[0].value;
        }
        for pair in stops.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if progress <= b.offset {
                let span = b.offset - a.offset;
                if span <= 0.0 {
                    return b.value;
                }
                let local = (progress - a.offset) / span;
                return a.value + (b.value - a.value) * a.easing.apply(local);
            }
        }
        self.last()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tween_eases_and_ends_on_its_target() {
        let tween = Tween::new(10.0, 20.0, 1.0, 0.5, Easing::EaseInOut);
        assert_eq!(tween.value(0.0), 10.0);
        assert!((tween.value(1.25) - 15.0).abs() < 1e-9);
        assert_eq!(tween.value(1.5), 20.0);
        assert!(tween.is_done(1.5) && !tween.is_done(1.49));
        assert!(
            tween.velocity(1.25) > 20.0,
            "fastest in the middle of an ease-in-out"
        );
        assert_eq!(tween.velocity(2.0), 0.0);
        let instant = Tween::new(0.0, 5.0, 0.0, 0.0, Easing::Linear);
        assert_eq!(instant.value(0.0), 5.0);
    }

    #[test]
    fn keyframes_interpolate_per_segment_and_hold_their_ends() {
        let frames = Keyframes::new(
            [
                Stop::new(1.0, 0.0),
                Stop::new(0.25, 100.0),
                Stop::eased(0.5, 50.0, Easing::STEP_END),
            ],
            2.0,
        )
        .delay(1.0)
        .starting_at(10.0);
        assert_eq!(
            frames.value(10.5),
            100.0,
            "before the delay ends: the first stop (offset 0.25)"
        );
        assert_eq!(
            frames.value(11.0),
            100.0,
            "offsets before the first stop hold it"
        );
        assert!(
            (frames.value(11.75) - 75.0).abs() < 1e-9,
            "halfway from 100 (0.25) to 50 (0.5)"
        );
        assert_eq!(frames.value(12.5), 50.0, "step-end holds 50 until offset 1");
        assert_eq!(frames.value(13.0), 0.0);
        assert!(frames.is_done(13.0));
        assert_eq!(frames.end(), Some(13.0));
    }

    #[test]
    fn repeats_and_forever() {
        let pulse = Keyframes::new([Stop::new(0.0, 0.0), Stop::new(1.0, 1.0)], 1.0)
            .repeat(Repeat::Times(3));
        assert!((pulse.value(1.5) - 0.5).abs() < 1e-9);
        assert_eq!(pulse.end(), Some(3.0));
        assert!((pulse.velocity(2.5) - 1.0).abs() < 1e-6);
        let spin = pulse.clone().repeat(Repeat::Forever);
        assert_eq!(spin.end(), None);
        assert!(!spin.is_done(1e9));
        assert_eq!(spin.rest_value(), 0.0);
        assert_eq!(Keyframes::new([], 1.0).value(0.5), 0.0);
        assert_eq!(
            pulse.clone().repeat(Repeat::Times(0)).repeat,
            Repeat::Times(1)
        );
    }
}

//! The hex charts' value motion. A named easing and a tween between two values over a few hundred milliseconds. Time is
//! the caller's: a chart is drawn at a tween's value for the elapsed time, and a settled tween needs no frame, so a
//! chart at rest draws 0 frames.

/// A named easing curve: progress 0..1 in, eased progress 0..1 out (0 at 0 and 1 at 1 for every curve).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Ease {
    /// Straight through.
    Linear,
    /// Cubic ease-out: quick, then settling (a meter moving to a new value).
    #[default]
    OutCubic,
    /// Cubic ease-in-out (a sweep-in).
    InOutCubic,
    /// Sine ease-in-out: the gentlest start and stop (a hexbin settling on new data, a breath).
    InOutSine,
}

impl Ease {
    /// Every curve, in the order a picker shows them.
    pub const ALL: [Ease; 4] = [
        Ease::Linear,
        Ease::OutCubic,
        Ease::InOutCubic,
        Ease::InOutSine,
    ];

    /// The curve's name, for a capture and a receipt.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Ease::Linear => "linear",
            Ease::OutCubic => "out-cubic",
            Ease::InOutCubic => "in-out-cubic",
            Ease::InOutSine => "in-out-sine",
        }
    }

    /// The eased progress at `t` (clamped to 0..1; not a number reads as 0).
    #[must_use]
    pub fn at(self, t: f32) -> f32 {
        // Past the end (infinity included) is the end; not a number is the start.
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        match self {
            Ease::Linear => t,
            Ease::OutCubic => 1.0 - (1.0 - t).powi(3),
            Ease::InOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Ease::InOutSine => 0.5 - 0.5 * (std::f32::consts::PI * t).cos(),
        }
    }
}

/// A meter's move to a new value: 320 ms, inside the 200 to 400 ms a value change reads as motion and not as lag.
pub const METER_MS: f32 = 320.0;

/// A value moving from `from` to `to` over `ms` milliseconds on `ease`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tween {
    pub from: f32,
    pub to: f32,
    pub ms: f32,
    pub ease: Ease,
}

impl Tween {
    /// A meter's move: [`METER_MS`] on [`Ease::OutCubic`].
    #[must_use]
    pub fn new(from: f32, to: f32) -> Tween {
        Tween {
            from,
            to,
            ms: METER_MS,
            ease: Ease::OutCubic,
        }
    }

    /// A value at rest (no move).
    #[must_use]
    pub fn still(value: f32) -> Tween {
        Tween::new(value, value)
    }

    /// The same move over `ms` on `ease`.
    #[must_use]
    pub fn over(self, ms: f32, ease: Ease) -> Tween {
        Tween { ms, ease, ..self }
    }

    /// The share of the move done `elapsed_ms` after it started (1 for a move of no length).
    #[must_use]
    pub fn progress(&self, elapsed_ms: f32) -> f32 {
        if self.ms <= 0.0 {
            return 1.0;
        }
        self.ease.at(elapsed_ms / self.ms)
    }

    /// The value `elapsed_ms` after the move started.
    #[must_use]
    pub fn at(&self, elapsed_ms: f32) -> f32 {
        self.from + (self.to - self.from) * self.progress(elapsed_ms)
    }

    /// Whether the move is over (the chart then needs no frame).
    #[must_use]
    pub fn done(&self, elapsed_ms: f32) -> bool {
        self.from == self.to || elapsed_ms >= self.ms
    }

    /// A new move to `to` starting where this one is `elapsed_ms` in, so a value changed mid-move never jumps.
    #[must_use]
    pub fn retarget(&self, elapsed_ms: f32, to: f32) -> Tween {
        Tween {
            from: self.at(elapsed_ms),
            to,
            ..*self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_curve_runs_from_zero_to_one_without_going_back() {
        for ease in Ease::ALL {
            assert_eq!(ease.at(0.0), 0.0, "{ease:?}");
            assert!((ease.at(1.0) - 1.0).abs() < 1e-6, "{ease:?}");
            assert_eq!(ease.at(f32::NAN), 0.0);
            assert!((ease.at(f32::INFINITY) - 1.0).abs() < 1e-6);
            let mut last = 0.0;
            for i in 0..=100 {
                let v = ease.at(i as f32 / 100.0);
                assert!(v >= last - 1e-6, "{ease:?} goes back at {i}");
                last = v;
            }
            assert!(!ease.key().is_empty());
        }
        // Out-cubic is ahead of linear at the start, in-out-sine behind it.
        assert!(Ease::OutCubic.at(0.25) > 0.25 && Ease::InOutSine.at(0.25) < 0.25);
    }

    #[test]
    fn a_meter_move_lands_on_its_value_in_its_time_and_retargets_without_a_jump() {
        let t = Tween::new(0.2, 0.8);
        assert!((200.0..=400.0).contains(&t.ms));
        assert_eq!(t.at(0.0), 0.2);
        assert!((t.at(t.ms) - 0.8).abs() < 1e-6);
        assert!(!t.done(100.0) && t.done(t.ms));
        let mid = t.at(100.0);
        let next = t.retarget(100.0, 0.1);
        assert_eq!(next.at(0.0), mid);
        assert!((next.at(next.ms) - 0.1).abs() < 1e-6);
        assert!(Tween::still(0.4).done(0.0));
        assert_eq!(Tween::new(0.0, 1.0).over(0.0, Ease::Linear).at(0.0), 1.0);
        assert_eq!(
            Tween::new(0.3, 0.7).at(f32::INFINITY),
            0.7,
            "long after, at rest on the value"
        );
    }
}

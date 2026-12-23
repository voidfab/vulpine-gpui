//! Bars arriving in a chart grow in front to back: a front sweeps across the bars, and each bar grows behind it on an
//! eased cubic (1 - (1 - f)^3) over `ramp` bars, so the first bars stand tall while the last are still rising. Computed
//! on the CPU so it works for bars in every look: [`GrowFront::grown`] scales the values, any bar chart
//! draws them.
//!
//! Time is the page's [`StepClock`]: [`GrowFront::step`] moves the front by the clock's time since the last step (a
//! stall costs one capped step) and answers whether the reveal still moves; once the front has passed the last bar by
//! its ramp no frame is asked (0 frames at rest), and Reduce Motion ([`GrowFront::reduced`]) shows every bar whole at
//! once.
//!
//! Library-shaped: numbers in, nothing about what they mean, no vulpine type.

use std::time::Duration;

use super::settle::{Ease, StepClock, Underway};

/// How many bars a second the front crosses by default.
pub const BARS_PER_SECOND: f32 = 24.0;
/// How many bars behind the front a bar takes to grow whole by default.
pub const RAMP: f32 = 4.0;

/// A front sweeping across `bars` bars, each bar growing in behind it over `ramp` bars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrowFront {
    /// Where the front stands, in bars from the first (it starts at 0, before the first bar has grown at all).
    pub front: f32,
    /// How many bars behind the front a bar takes to grow whole (at least a hair, so a bar never divides by zero).
    pub ramp: f32,
    /// How many bars there are.
    pub bars: usize,
    /// How many bars a second the front crosses.
    pub speed: f32,
    /// The clock's moment at the last step (none before the first, which moves nothing).
    seen: Option<Duration>,
}

impl GrowFront {
    /// A reveal of `bars` bars with its front at `front`, each bar growing over `ramp` bars, at the default speed.
    pub fn new(front: f32, ramp: f32, bars: usize) -> GrowFront {
        GrowFront {
            front,
            ramp: ramp.max(1e-3),
            bars,
            speed: BARS_PER_SECOND,
            seen: None,
        }
    }

    /// The front crosses `bars_per_second` bars a second; at 0 it stands where it is and asks for no frame.
    pub fn speed(mut self, bars_per_second: f32) -> GrowFront {
        self.speed = bars_per_second.max(0.0);
        self
    }

    /// Under Reduce Motion: every bar whole now, nothing to step.
    pub fn reduced(mut self, reduce: bool) -> GrowFront {
        if reduce {
            self.front = self.end();
        }
        self
    }

    /// Where the front stands when the last bar has grown whole.
    pub fn end(&self) -> f32 {
        self.bars.saturating_sub(1) as f32 + self.ramp
    }

    /// How far bar `idx` has grown, 0..1: the eased cubic of how far behind the front it stands, over the ramp.
    pub fn grow(&self, idx: usize) -> f32 {
        let f = ((self.front - idx as f32) / self.ramp).clamp(0.0, 1.0);
        Ease::OutCubic.at(f)
    }

    /// Whether the reveal still needs a frame: it moves, and has not yet passed the last bar by its ramp.
    pub fn needs_frame(&self) -> bool {
        self.bars > 0 && self.speed > 0.0 && self.ramp.is_finite() && self.front < self.end()
    }

    /// Moves the front by the `clock`'s time since the last step and says whether it still moves (the owner asks the
    /// next frame only then).
    pub fn step(&mut self, clock: &StepClock) -> Underway<()> {
        let now = clock.now();
        let dt = self
            .seen
            .map_or(Duration::ZERO, |at| now.saturating_sub(at));
        self.seen = Some(now);
        if self.needs_frame() {
            self.front = (self.front + self.speed * dt.as_secs_f32()).min(self.end());
        }
        Underway {
            now: (),
            moving: self.needs_frame(),
        }
    }

    /// `values` as drawn now: each scaled by how far its bar has grown.
    pub fn grown(&self, values: &[f32]) -> Vec<f32> {
        values
            .iter()
            .enumerate()
            .map(|(i, v)| v * self.grow(i))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::bars::Bars;
    use crate::chart::settle::{ask, Counted};
    use std::time::Instant;
    use vulpine_gpui_components::theme::rgb;

    /// One frame of `dt` on `clock`, then the reveal's step.
    fn frame(reveal: &mut GrowFront, clock: &mut StepClock, dt: Duration) -> Underway<()> {
        clock.advance(dt);
        reveal.step(clock)
    }

    /// The Admin's gateway-events bars: twelve hours of event counts.
    fn events() -> Vec<f32> {
        vec![
            4.0, 9.0, 3.0, 12.0, 7.0, 15.0, 6.0, 2.0, 11.0, 8.0, 5.0, 10.0,
        ]
    }

    #[test]
    fn reveal_front_past_last_bar_needs_no_frame() {
        let values = events();
        let mut reveal = GrowFront::new(0.0, RAMP, values.len());
        let mut clock = StepClock::new();
        let mut frames = Counted::default();
        let mut drawn = 0;
        let sixteen = Duration::from_millis(16);
        // Sixty frames a second until it rests; the sweep is a fraction of a second, never endless.
        reveal.step(&clock);
        while ask(&mut frames, frame(&mut reveal, &mut clock, sixteen).moving) {
            drawn += 1;
            assert!(drawn < 120, "the reveal never rests");
        }
        assert!(reveal.front >= reveal.end(), "{reveal:?}");
        assert!(!reveal.needs_frame());
        let asked = frames.0;
        // Past the last bar: stepping on asks nothing more, and the bars stand whole.
        for _ in 0..5 {
            ask(&mut frames, frame(&mut reveal, &mut clock, sixteen).moving);
        }
        assert_eq!(frames.0, asked, "a reveal past the last bar asks no frame");
        let bars = Bars::new(reveal.grown(&values), 16.0, rgb(0xff7a3d));
        assert_eq!(bars.values, values, "every bar whole");
    }

    #[test]
    fn a_third_of_the_way_the_first_bars_stand_and_the_last_have_not_begun() {
        let values = events();
        let reveal = GrowFront::new(values.len() as f32 / 3.0, RAMP, values.len());
        let grown = reveal.grown(&values);
        assert!(reveal.needs_frame());
        assert_eq!(grown[0], values[0], "the first bar is whole");
        assert!(
            grown[2] > 0.0 && grown[2] < values[2],
            "a bar behind the front is rising: {grown:?}"
        );
        assert!(
            grown[4..].iter().all(|v| *v == 0.0),
            "the bars past the front wait: {grown:?}"
        );
        // Front to back: growth never rises further along.
        let shares: Vec<f32> = (0..values.len()).map(|i| reveal.grow(i)).collect();
        assert!(shares.windows(2).all(|w| w[0] >= w[1]), "{shares:?}");
    }

    #[test]
    fn grow_is_the_eased_cubic_behind_the_front() {
        let reveal = GrowFront::new(2.0, 4.0, 8);
        // Bar 0 stands two bars behind the front: half its ramp, 1 - 0.5^3.
        assert!((reveal.grow(0) - 0.875).abs() < 1e-6);
        assert_eq!(reveal.grow(2), 0.0);
        assert_eq!(reveal.grow(7), 0.0);
    }

    /// A 300 ms stall between two draws moves the front one capped step
    /// ([`crate::chart::settle::STEP_CAP_MS`]), not 300 ms of bars at once.
    #[test]
    fn a_300_ms_stall_moves_the_front_one_capped_step() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut clock = StepClock::new();
        let mut reveal = GrowFront::new(0.0, RAMP, events().len());
        clock.tick(ms(0));
        reveal.step(&clock);
        clock.tick(ms(16));
        reveal.step(&clock);
        clock.tick(ms(316));
        reveal.step(&clock);
        let capped = BARS_PER_SECOND * 0.066;
        assert!(
            (reveal.front - capped).abs() < 1e-3,
            "after the stall the front is at {} (one capped step puts it at {capped})",
            reveal.front
        );
    }

    #[test]
    fn reduce_motion_shows_every_bar_whole_and_asks_nothing() {
        let values = events();
        let mut reveal = GrowFront::new(0.0, RAMP, values.len()).reduced(true);
        assert_eq!(reveal.grown(&values), values);
        let mut clock = StepClock::new();
        reveal.step(&clock);
        assert!(!frame(&mut reveal, &mut clock, Duration::from_millis(16)).moving);
        assert!(
            !GrowFront::new(0.0, RAMP, 0).needs_frame(),
            "no bars, nothing to sweep"
        );
    }

    /// A front that does not move asks for no frame to move it.
    #[test]
    fn a_front_with_no_speed_asks_for_no_frame() {
        for speed in [0.0, -3.0, f32::NAN] {
            let mut reveal = GrowFront::new(1.0, RAMP, 8).speed(speed);
            assert!(!reveal.needs_frame(), "{speed}");
            assert!(!reveal.step(&StepClock::new()).moving, "{speed}");
        }
        assert!(!GrowFront::new(0.0, f32::INFINITY, 8).needs_frame());
    }
}

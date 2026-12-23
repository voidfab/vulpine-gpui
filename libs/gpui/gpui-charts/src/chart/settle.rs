//! The moving charts' one frame rule: a chart that moves works out where it stands for the moment it
//! is drawn and says whether it still moves; its owner asks the next frame only then. At rest nothing is asked, so a
//! chart at rest draws 0 frames by construction, and Reduce Motion lands every move at once (nothing then moves).
//!
//! [`super::glide::Approach`] (values that glide to new data, retargeting mid-flight) and [`super::reveal::GrowFront`] (bars
//! that grow in behind a moving front) both report through [`Underway`]; [`ask`] is the one place a moving chart asks a
//! frame. Time is the page's one [`StepClock`] ([`progress`] takes its moment), so a stall costs a capped step and a
//! test runs a move frame by frame with no window.
//!
//! The live charts ([`super::live`], [`super::meter`], [`super::flow`], [`super::replay`]) step their state
//! once a draw by the time since the last one: [`step_ms`] cuts a stall to [`STEP_CAP_MS`], [`lerp_dt`] and
//! [`ease_share`] approach a target at the same pace at any frame rate, and each says through [`Underway`] whether it
//! still moves.
//!
//! Library-shaped: numbers in, nothing about what they mean, no vulpine type.

use std::time::{Duration, Instant};

pub use super::hex_motion::Ease;

/// Something that can be asked for the next frame: a GPUI window, or a counter in a test.
pub trait Frames {
    fn ask_frame(&mut self);
}

impl Frames for gpui::Window {
    fn ask_frame(&mut self) {
        self.request_animation_frame();
    }
}

/// A test's frames: how many were asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counted(pub usize);

impl Frames for Counted {
    fn ask_frame(&mut self) {
        self.0 += 1;
    }
}

/// What a moving thing says after it worked out a frame: where it stands now, and whether it still moves.
#[derive(Clone, Debug, PartialEq)]
pub struct Underway<T> {
    pub now: T,
    pub moving: bool,
}

impl<T> Underway<T> {
    /// At rest at `now`.
    pub fn rest(now: T) -> Underway<T> {
        Underway { now, moving: false }
    }

    /// Asks `frames` for the next frame while this still moves (see [`ask`]) and hands back where it stands.
    pub fn ask(self, frames: &mut impl Frames) -> T {
        ask(frames, self.moving);
        self.now
    }
}

/// Asks `frames` for the next frame only while `moving`; returns `moving`. The one place a moving chart asks.
pub fn ask(frames: &mut impl Frames, moving: bool) -> bool {
    if moving {
        frames.ask_frame();
    }
    moving
}

/// One 60 Hz frame, ms: the frame [`lerp_dt`]'s speed is given for.
pub const FRAME_MS: f32 = 16.67;

/// The longest step a live chart takes in one frame, ms. After a stall (a hidden window, a slow frame) a step is cut
/// to this, so a chart catches up over a few frames instead of jumping (liveline's MAX_DELTA_MS).
pub const STEP_CAP_MS: f32 = 50.0;

/// The one clock every moving chart reads (and the kit's fades): vulpine-gpui-motion's step clock, a chart's
/// time, which moves on by the time between two draws with each step cut to a cap ([`STEP_CAP`] by default), so a
/// stall (a hidden window, a slow frame, a page left idle) costs a glide, a reveal or a replay one capped step of motion
/// instead of jumping it to its end, the way the live charts' [`step_ms`] already did. A gate or a film pins it
/// ([`StepClock::pin`]) at the moment it names, or steps it by a frame ([`StepClock::advance`]); a window ticks it on
/// the wall clock ([`StepClock::tick`]). At 30 and at 120 fps the same moment of chart time is reached and the same
/// frame drawn (tests/step_clock_gate.rs). It lived here before it moved down to the motion crate.
pub use vulpine_gpui_motion::step_clock::{StepClock, STEP_CAP};

/// The share (0..1) of a `length` move begun at chart time `since` that has passed at chart time `now` (a
/// [`StepClock`]'s): 1 when nothing began, for a length of zero and under Reduce Motion (`reduce`).
pub fn progress(since: Option<Duration>, now: Duration, length: Duration, reduce: bool) -> f32 {
    let Some(since) = since else {
        return 1.0;
    };
    if reduce || length.is_zero() {
        return 1.0;
    }
    let passed = now.saturating_sub(since).as_secs_f32();
    (passed / length.as_secs_f32()).clamp(0.0, 1.0)
}

/// The ms between two draws for a live chart's step: `0` for the first draw, cut to `cap_ms`.
pub fn step_ms(last: Option<Instant>, now: Instant, cap_ms: f32) -> f32 {
    last.map_or(0.0, |at| {
        (now.saturating_duration_since(at).as_secs_f32() * 1000.0).min(cap_ms)
    })
}

/// A frame-rate independent approach from `current` toward `target`: `speed` is the share of the gap closed in one
/// 60 Hz frame ([`FRAME_MS`]); a longer step closes more, so the motion takes the same time at any frame rate (after
/// liveline's lerp, MIT). `speed` 1 lands at once; 0 holds.
pub fn lerp_dt(current: f32, target: f32, speed: f32, dt_ms: f32) -> f32 {
    let speed = speed.clamp(0.0, 1.0);
    let factor = 1.0 - (1.0 - speed).powf(dt_ms.max(0.0) / FRAME_MS);
    current + (target - current) * factor
}

/// The share of a gap an exponential ease with time constant `tau_s` closes in `dt_s`; 1 (a snap) when the step is
/// `snap_s` or longer, so a chart that missed frames lands rather than crawls (after shard's graph easing, MIT OR
/// Apache-2.0).
pub fn ease_share(dt_s: f32, tau_s: f32, snap_s: f32) -> f32 {
    if dt_s >= snap_s || tau_s <= 0.0 {
        1.0
    } else {
        1.0 - (-dt_s.max(0.0) / tau_s).exp()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lerp_dt_is_frame_rate_independent() {
        // liveline's math.test.ts cases, ported.
        assert!((lerp_dt(0.0, 100.0, 1.0, FRAME_MS) - 100.0).abs() < 1e-3);
        assert_eq!(lerp_dt(50.0, 100.0, 0.0, FRAME_MS), 50.0);
        let one = lerp_dt(0.0, 100.0, 0.1, FRAME_MS);
        assert!((one - 10.0).abs() < 0.5, "{one}");
        assert!(
            lerp_dt(0.0, 100.0, 0.1, 33.33) > one,
            "a slower frame moves more"
        );
        let mut v = 0.0;
        for _ in 0..200 {
            v = lerp_dt(v, 100.0, 0.08, FRAME_MS);
        }
        assert!((v - 100.0).abs() < 0.1, "{v}");
        // Two half frames land where one whole frame does.
        let halves = lerp_dt(
            lerp_dt(0.0, 100.0, 0.2, FRAME_MS / 2.0),
            100.0,
            0.2,
            FRAME_MS / 2.0,
        );
        assert!((halves - lerp_dt(0.0, 100.0, 0.2, FRAME_MS)).abs() < 1e-3);
    }

    #[test]
    fn a_step_is_cut_and_a_late_ease_snaps() {
        let t0 = Instant::now();
        assert_eq!(
            step_ms(None, t0, STEP_CAP_MS),
            0.0,
            "the first draw takes no step"
        );
        let s = step_ms(Some(t0), t0 + Duration::from_millis(20), STEP_CAP_MS);
        assert!((s - 20.0).abs() < 0.01, "{s}");
        assert_eq!(
            step_ms(Some(t0), t0 + Duration::from_secs(3), STEP_CAP_MS),
            STEP_CAP_MS,
            "a stall is cut"
        );
        assert_eq!(ease_share(0.2, 0.14, 0.1), 1.0, "a rare frame snaps");
        let k = ease_share(0.016, 0.14, 0.1);
        assert!(k > 0.0 && k < 0.2, "{k}");
    }

    #[test]
    fn a_frame_is_asked_only_while_something_moves() {
        let mut frames = Counted::default();
        assert!(!ask(&mut frames, false));
        assert_eq!(frames, Counted(0), "at rest nothing is asked");
        assert!(ask(&mut frames, true));
        assert_eq!(frames, Counted(1));
        assert_eq!(
            Underway {
                now: 3,
                moving: true
            }
            .ask(&mut frames),
            3
        );
        assert_eq!(Underway::rest(4).ask(&mut frames), 4);
        assert_eq!(frames, Counted(2), "the resting one asked nothing");
    }

    #[test]
    fn progress_runs_zero_to_one_and_a_reduced_move_lands_at_once() {
        let t0 = Duration::from_secs(3);
        let len = Duration::from_millis(400);
        assert_eq!(progress(Some(t0), t0, len, false), 0.0);
        let half = progress(Some(t0), t0 + Duration::from_millis(200), len, false);
        assert!((half - 0.5).abs() < 1e-6, "{half}");
        assert_eq!(
            progress(Some(t0), t0 + Duration::from_secs(9), len, false),
            1.0
        );
        assert_eq!(progress(None, t0, len, false), 1.0, "nothing began");
        assert_eq!(progress(Some(t0), t0, len, true), 1.0, "Reduce Motion");
        assert_eq!(progress(Some(t0), t0, Duration::ZERO, false), 1.0);
        // A clock read before the start (two reads out of order) is the start, not a panic.
        assert_eq!(progress(Some(t0 + len), t0, len, false), 0.0);
    }

    #[test]
    fn the_step_clock_cuts_a_stall_and_a_pin_names_the_moment() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut clock = StepClock::new();
        assert_eq!(
            clock.tick(ms(0)),
            Duration::ZERO,
            "the first tick takes no step"
        );
        assert_eq!(clock.tick(ms(16)), Duration::from_millis(16));
        // A 300 ms stall costs one capped step, as the live charts' step_ms does.
        let cap = clock.tick(ms(316));
        assert_eq!(cap, clock.cap());
        assert_eq!(cap, STEP_CAP);
        assert!(
            (cap.as_secs_f32() * 1000.0 - STEP_CAP_MS).abs() < 1e-3,
            "{cap:?}"
        );
        assert_eq!(clock.now(), Duration::from_millis(16) + cap);
        // A gate's frame: stepped by hand, and a long one is a stall too.
        assert_eq!(
            clock.advance(Duration::from_millis(8)),
            Duration::from_millis(8)
        );
        assert_eq!(clock.advance(Duration::from_secs(2)), cap);
        // A pin is the moment itself (no cap), and the tick after it takes no step.
        clock.pin(Duration::from_millis(10_450));
        assert_eq!(clock.now(), Duration::from_millis(10_450));
        assert_eq!(clock.tick(ms(9_000)), Duration::ZERO);
        assert_eq!(clock.tick(ms(9_033)), Duration::from_millis(33));
        // The cap sits above a 30 fps frame: four 120 fps frames and one 30 fps frame reach the same moment.
        let (mut slow, mut fast) = (StepClock::new(), StepClock::new());
        for _ in 0..30 {
            slow.advance(Duration::from_nanos(1_000_000_000 / 30));
            for _ in 0..4 {
                fast.advance(Duration::from_nanos(1_000_000_000 / 120));
            }
        }
        // (Within the nanoseconds a frame's length rounds to.)
        let apart = slow.now().abs_diff(fast.now());
        assert!(apart < Duration::from_micros(1), "{apart:?}");
        assert!(slow.now() > Duration::from_millis(999), "{:?}", slow.now());
        // A clock read out of order (a later tick stamped earlier) takes no step, not a panic.
        assert_eq!(clock.tick(ms(9_000)), Duration::ZERO);
    }
}

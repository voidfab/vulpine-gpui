//! The shared stepped clock: one 80 ms beat for every glyph and mark, and the host's timer that asks a draw at each
//! step only while something moves (0 frames at rest).
//!
//! [`hold`] pins the clock at a step (a gate or a capture films the glyphs by stepping it, the same frame every run);
//! while it is held nothing schedules a timer.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use gpui::{Context, Window};

/// The beat: while a glyph moves, the window draws at each step, not at every frame.
pub const STEP: Duration = Duration::from_millis(80);

/// The step's length in seconds (the glyph functions' time unit).
pub const STEP_SECS: f64 = 0.08;

/// The time a settled or Reduce-Motion glyph shows: one representative frame (neko's 0.9 s), in steps.
pub const REPRESENTATIVE: u64 = 11;

fn start(now: Instant) -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(|| now)
}

/// The clock `now`, in time since the first read.
pub fn since_start(now: Instant) -> Duration {
    now.saturating_duration_since(start(now))
}

/// The held step's word for "not held".
const LIVE: u64 = u64::MAX;
static HELD: AtomicU64 = AtomicU64::new(LIVE);

/// Pins the clock at `step` for the whole process (`None`: the wall clock again). A gate or a capture owns the
/// time: every reader of [`step`] draws that step, and no [`Beat`] schedules a timer while it is held.
pub fn hold(step: Option<u64>) {
    HELD.store(step.map_or(LIVE, |s| s.min(LIVE - 1)), Ordering::Relaxed);
}

/// The step the clock is pinned at ([`hold`]), if it is.
pub fn held() -> Option<u64> {
    match HELD.load(Ordering::Relaxed) {
        LIVE => None,
        step => Some(step),
    }
}

/// The clock's step `now`: every glyph on the same step draws the same frame. A held clock ([`hold`]) answers its
/// held step whatever `now` is.
pub fn step(now: Instant) -> u64 {
    held().unwrap_or_else(|| steps_in(since_start(now)))
}

/// Whole steps in `time`.
pub fn steps_in(time: Duration) -> u64 {
    (time.as_millis() / STEP.as_millis()) as u64
}

/// How long until the clock's next step, a little past it.
pub fn wait(now: Instant) -> Duration {
    let into = since_start(now).as_nanos() % STEP.as_nanos();
    STEP - Duration::from_nanos(into as u64) + Duration::from_millis(2)
}

/// A host view's beat: one pending timer at most, asked only while something moves.
#[derive(Debug, Default)]
pub struct Beat {
    pending: Arc<AtomicBool>,
}

impl Beat {
    /// What to wait before the next draw: `Some` while something `moving` and no timer is pending, `None` at rest.
    /// Never while the clock is held ([`hold`]): whoever holds it steps it and asks for the draw.
    pub fn due(&self, moving: bool, now: Instant) -> Option<Duration> {
        (moving && !self.scheduled() && held().is_none()).then(|| wait(now))
    }

    /// Whether a timer is pending: the host will be drawn again at the next step.
    pub fn scheduled(&self) -> bool {
        self.pending.load(Ordering::Acquire)
    }

    /// Call from the host's `render` with whether any glyph or mark in it moves (`Activity::moving`,
    /// `Mark::moving`): schedules one `cx.notify()` at the next step, and nothing at rest.
    pub fn drive<V: 'static>(&mut self, moving: bool, _window: &mut Window, cx: &mut Context<V>) {
        let Some(after) = self.due(moving, Instant::now()) else {
            return;
        };
        self.pending.store(true, Ordering::Release);
        let pending = self.pending.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            pending.store(false, Ordering::Release);
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The hold is the process's: the tests that read the clock take turns.
    static TURN: Mutex<()> = Mutex::new(());

    #[test]
    fn a_held_clock_answers_its_step_and_schedules_nothing() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        assert_eq!(held(), None, "live until someone holds it");
        hold(Some(7));
        assert_eq!(held(), Some(7));
        assert_eq!(step(now), 7);
        assert_eq!(
            step(now + Duration::from_secs(60)),
            7,
            "time passing moves nothing"
        );
        assert_eq!(
            Beat::default().due(true, now),
            None,
            "the holder steps it: no timer"
        );
        hold(Some(8));
        assert_eq!(step(now), 8, "stepped by its holder");
        hold(None);
        assert_eq!(held(), None);
        assert!(Beat::default().due(true, now).is_some(), "live again");
    }

    #[test]
    fn steps_are_80_ms_and_the_wait_lands_just_past_the_next_one() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(steps_in(Duration::from_millis(79)), 0);
        assert_eq!(steps_in(Duration::from_millis(80)), 1);
        assert_eq!(steps_in(Duration::from_millis(1000)), 12);
        // One anchor: the process-wide start is the first reader's, so read from it, not from a clock of the test's own.
        let now = start(Instant::now()) + Duration::from_millis(1000);
        let after = wait(now);
        assert!(after > Duration::from_millis(2) && after <= STEP + Duration::from_millis(2));
        assert_eq!(
            step(now + after),
            step(now) + 1,
            "the wait ends on the next step"
        );
    }

    #[test]
    fn the_beat_asks_nothing_at_rest_and_one_timer_while_moving() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let beat = Beat::default();
        assert_eq!(beat.due(false, now), None, "nothing moves: no timer");
        assert!(beat.due(true, now).is_some());
        beat.pending.store(true, Ordering::Release);
        assert!(beat.scheduled());
        assert_eq!(beat.due(true, now), None, "one timer at a time");
        beat.pending.store(false, Ordering::Release);
        assert!(beat.due(true, now).is_some());
    }
}

//! When the in-frame producer draws, as a pure schedule shared by the producer and the element's paint, so it can be
//! proven on a simulated display (the tests below).
//!
//! - A moving scene is phase-locked to what GPUI shows. GPUI can show a new picture only at a display frame, so the
//!   next frame is drawn inside the display interval before the one it is due on: `period - interval` after GPUI showed
//!   the last one (at once on a display at or under `max_fps`; one interval later on a 120 Hz display with `max_fps`
//!   60). GPUI draws only the frames that show a new picture (the producer asks for each one), never one per display
//!   refresh. On a 120 or 144 Hz display the field stays at or under `max_fps`, and the window does not redraw at the
//!   display's rate. (live, drawing `period - render time` after the show missed the next vsync, because GPUI paints a
//!   few milliseconds after it and the main thread needs time to ask for the frame. The field then ran at 32.7 fps on a
//!   60 Hz display.)
//! - A wake, or the scene's own time (`Wake::At`), is never dropped: inside the cap it is drawn at the cap
//!   (`last_draw + period`). Unpaced draws are capped at `period` too.
//! - A new size draws at once.

use std::time::{Duration, Instant};

/// What a paint of the newest picture asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Paint {
    /// Ask the display for GPUI's next frame. Never: the producer asks GPUI for each frame that shows a new picture.
    pub request_frame: bool,
    /// Wake the producer with a want. Never: the paint only tells it a picture was shown (a poke).
    pub wake: bool,
}

#[derive(Debug)]
pub(crate) struct Pace {
    pub(crate) period: Duration,
    last_draw: Option<Instant>,
    /// The display's frame interval (its refresh rate's).
    interval: Duration,
    moving: bool,
    published: u64,
    shown: u64,
    shown_at: Option<Instant>,
    /// Shows while moving, by their distance from the show before: on time (within a quarter of the target interval,
    /// the larger of a period and a display interval), one display frame or more late (up to twice the target), later.
    intervals: [u64; 3],
}

impl Pace {
    /// A schedule for `max_fps` on a display refreshing at `display_hz`.
    pub fn new(max_fps: f64, display_hz: f64) -> Pace {
        Pace {
            period: Duration::from_secs_f64(1.0 / max_fps.clamp(1.0, 240.0)),
            interval: Duration::from_secs_f64(1.0 / display_hz.clamp(1.0, 480.0)),
            last_draw: None,
            moving: false,
            published: 0,
            shown: 0,
            shown_at: None,
            intervals: [0; 3],
        }
    }

    #[cfg(test)]
    pub fn moving(&self) -> bool {
        self.moving
    }

    pub fn shown(&self) -> u64 {
        self.shown
    }

    /// Shows while moving: on time, up to twice the target interval, later (see `intervals`).
    pub fn intervals(&self) -> [u64; 3] {
        self.intervals
    }

    /// GPUI painted the newest picture at `now`.
    pub fn on_paint(&mut self, now: Instant) -> Paint {
        if self.shown != self.published {
            if self.moving
                && let Some(before) = self.shown_at
            {
                let target = self.period.max(self.interval).as_secs_f64();
                let gap = now.saturating_duration_since(before).as_secs_f64() / target;
                let bucket = if gap <= 1.25 {
                    0
                } else if gap <= 2.25 {
                    1
                } else {
                    2
                };
                self.intervals[bucket] += 1;
            }
            self.shown = self.published;
            self.shown_at = Some(now);
        }
        Paint {
            request_frame: false,
            wake: false,
        }
    }

    /// When to draw next (`None`: wait for an event: a want, a show, a new size).
    pub fn due(
        &self,
        now: Instant,
        want: bool,
        resized: bool,
        at: Option<Instant>,
    ) -> Option<Instant> {
        if resized {
            return Some(now);
        }
        let Some(last) = self.last_draw else {
            return earliest(want.then_some(now), at.map(|a| a.max(now)));
        };
        if self.moving {
            // the picture drawn last is not on screen yet: the next one waits for it
            if self.shown != self.published {
                return None;
            }
            let shown_at = self.shown_at.unwrap_or(last);
            // inside the display interval before the frame it is due on
            return Some(shown_at + self.period.saturating_sub(self.interval));
        }
        let cap = last + self.period;
        earliest(want.then(|| cap.max(now)), at.map(|a| a.max(cap)))
    }

    /// A frame was drawn (started, its GPU work finished): it is published, and GPUI is asked for a frame to show it.
    pub fn drew(&mut self, started: Instant, _finished: Instant, moving: bool) -> bool {
        self.last_draw = Some(started);
        self.published += 1;
        self.moving = moving;
        true
    }
}

fn earliest(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: f64 = 1e-3;

    fn at(base: Instant, s: f64) -> Instant {
        base + Duration::from_secs_f64(s)
    }

    /// What a display at `hz` shows of a scene that keeps moving for `moving_s` and then rests, drawn by a producer
    /// whose frame takes `render_s`: (field frames drawn, GPUI frames drawn, pictures shown) over `secs`, and the same
    /// counts at `moving_s` (before the rest).
    struct Run {
        drawn: u64,
        gpui: u64,
        shown: u64,
        at_rest_from: (u64, u64),
    }

    fn simulate(hz: f64, render_s: f64, moving_s: f64, secs: f64) -> Run {
        let base = Instant::now();
        let mut pace = Pace::new(60.0, hz);
        let vsync = 1.0 / hz;
        // GPUI paints PAINT after the display frame starts, and a producer's word reaches it LATENCY after it is sent
        const PAINT: f64 = 2.0 * MS;
        const LATENCY: f64 = 1.0 * MS;
        let mut notified_at: Option<f64> = None;
        let mut paint_at: Option<f64> = None;
        let step = 0.05 * MS;
        let (mut drawn, mut gpui) = (0u64, 0u64);
        let mut want = true; // the wake that starts it moving
        let mut request = false; // GPUI asked the display for its next frame
        let mut notified = false; // the producer asked GPUI for a frame
        let mut busy: Option<(f64, f64)> = None; // (started, finishes)
        let mut next_vsync = 0.0;
        let mut at_rest_from = (0, 0);
        let mut t = 0.0;
        while t < secs {
            let now = at(base, t);
            if let Some((started, finishes)) = busy
                && t >= finishes
            {
                busy = None;
                drawn += 1;
                let moving = started < moving_s;
                if pace.drew(at(base, started), now, moving) {
                    notified_at = Some(t + LATENCY);
                }
                if !moving && at_rest_from == (0, 0) {
                    at_rest_from = (drawn, gpui);
                }
            }
            if t >= next_vsync {
                next_vsync += vsync;
                if notified_at.is_some_and(|n| n <= t) {
                    notified = true;
                    notified_at = None;
                }
                if request || notified {
                    gpui += 1;
                    notified = false;
                    paint_at = Some(t + PAINT);
                }
            }
            if let Some(p) = paint_at
                && t >= p
            {
                paint_at = None;
                let paint = pace.on_paint(now);
                request = paint.request_frame;
                if paint.wake {
                    want = true;
                }
            }
            if busy.is_none() && (want || pace.moving()) {
                let asked = std::mem::take(&mut want);
                if let Some(due) = pace.due(now, asked, false, None) {
                    if due <= now {
                        busy = Some((t, t + render_s));
                    } else {
                        want = asked;
                    }
                }
            }
            t += step;
        }
        Run {
            drawn,
            gpui,
            shown: pace.shown(),
            at_rest_from,
        }
    }

    #[test]
    fn at_60_hz_every_frame_the_field_draws_is_shown_once_at_60_fps() {
        let run = simulate(60.0, 3.0 * MS, 10.0, 2.0);
        let fps = run.drawn as f64 / 2.0;
        assert!((57.0..=61.0).contains(&fps), "field fps {fps}");
        assert!(
            run.gpui <= run.drawn + 2,
            "GPUI frames {} for {} field frames",
            run.gpui,
            run.drawn
        );
        assert!(
            run.shown as f64 >= 0.97 * run.drawn as f64,
            "shown {} of {}",
            run.shown,
            run.drawn
        );
    }

    #[test]
    fn at_120_hz_the_field_holds_max_fps_and_gpui_draws_only_the_frames_that_show_a_new_picture() {
        let run = simulate(120.0, 3.0 * MS, 10.0, 2.0);
        let fps = run.drawn as f64 / 2.0;
        assert!(
            (55.0..=61.0).contains(&fps),
            "field fps {fps} (max_fps 60 on a 120 Hz display)"
        );
        assert!(
            run.gpui <= run.drawn + 2,
            "GPUI frames {} for {} field frames",
            run.gpui,
            run.drawn
        );
        assert!(
            run.shown as f64 >= 0.97 * run.drawn as f64,
            "shown {} of {}",
            run.shown,
            run.drawn
        );
    }

    #[test]
    fn at_144_hz_the_field_stays_at_or_under_max_fps() {
        let run = simulate(144.0, 3.0 * MS, 10.0, 2.0);
        let fps = run.drawn as f64 / 2.0;
        assert!((45.0..=61.0).contains(&fps), "field fps {fps}");
        assert!(
            run.gpui <= run.drawn + 2,
            "GPUI frames {} for {} field frames",
            run.gpui,
            run.drawn
        );
    }

    #[test]
    fn a_slow_frame_still_lands_on_the_next_vsync_rather_than_halving_the_rate() {
        let run = simulate(60.0, 6.0 * MS, 10.0, 2.0);
        let fps = run.drawn as f64 / 2.0;
        assert!(fps >= 50.0, "field fps {fps} with a 6 ms frame");
    }

    #[test]
    fn at_rest_nothing_is_drawn_or_asked_for_after_the_last_picture_is_shown() {
        let run = simulate(120.0, 3.0 * MS, 0.5, 1.5);
        let (drawn, gpui) = run.at_rest_from;
        assert!(drawn > 0, "it moved first");
        assert_eq!(run.drawn, drawn, "no field frame after the rest");
        assert!(
            run.gpui <= gpui + 1,
            "one GPUI frame shows the last picture, then none ({} then {})",
            gpui,
            run.gpui
        );
    }

    #[test]
    fn a_wake_inside_the_cap_is_drawn_at_the_cap_not_lost() {
        let base = Instant::now();
        let mut pace = Pace::new(60.0, 60.0);
        let drew = at(base, 0.0);
        pace.drew(drew, at(base, 3.0 * MS), false);
        let now = at(base, 5.0 * MS);
        let due = pace
            .due(now, true, false, None)
            .expect("a wake is never dropped");
        assert!(
            due >= drew + pace.period && due <= drew + pace.period + Duration::from_millis(1),
            "{due:?}"
        );
    }

    #[test]
    fn a_resize_draws_at_once_and_a_wake_at_time_is_kept() {
        let base = Instant::now();
        let mut pace = Pace::new(60.0, 60.0);
        pace.drew(at(base, 0.0), at(base, 3.0 * MS), false);
        let now = at(base, 4.0 * MS);
        assert_eq!(
            pace.due(now, false, true, None),
            Some(now),
            "a new size draws now"
        );
        let later = at(base, 0.5);
        assert_eq!(
            pace.due(now, false, false, Some(later)),
            Some(later),
            "the scene's own time"
        );
        assert_eq!(
            pace.due(now, false, false, None),
            None,
            "nothing asked: no draw"
        );
    }

    #[test]
    fn shows_are_counted_by_their_interval() {
        // What pins a 30 fps run: shows one display frame late (twice the target) are counted apart
        let base = Instant::now();
        let mut pace = Pace::new(60.0, 60.0);
        let mut t = 0.0;
        for gap in [0.0, 1.0, 1.0, 2.0, 4.0] {
            t += gap / 60.0;
            pace.drew(at(base, t), at(base, t + 0.003), true);
            pace.on_paint(at(base, t + 0.005));
        }
        // the first show has no show before it
        assert_eq!(pace.intervals(), [2, 1, 1]);
    }
}

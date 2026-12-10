//! A line that says something is still on its way (the shimmer placed): a card's "Reading…", drawn with
//! [`crate::text_fx::Pending`] so a soft band of light crosses the words while the wait is young, and the line rests,
//! dim and still, once nothing has come for the shimmer's stall time. Moving says "still asking"; still says "nothing
//! is coming". Library-shaped: an id, words and two inks in, no app types.
//!
//! - **One timer a step, never a frame loop.** The shimmer steps at most 30 times a second ([`Pending::tick_ms`]); a
//!   draw that moves schedules one timer to the next step and nothing else ([`steps_asked`] counts them). Every pending line in a window steps on the same boundaries, so several cards
//!   waiting together bring one draw a step.
//! - **0 frames at rest.** After the stall ([`Pending::stall_ms`], 8 s from the line's first draw) no timer is
//!   scheduled and the line is the dim ink alone, which is what a card's loading line drew before this.
//! - **Reduce Motion** (and a native gate, through [`crate::presence::land_at_once`]) holds that dim line from the
//!   first draw, and so does a host's own setting ([`crate::presence::hold_still`], the kit's one switch for every
//!   timed piece). Without the `presence` feature nothing animates either.
//! - The clock is the fades' ([`crate::presence::hold_clock`] pins it for a gate or a capture); while it is pinned
//!   no timer runs, so a gate's window comes to rest and a capture steps the clock itself.

use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{
    div, App, ElementId, Hsla, IntoElement, ParentElement, Rgba, SharedString, Styled, StyledText,
    Window,
};

use crate::presence;
use crate::text_fx::{highlights, DecodeColors, Pending, TextRuns};

static STEPS: AtomicUsize = AtomicUsize::new(0);

/// Whether a pending line holds its dim still line: Reduce Motion, a gate, or a host's own reduced motion
/// ([`crate::presence::hold_still`]). This module's own `hold_still` went; the fades' switch is the one every timed
/// piece of the kit reads.
pub(crate) fn held_still(cx: &App) -> bool {
    presence::lands_at_once(cx)
}

/// The step timers pending lines have scheduled in this process (a gate counts them across draws at rest).
pub fn steps_asked() -> usize {
    STEPS.load(Ordering::Relaxed)
}

/// One draw of a pending line: what to draw, and how long until the next step (`None`: at rest).
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub frame: TextRuns,
    pub wait_ms: Option<f64>,
}

/// The line `words` at `now_ms`, first drawn at `born_ms`. `still` (Reduce Motion, a gate) or a wait older than the
/// shimmer's stall draws the dim line and asks nothing.
pub fn step(words: &str, now_ms: f64, born_ms: f64, still: bool) -> Step {
    let mut pending = Pending::default();
    pending.still = still || !pending.live(now_ms, born_ms);
    let frame = pending.frame(words, now_ms, true);
    let wait_ms = frame.moving.then(|| pending.next_tick_ms(now_ms).max(1.0));
    Step { frame, wait_ms }
}

/// When a line was first drawn, and whether its next step is already scheduled.
struct Life {
    born_ms: f64,
    ticking: bool,
}

/// Words still on their way, in `dim` with a band of `lit` crossing them.
#[derive(IntoElement)]
pub struct PendingLine {
    id: SharedString,
    words: SharedString,
    dim: Rgba,
    lit: Rgba,
}

impl PendingLine {
    /// `id` keys the line's wait (unique in the window): the stall counts from the first draw under that id, and a
    /// line that stops being drawn forgets it.
    pub fn new(
        id: impl Into<SharedString>,
        words: impl Into<SharedString>,
        dim: Rgba,
        lit: Rgba,
    ) -> PendingLine {
        PendingLine {
            id: id.into(),
            words: words.into(),
            dim,
            lit,
        }
    }
}

impl gpui::RenderOnce for PendingLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = presence::clock_ms();
        let life = window.use_keyed_state(
            ElementId::Name(format!("{}-pending", self.id).into()),
            cx,
            move |_, _| Life {
                born_ms: now,
                ticking: false,
            },
        );
        let (born, ticking) = {
            let life = life.read(cx);
            (life.born_ms, life.ticking)
        };
        let step = step(&self.words, now, born, held_still(cx));
        if let (Some(wait), false, false) = (step.wait_ms, ticking, presence::clock_held()) {
            STEPS.fetch_add(1, Ordering::Relaxed);
            life.update(cx, |life, _| life.ticking = true);
            let life = life.downgrade();
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs_f64(wait / 1000.0))
                    .await;
                life.update(cx, |life, cx| {
                    life.ticking = false;
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        let (dim, lit): (Hsla, Hsla) = (self.dim.into(), self.lit.into());
        let palette = DecodeColors {
            ink: lit,
            scramble: lit,
            landed: lit,
            ghost: dim,
        };
        let runs = highlights(&step.frame, &palette, false);
        div()
            .text_color(self.dim)
            .child(StyledText::new(step.frame.text).with_highlights(runs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_fx::DecodeState;

    const WORDS: &str = "Reading\u{2026}";

    #[test]
    fn a_young_wait_shimmers_and_asks_one_step_within_a_tick() {
        let step = step(WORDS, 1_000.0, 0.0, false);
        assert_eq!(step.frame.text, WORDS);
        assert!(step.frame.moving);
        let wait = step.wait_ms.expect("a step is due");
        assert!(
            wait >= 1.0 && wait <= Pending::default().tick_ms(),
            "{wait}"
        );
        assert!(
            step.frame
                .runs
                .iter()
                .all(|(_, ink)| matches!(ink, DecodeState::Shimmer(_))),
            "{:?}",
            step.frame.runs
        );
    }

    #[test]
    fn the_band_moves_between_steps() {
        let tick = Pending::default().tick_ms();
        let a = step(WORDS, 400.0, 0.0, false).frame;
        let b = step(WORDS, 400.0 + 6.0 * tick, 0.0, false).frame;
        assert_ne!(a.runs, b.runs);
    }

    #[test]
    fn a_stalled_wait_rests_as_the_dim_line_and_asks_nothing() {
        let stall = Pending::default().stall_ms;
        for now in [stall, stall + 1.0, stall * 10.0] {
            let step = step(WORDS, now, 0.0, false);
            assert_eq!(step.wait_ms, None, "at {now}");
            assert!(!step.frame.moving);
            assert_eq!(step.frame.text, WORDS);
            assert!(step
                .frame
                .runs
                .iter()
                .all(|(_, ink)| *ink == DecodeState::Ghost));
        }
        // the last step before the stall still moves, and its wait lands at or past it
        let last = step(WORDS, stall - 1.0, 0.0, false);
        assert!(last.frame.moving && last.wait_ms.is_some());
    }

    #[test]
    fn reduce_motion_holds_the_dim_line_from_the_first_draw() {
        let step = step(WORDS, 0.0, 0.0, true);
        assert_eq!(step.wait_ms, None);
        assert!(step
            .frame
            .runs
            .iter()
            .all(|(_, ink)| *ink == DecodeState::Ghost));
    }

    #[test]
    fn the_wait_counts_from_the_first_draw_not_from_the_clock() {
        let stall = Pending::default().stall_ms;
        // born late on the clock: young at born + 1 s, stalled at born + stall
        assert!(step(WORDS, 50_000.0, 49_000.0, false).frame.moving);
        assert!(!step(WORDS, 49_000.0 + stall, 49_000.0, false).frame.moving);
    }
}

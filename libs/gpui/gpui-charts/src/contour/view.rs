//! The live contour as a GPUI view: a [`Trace`], a [`Variant`] and a clock. It asks GPUI for a frame only while the
//! strip moves ([`Trace::moving`]); with a sample queued ahead of the clock and nothing moving it sets one timer for
//! that sample instead; at rest it asks nothing, so an idle window draws 0 frames. With reduced motion it draws no
//! scroll: one wake when the words settle, and the settled contour then.
//!
//! The dot strip: its picture changes only when a column steps (32 times a second at 640 px and 4 s), so while it moves
//! it asks no frame at the display's rate but one wake at the next column step ([`Trace::next_step`]), and a sample
//! that arrives while it moves waits for that step. (Its unlit board is painted with every frame: a cached child view
//! for it measured slower, 0.280 against 0.202 ms a frame p50 at 3,840 LEDs, same run, `contour_sheet`; the cache's
//! bookkeeping outweighs the quads in gpui-fast 0.1.12.)
//!
//! The clock is the kit's animation clock ([`vulpine_gpui_components::motion_trace::now`], seconds; its time scale slows every age
//! together) or a frozen time a test or a still sets.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{canvas, div, Context, IntoElement, ParentElement, Render, Rgba, Styled, Task, Window};

use super::paint::{board_grid, ContourChart, Feed, LevelLook, Variant, DOTS};
use super::trace::{ContourTune, Sample, Trace};
use crate::chart::chart;
use vulpine_gpui_components::look::DotTune;
use vulpine_gpui_components::motion_trace::TimeSource;
use vulpine_gpui_looks::paint::PaintMode;

/// The contour, live.
pub struct ContourView {
    trace: Trace,
    variant: Variant,
    ink: Rgba,
    ground: Rgba,
    clock: TimeSource,
    reduced: bool,
    feed: Feed,
    dots: DotTune,
    /// A level-only feed's look.
    level: LevelLook,
    /// The one pending wake: its time and its task.
    wake: Option<(f64, Task<()>)>,
    /// The time the last render planned to wake at (a frozen clock plans and sets no timer).
    planned: Option<f64>,
    frames_asked: u64,
    name: String,
    /// The box's width at the last paint (px), for the dot strip's columns; 0 before the first paint.
    width: Rc<Cell<f32>>,
}

impl ContourView {
    pub fn new(variant: Variant, ground: Rgba) -> ContourView {
        ContourView {
            trace: Trace::new(ContourTune::DEFAULT),
            variant,
            ink: variant.default_ink(),
            ground,
            clock: TimeSource::Live,
            reduced: false,
            feed: Feed::PitchAndLevel,
            dots: DOTS,
            level: LevelLook::default(),
            wake: None,
            planned: None,
            frames_asked: 0,
            name: format!("Voice contour, {}", variant.word()),
            width: Rc::new(Cell::new(0.0)),
        }
    }

    pub fn with_tune(mut self, tune: ContourTune) -> Self {
        self.trace = Trace::new(tune);
        self
    }

    pub fn with_ink(mut self, ink: Rgba) -> Self {
        self.ink = ink;
        self
    }

    pub fn with_clock(mut self, clock: TimeSource) -> Self {
        self.clock = clock;
        self
    }

    pub fn with_reduced_motion(mut self, reduced: bool) -> Self {
        self.reduced = reduced;
        self
    }

    /// What the samples carry: [`Feed::LevelOnly`] for a level meter with no pitch tracker behind it.
    pub fn with_feed(mut self, feed: Feed) -> Self {
        self.feed = feed;
        self
    }

    /// The dot strip's LEDs (a smaller board for a small box).
    pub fn with_dots(mut self, dots: DotTune) -> Self {
        self.dots = dots;
        self
    }

    /// How a level-only feed is drawn (its form, its board, its columns).
    pub fn with_level(mut self, level: LevelLook) -> Self {
        self.level = level;
        self
    }

    /// A level-only feed's look, changed live (a form picked).
    pub fn set_level(&mut self, level: LevelLook, cx: &mut Context<Self>) {
        if self.level != level {
            self.level = level;
            cx.notify();
        }
    }

    pub fn variant(&self) -> Variant {
        self.variant
    }

    pub fn feed(&self) -> Feed {
        self.feed
    }

    pub fn trace(&self) -> &Trace {
        &self.trace
    }

    /// The time the view draws at.
    pub fn now(&self) -> f64 {
        self.clock.now()
    }

    /// Frames this view has asked GPUI for (a probe's counter).
    pub fn frames_asked(&self) -> u64 {
        self.frames_asked
    }

    /// Whether a timer is pending.
    pub fn waiting(&self) -> bool {
        self.wake.is_some()
    }

    /// The time the last render planned to wake at, on this view's clock (with a frozen clock no timer is set).
    pub fn planned_wake(&self) -> Option<f64> {
        self.planned
    }

    pub fn set_variant(&mut self, variant: Variant, cx: &mut Context<Self>) {
        self.variant = variant;
        self.name = format!("Voice contour, {}", variant.word());
        cx.notify();
    }

    pub fn set_ink(&mut self, ink: Rgba, cx: &mut Context<Self>) {
        self.ink = ink;
        cx.notify();
    }

    pub fn set_clock(&mut self, clock: TimeSource, cx: &mut Context<Self>) {
        self.clock = clock;
        cx.notify();
    }

    pub fn set_reduced_motion(&mut self, reduced: bool, cx: &mut Context<Self>) {
        self.reduced = reduced;
        cx.notify();
    }

    /// Forgets every sample (the strip goes dark), asking one frame when there was something to forget.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        if !self.trace.is_empty() {
            self.trace.clear();
            self.wake = None;
            cx.notify();
        }
    }

    /// The dot strip's column width in strip seconds at the last painted width, if it was painted.
    fn column_dt(&self) -> Option<f64> {
        let (cols, ..) = board_grid(&self.dots, self.width.get(), self.dots.pitch * 2.0)?;
        Some(self.trace.tune().span / cols as f64)
    }

    /// Whether this view steps by columns (the dot strip, in motion, its width known).
    fn steps(&self) -> bool {
        self.variant == Variant::Dots && !self.reduced && self.column_dt().is_some()
    }

    /// One reading as it arrives. With motion on, the view redraws (the dot strip: at once from rest, else at its next
    /// column step); with reduced motion it waits for the settle.
    pub fn push(&mut self, sample: Sample, cx: &mut Context<Self>) {
        let was_moving = self.trace.moving(self.now());
        if self.trace.push(sample) && !self.reduced && !(self.steps() && was_moving) {
            cx.notify();
        }
    }

    /// Clears the trace and queues `samples` (times from 0) to play from now, as a tracker would report them.
    pub fn play(&mut self, samples: &[Sample], cx: &mut Context<Self>) {
        let t0 = self.now();
        self.trace.clear();
        for s in samples {
            self.trace.push(Sample { t: t0 + s.t, ..*s });
        }
        self.wake = None;
        cx.notify();
    }

    /// Clears the trace and loads `samples` (times from 0) as already heard, the clock frozen at `at` s after the
    /// first: a still.
    pub fn freeze_at(&mut self, samples: &[Sample], at: f64, cx: &mut Context<Self>) {
        self.trace.clear();
        for s in samples {
            self.trace.push(*s);
        }
        self.clock = TimeSource::Fixed(at);
        self.wake = None;
        cx.notify();
    }

    /// The contour's point in words: the newest pitch and level, or that it rests. Rates and numbers only.
    fn says(&self, now: f64) -> String {
        let level_only = self.feed == Feed::LevelOnly;
        match self.trace.seen(now) {
            None => "no voice".into(),
            Some(_) if level_only && !self.trace.moving(now) => "resting, level only".into(),
            Some(p) if level_only => format!("level {:.0}%, pitch not tracked", p.level * 100.0),
            Some(p) if !self.trace.moving(now) => match p.pitch_hz {
                Some(hz) => format!("resting, last pitch {hz:.0} Hz"),
                None => "resting".into(),
            },
            Some(p) => match p.pitch_hz {
                Some(hz) => format!("pitch {hz:.0} Hz, level {:.0}%", p.level * 100.0),
                None => format!("unvoiced, level {:.0}%", p.level * 100.0),
            },
        }
    }

    /// Sets the one wake for `at` (s on this view's clock), unless it is already set. A frozen clock only plans it.
    fn wake_at(&mut self, at: f64, now: f64, cx: &mut Context<Self>) {
        self.planned = Some(at);
        if !matches!(self.clock, TimeSource::Live) {
            self.wake = None;
            return;
        }
        if self.wake.as_ref().is_some_and(|(t, _)| *t == at) {
            return;
        }
        let scale = vulpine_gpui_components::motion_trace::time_scale().max(0.01);
        let delay = Duration::from_secs_f64(((at - now) / scale).max(0.0) + 0.002);
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |view, cx| {
                view.wake = None;
                cx.notify();
            });
        });
        self.wake = Some((at, task));
    }
}

impl Render for ContourView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self.now();
        let moving = self.trace.moving(now);
        self.planned = None;
        if moving && self.steps() {
            // The dot strip: one wake at the next column step, no frame at the display's rate.
            match self
                .column_dt()
                .and_then(|dt| self.trace.next_step(now, dt))
            {
                Some(at) => self.wake_at(at, now, cx),
                None => self.wake = None,
            }
        } else if moving && !self.reduced {
            self.wake = None;
            self.frames_asked += 1;
            window.request_animation_frame();
        } else {
            let next = if moving {
                self.trace.settles_at(now)
            } else {
                self.trace.next_after(now)
            };
            match next {
                Some(at) => self.wake_at(at, now, cx),
                None => self.wake = None,
            }
        }
        let frame = self.trace.frame(now);
        let says = self.says(now);
        let contour = ContourChart::new(frame, self.variant, self.ink, self.ground)
            .with_feed(self.feed)
            .with_dots(self.dots)
            .with_level(self.level);
        let root = div().size_full().relative();
        let width = self.width.clone();
        root.child(
            div().absolute().inset_0().child(
                chart(
                    ("voice-contour", self.variant as usize),
                    self.name.clone(),
                    says,
                    PaintMode::Flat,
                    contour,
                )
                .size_full(),
            ),
        )
        // The box's width, for the next render's column step (a box that resizes draws at once, so one stale step).
        .child(
            canvas(
                move |bounds, _, _| width.set(f32::from(bounds.size.width)),
                |_, (), _, _| {},
            )
            .absolute()
            .inset_0(),
        )
    }
}

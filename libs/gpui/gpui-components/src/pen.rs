//! A single pen on the host's playback clock. No wall clock, task or
//! synthesis call here. A late timing update changes only unstarted ink.
//!
//! Scheduler adapted from OpenClicky `draw-stage/stage.js`, MIT.
//! Copyright (c) 2026 Prasanth Sasikumar and OpenClicky contributors.
//! See LICENSE-openclicky.txt. No script evaluation or remote assets.

mod drawing;
use drawing::Prepared;
pub use drawing::{BrushStroke, InkShape};
use gpui::{App, Bounds, ContentMask, Pixels, Window};
use vulpine_gpui_motion::Wake;

/// A defensive ceiling independent of the script host's instruction budget.
pub const MARK_LIMIT: usize = 2_000;
const LEAD: f64 = 0.08;
const TAIL: f64 = 0.12;
const LIFT: f64 = 0.04;
const FASTEST: f64 = 0.35;

/// A spoken line in seconds on the same time base as `release`.
/// The host supplies only lines whose starts are known.
#[derive(Clone, Copy, Debug)]
pub struct LineTiming {
    start: f64,
    end: f64,
    open: bool,
}

impl LineTiming {
    pub fn measured(start: f64, end: f64) -> Self {
        Self {
            start,
            end,
            open: false,
        }
    }

    /// The first packet has played but the final length is pending.
    pub fn open(start: f64, words: usize) -> Self {
        Self {
            start,
            end: start + (words as f64 / 2.6).max(0.8),
            open: true,
        }
    }

    fn valid(self) -> bool {
        self.start.is_finite() && self.end.is_finite() && self.start >= 0. && self.end >= self.start
    }
}

/// One mark at its natural speed. `None` is a deliberate silent stroke,
/// not a substitute for a missing line.
#[derive(Clone, Copy, Debug)]
pub struct StrokeTime {
    pub line: Option<usize>,
    pub seconds: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Release {
    pub start: f64,
    pub seconds: f64,
}

/// Take the as-yet-unreleased suffix. Stamp only marks due at this tick;
/// never backdate a stroke after a missed tick. A single pen and a positive
/// lift mean at most one release, even when the preceding line ran long.
pub fn release(
    lines: &[LineTiming],
    items: &[StrokeTime],
    now: f64,
    pen_free: f64,
) -> (Vec<Release>, f64) {
    let waiting = (Vec::new(), pen_free);
    let Some(first) = items.first() else {
        return waiting;
    };
    if !now.is_finite()
        || now < 0.
        || !pen_free.is_finite()
        || now + 1e-9 < pen_free
        || !first.seconds.is_finite()
        || first.seconds <= 0.
    {
        return waiting;
    }
    let factor = if let Some(index) = first.line {
        let Some(&line) = lines.get(index) else {
            return waiting;
        };
        if !line.valid() || now + 1e-9 < line.start + LEAD {
            return waiting;
        }
        let remaining: f64 = items
            .iter()
            .take_while(|item| item.line == first.line)
            .map(|item| item.seconds)
            .sum();
        if !remaining.is_finite() || remaining <= 0. {
            return waiting;
        }
        let available = line.end - TAIL - now;
        if available <= 0.05 {
            FASTEST
        } else {
            (available / remaining).clamp(FASTEST, if line.open { 1.3 } else { 2. })
        }
    } else {
        1.
    };
    let seconds = first.seconds * factor;
    let next = now + seconds + LIFT;
    if !next.is_finite() {
        return waiting;
    }
    (
        vec![Release {
            start: now,
            seconds,
        }],
        next,
    )
}

/// One spoken line with its marks, in paint order.
pub struct SpokenBeat {
    pub say: String,
    pub marks: Vec<BrushStroke>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Playing,
    Interrupted,
    Complete,
}

/// Retained geometry on the caller's clock. There is never more than
/// one wet stroke, so a tick changes only the tip of the drawing.
pub struct DrawingScore {
    captions: Vec<String>,
    marks: Vec<Prepared>,
    items: Vec<StrokeTime>,
    started: usize,
    last: Option<Release>,
    free: f64,
    now: f64,
    state: State,
}

impl DrawingScore {
    /// Validate the entire drawing first: never display half an invalid
    /// instruction or let a malformed later line change the earlier fit.
    pub fn new(beats: Vec<SpokenBeat>) -> Result<Self, &'static str> {
        if beats.is_empty() || beats.len() > MARK_LIMIT {
            return Err("invalid line count");
        }
        let mut captions = Vec::with_capacity(beats.len());
        let mut marks = Vec::new();
        let mut items = Vec::new();
        let mut remaining = 32_768;
        for (index, beat) in beats.into_iter().enumerate() {
            if beat.say.trim().is_empty()
                || beat.say.len() > 2048
                || beat.say.contains(char::is_control)
            {
                return Err("invalid caption");
            }
            if beat.marks.len() > MARK_LIMIT - marks.len() {
                return Err("too many pen marks");
            }
            captions.push(beat.say);
            for stroke in beat.marks {
                let prepared = Prepared::new(stroke, &mut remaining)?;
                items.push(StrokeTime {
                    line: Some(index),
                    seconds: prepared.seconds(),
                });
                marks.push(prepared);
            }
        }
        if marks.is_empty() {
            return Err("empty drawing");
        }
        Ok(Self {
            captions,
            marks,
            items,
            started: 0,
            last: None,
            free: 0.,
            now: 0.,
            state: State::Playing,
        })
    }

    pub fn captions(&self) -> &[String] {
        &self.captions
    }

    /// Only feed actual playout positions for a narrated drawing. A host
    /// driven by meter messages need not schedule any display callbacks.
    /// `Wake::At` is in playback seconds, not a wall-clock deadline.
    pub fn advance(&mut self, lines: &[LineTiming], now: f64) -> Wake {
        if self.state != State::Playing || !now.is_finite() || now < self.now {
            return Wake::Idle;
        }
        self.now = now;
        let (due, next) = release(lines, &self.items[self.started..], now, self.free);
        if let Some(&stamp) = due.first() {
            self.started += 1;
            self.last = Some(stamp);
            self.free = next;
        }
        if self.last.is_some_and(|s| now < s.start + s.seconds) {
            return Wake::Frame;
        }
        let Some(item) = self.items.get(self.started) else {
            self.settle();
            return Wake::Idle;
        };
        let Some(&line) = item.line.and_then(|i| lines.get(i)).filter(|l| l.valid()) else {
            return Wake::Idle;
        };
        Wake::At(self.free.max(line.start + LEAD))
    }

    /// Barge-in leaves the last contour in place but turns the nib off.
    pub fn interrupt(&mut self) {
        if self.state == State::Playing {
            self.state = State::Interrupted;
        }
    }

    /// Reduced motion and the static fallback show all geometry at once.
    pub fn settle(&mut self) {
        self.state = State::Complete;
        self.started = self.marks.len();
        self.last = None;
    }

    pub fn progress(&self, index: usize) -> f32 {
        if index >= self.started {
            return 0.;
        }
        if index + 1 == self.started
            && let Some(stamp) = self.last
        {
            // Tangent speed peaks in transit and eases down at the detail.
            let t = ((self.now - stamp.start) / stamp.seconds).clamp(0., 1.) as f32;
            return t * t * (3. - 2. * t);
        }
        1.
    }

    /// Native points relative to the top left of the clipped illustration.
    /// The caption and accessible description belong to the host.
    pub fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        self.paint_scaled(bounds, 1., window, cx);
    }

    /// Preview a silent illustration without consuming the score. A late
    /// observer can bind to the first audible phrase without a second draw
    /// program or a second copy of its geometry.
    pub fn paint_still(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for mark in &self.marks {
                mark.paint(bounds.origin, 1., 1., false, window, cx);
            }
        });
    }

    /// Fit a fixed design to the host's changing scale without rescheduling
    /// any marks. Stroke length and timing stay in the original design units.
    pub fn paint_scaled(
        &self,
        bounds: Bounds<Pixels>,
        scale: f32,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !scale.is_finite() || scale <= 0. || scale > 16. {
            return;
        }
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for (i, mark) in self.marks[..self.started].iter().enumerate() {
                mark.paint(
                    bounds.origin,
                    scale,
                    self.progress(i),
                    self.state == State::Playing,
                    window,
                    cx,
                );
            }
        });
    }
}

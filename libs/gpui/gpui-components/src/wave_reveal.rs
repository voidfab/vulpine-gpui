//! A window opening as the wave's ring, and closing back into it: the wave (`vulpine_gpui_motion::wavefront`, after
//! Libraries.dev distortion-waves, MIT, Copyright (c) 2026 Jakub Antalik; `LICENSE-distortion-waves` beside this crate)
//! drawn by [`crate::wave_stage`]'s painter with one page nothing at all: the desktop.
//!
//! ```ignore
//! let mut reveal = Reveal::new(Style::pane(Way::Center));
//! reveal.open(source, reduce_motion);                     // the window is ordered in where it shows
//! // each frame, with the pane drawn as it is now:
//! if let Some(frame) = reveal.frame(now, (pane_w, pane_h)) {
//!     window.request_animation_frame();
//!     pane.child(frame.layer());
//! }
//! reveal.close(source, reduce_motion);                    // ... and once `take_closed` says so, ordered out
//! ```
//!
//! - **Nothing to wait on.** An opening copies no page left: its first frame draws the pane live, under a front that
//!   has not yet left the source, so a window's first frame is never held back for a capture. Ahead of the front the
//!   pane is clear (the desktop shows); behind it the pane as drawn; the colour, the rim and the sparks ride the front.
//! - **A closing is the opening run backwards** (the front closes from beyond the far corner onto the source, quicker),
//!   over the pane as drawn live; when it has played [`Reveal::take_closed`] says so once and the host hides the window.
//! - **Turned round mid-way, it carries on from where it is.** The front is a pure function of progress, so a close
//!   asked while the window opens starts at the progress on screen (and an open during a close likewise): no jump.
//! - **The pointer** waits until an opening's front has crossed the pane, and through the whole of a closing (what is
//!   seen is not where it is hit); Reduce Motion's fade never holds it.
//! - **0 frames at rest:** [`Reveal::frame`] answers none once a run has played.
//! - **Reduce Motion: a plain fade**, 0.3 s, in or out.
//!
//! Library-shaped: a source rectangle and a pane size in, a layer out; no vulpine type.

use gpui::AnyElement;
use vulpine_gpui_motion::wavefront::{sparks, Front, Rect, Spark, Style};

use crate::wave_stage::{layer_of, Empty, Shot, FADE};

#[path = "beacon_flight.rs"]
mod beacon_flight;
pub use beacon_flight::BeaconFlight;

/// Which way a run goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Toward {
    /// Out of the source: the pane appears.
    Open,
    /// Back into the source: the pane goes.
    Close,
}

/// Window choreography on the reveal's own reversible clock. The halo hands
/// off to a widening shell, then the shell hands off to the live pane. No
/// second timer and no separate close path to get out of sync on a reversal.
#[derive(Clone, Copy, Debug)]
pub struct WindowHandoff {
    pub shell: Rect,
    pub beacon: f32,
    pub bridge: f32,
    pub content: f32,
}

impl WindowHandoff {
    pub fn at(source: Rect, pane: Rect, progress: f64, reduced: bool) -> Self {
        use vulpine_gpui_motion::wavefront::smooth;
        if reduced {
            return Self {
                shell: pane,
                beacon: 1. - progress as f32,
                bridge: 0.,
                content: 1.,
            };
        }
        let width = smooth(0.04, 0.69, progress);
        let height = smooth(0.14, 0.73, progress);
        let blend = |a, b, k| a + (b - a) * k;
        Self {
            shell: Rect::new(
                blend(source.x, pane.x, width),
                blend(source.y, pane.y, height),
                blend(source.w, pane.w, width),
                blend(source.h, pane.h, height),
            ),
            beacon: 1. - smooth(0.04, 0.48, progress) as f32,
            bridge: (smooth(0., 0.23, progress) * (1. - smooth(0.48, 0.82, progress))) as f32,
            content: smooth(0.11, 0.52, progress) as f32,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    toward: Toward,
    fade: bool,
    source: Rect,
    /// Seconds of the run already played when it started (a run turned round mid-way starts where the other was).
    offset: f64,
    /// When its first frame was drawn (its clock starts there).
    started: Option<f64>,
}

/// One frame of a run.
#[derive(Clone, Debug)]
pub struct RevealFrame {
    pub shot: Shot,
    /// The sparks over the pane, pt (none in the fade).
    pub sparks: Vec<Spark>,
    /// The front (none in the fade).
    pub front: Option<Front>,
    pub toward: Toward,
    /// How much of the pane shows, 0 to 1: the wave's progress (an opening's 0 is nothing yet, 1 all of it).
    pub progress: f64,
}

impl RevealFrame {
    /// Whether the layer takes the pointer: until an opening's front has crossed the pane, and through a closing.
    pub fn blocks_input(&self) -> bool {
        if self.front.is_none() {
            return false;
        }
        match self.toward {
            Toward::Close => true,
            Toward::Open => self.front.is_none_or(|f| !f.has_cleared),
        }
    }

    /// The layer the host lays over the pane (absolutely, over its whole bounds, after everything else it draws).
    pub fn layer(&self) -> AnyElement {
        layer_of(&self.shot, &self.sparks, self.blocks_input())
    }
}

/// The clock of a pane that opens out of a source and closes back into it.
#[derive(Clone, Debug)]
pub struct Reveal {
    style: Style,
    run: Option<Run>,
    /// The last frame's run and progress (a run turned round mid-way starts from it).
    last: Option<(Toward, bool, f64)>,
    closed: bool,
}

impl Reveal {
    pub fn new(style: Style) -> Self {
        Reveal {
            style,
            run: None,
            last: None,
            closed: false,
        }
    }

    pub fn style(&self) -> &Style {
        &self.style
    }

    /// The pane opens out of `source` (pt, in the pane's frame; it may lie outside the pane) from the next frame.
    /// `reduced`: Reduce Motion's fade.
    pub fn open(&mut self, source: Rect, reduced: bool) {
        self.begin(Toward::Open, source, reduced);
    }

    /// The pane closes back into `source` from the next frame.
    pub fn close(&mut self, source: Rect, reduced: bool) {
        self.begin(Toward::Close, source, reduced);
    }

    fn begin(&mut self, toward: Toward, source: Rect, fade: bool) {
        // Turned round mid-way: start where the run on screen is (its last frame's progress). A run turned round before
        // its first frame showed nothing of its own yet: the pane is where that run started, nothing for an opening,
        // whole for a closing.
        let shown = match (self.run, self.last) {
            (Some(_), Some((_, was_fade, progress))) if was_fade == fade => Some(progress),
            (Some(run), None) => Some(match run.toward {
                Toward::Open => 0.0,
                Toward::Close => 1.0,
            }),
            _ => None,
        };
        let offset = shown.map_or(0.0, |p| self.elapsed_at(toward, fade, p));
        self.closed = false;
        self.run = Some(Run {
            toward,
            fade,
            source,
            offset,
            started: None,
        });
    }

    /// Ends a run at once (an opening shown whole, a closing gone: the host hides the pane itself).
    pub fn stop(&mut self) {
        self.run = None;
        self.last = None;
    }

    /// Whether a run is in flight (the host asks for a frame).
    pub fn moving(&self) -> bool {
        self.run.is_some()
    }

    /// Which way the run in flight goes.
    pub fn toward(&self) -> Option<Toward> {
        self.run.map(|r| r.toward)
    }

    /// Once, after a closing has played: the host hides the pane now.
    pub fn take_closed(&mut self) -> bool {
        std::mem::take(&mut self.closed)
    }

    /// How long a run takes, seconds: an opening the style's whole wave, a closing that wave quicker by its return
    /// speed, the fade 0.3 s.
    pub fn duration(&self, toward: Toward, fade: bool) -> f64 {
        match (fade, toward) {
            (true, _) => FADE,
            (false, Toward::Open) => self.style.duration(),
            (false, Toward::Close) => self.style.duration() / self.style.return_speed.max(0.1),
        }
    }

    /// How much of the pane shows `elapsed` seconds into a run (the wave's progress; the fade's share).
    pub fn progress(&self, toward: Toward, fade: bool, elapsed: f64) -> f64 {
        let x = (elapsed / self.duration(toward, fade)).clamp(0.0, 1.0);
        match (fade, toward) {
            (true, Toward::Open) | (false, Toward::Open) => x,
            (true, Toward::Close) => 1.0 - x,
            (false, Toward::Close) => 1.0 - self.style.easing.apply(x),
        }
    }

    /// The seconds into a run at which it shows `progress` (the inverse of [`Reveal::progress`]).
    fn elapsed_at(&self, toward: Toward, fade: bool, progress: f64) -> f64 {
        let d = self.duration(toward, fade);
        let p = progress.clamp(0.0, 1.0);
        // The far ends exactly: the easing reaches 1 in floating point before x does, so a bisection would stop short.
        match toward {
            Toward::Close if p <= 0.0 => return d,
            Toward::Open if p >= 1.0 => return d,
            _ => {}
        }
        let x = match (fade, toward) {
            (_, Toward::Open) => p,
            (true, Toward::Close) => 1.0 - p,
            (false, Toward::Close) => {
                // 1 - ease(x) falls as x rises: bisect for it.
                let (mut lo, mut hi) = (0.0f64, 1.0f64);
                for _ in 0..48 {
                    let mid = (lo + hi) / 2.0;
                    if 1.0 - self.style.easing.apply(mid) > p {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                (lo + hi) / 2.0
            }
        };
        x * d
    }

    /// The frame at `now` (seconds) for a pane of `size` (pt): none at rest. The first frame of a run starts its clock.
    pub fn frame(&mut self, now: f64, size: (f32, f32)) -> Option<RevealFrame> {
        let run = self.run.as_mut()?;
        let started = *run.started.get_or_insert(now);
        let run = *run;
        let elapsed = run.offset + (now - started).max(0.0);
        // (a hair short counts as over: a run turned round at its far end starts there, not one frame before it)
        if elapsed >= self.duration(run.toward, run.fade) - 1e-6 {
            self.run = None;
            self.last = None;
            self.closed = run.toward == Toward::Close;
            return None;
        }
        let progress = self.progress(run.toward, run.fade, elapsed);
        self.last = Some((run.toward, run.fade, progress));
        let empty = match run.toward {
            Toward::Open => Empty::Left,
            Toward::Close => Empty::Come,
        };
        if run.fade {
            return Some(RevealFrame {
                shot: Shot::fade_reveal(progress as f32, empty),
                sparks: Vec::new(),
                front: None,
                toward: run.toward,
                progress,
            });
        }
        let pane = (f64::from(size.0), f64::from(size.1));
        let front = Front::at(progress, run.source, pane, &self.style, None);
        Some(RevealFrame {
            shot: Shot::reveal(&front, &self.style, empty),
            sparks: sparks(&front, run.source, &self.style).collect(),
            front: Some(front),
            toward: run.toward,
            progress,
        })
    }
}

#[cfg(test)]
#[path = "wave_reveal_tests.rs"]
mod tests;

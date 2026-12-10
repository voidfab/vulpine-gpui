//! A box that grows out of an anchor box and folds back into it on one spring (the Glyph's settings sheet unfolding out
//! of the face it is the settings of). No toolkit: the host reads [`Unfold::frame`] in each frame it draws, asks for
//! another while [`Unfold::needs_frame`] says so, and for nothing once it rests.
//!
//! - One spring carries the whole motion: its progress 0..1 places every edge, the corner radius and the content's
//!   opacity, so nothing can run ahead of anything else, and a press mid-motion retargets it with its velocity
//!   handed over (no jump; it turns once and heads back).
//! - Critically damped ([`Unfold::config`]): no bounce past the sheet or into the face, 95 % of the way in about
//!   0.27 s, at rest (within a fifth of a point of the end) in about 0.6 s. The progress is held to 0..1, so a turned
//!   motion never draws the box smaller than its anchor.
//! - The spring is in closed form: the same moment is the same frame at 60, 120 or 144 Hz or after a stall.
//! - Reduce Motion lands at once (no frame asked); turned on mid-motion, it lands where the motion was heading.

use crate::spring::{Spring, SpringConfig};

/// A box: `[x, y, width, height]`, in any one coordinate system (the host's).
pub type Rect = [f64; 4];

/// Where the box stands in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnfoldFrame {
    pub rect: Rect,
    /// The corner radius.
    pub radius: f64,
    /// The content's opacity, 0..1.
    pub content: f64,
    /// 0 folded into the anchor, 1 grown full.
    pub progress: f64,
}

/// The two ends: the anchor the box grows out of and the box grown full, each with its corner radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ends {
    pub anchor: Rect,
    pub anchor_radius: f64,
    pub full: Rect,
    pub full_radius: f64,
}

impl Ends {
    /// The longest way any edge (or the corner radius) travels, in the rect's units.
    pub fn travel(&self) -> f64 {
        let (a, f) = (self.anchor, self.full);
        [
            (f[0] - a[0]).abs(),
            (f[1] - a[1]).abs(),
            (f[0] + f[2] - a[0] - a[2]).abs(),
            (f[1] + f[3] - a[1] - a[3]).abs(),
            (self.full_radius - self.anchor_radius).abs(),
        ]
        .into_iter()
        .fold(0.0, f64::max)
    }
}

/// How close to its end the motion rests, in the rect's units (a fifth of a point: under any snap a viewer sees).
pub const REST_UNITS: f64 = 0.2;
/// ...and how slowly it then moves, units a second.
pub const REST_SPEED_UNITS: f64 = 6.0;

/// The grow-and-fold.
#[derive(Clone, Debug)]
pub struct Unfold {
    ends: Ends,
    /// The motion while it moves; `None` at rest on `target`.
    spring: Option<Spring>,
    target: f64,
    reduce_motion: bool,
}

impl Unfold {
    /// The spring's feel: a 0.36 s response, critically damped (no bounce past the sheet or into the face).
    pub fn config() -> SpringConfig {
        SpringConfig::from_response(0.36, 1.0)
    }

    /// Folded into the anchor, at rest.
    pub fn new(ends: Ends, reduce_motion: bool) -> Unfold {
        Unfold {
            ends,
            spring: None,
            target: 0.0,
            reduce_motion,
        }
    }

    pub fn ends(&self) -> Ends {
        self.ends
    }

    pub fn reduce_motion(&self) -> bool {
        self.reduce_motion
    }

    /// Reduce Motion on or off; turned on mid-motion, the box lands where it was heading at once.
    pub fn set_reduce_motion(&mut self, on: bool, _now: f64) {
        self.reduce_motion = on;
        if on {
            self.spring = None;
        }
    }

    /// Grow toward full from wherever it stands.
    pub fn open(&mut self, now: f64) {
        self.head(1.0, now);
    }

    /// Fold toward the anchor from wherever it stands.
    pub fn close(&mut self, now: f64) {
        self.head(0.0, now);
    }

    /// Open when folding or folded, close when growing or open; answers whether it now opens.
    pub fn toggle(&mut self, now: f64) -> bool {
        if self.opening() {
            self.close(now);
            false
        } else {
            self.open(now);
            true
        }
    }

    /// Heading open (growing or grown).
    pub fn opening(&self) -> bool {
        self.target >= 1.0
    }

    fn progress(&self, now: f64) -> f64 {
        self.spring
            .as_ref()
            .map_or(self.target, |s| s.position(now))
    }

    fn head(&mut self, target: f64, now: f64) {
        let (from, velocity) = match &self.spring {
            Some(s) => (s.position(now), s.velocity(now)),
            None => (self.target, 0.0),
        };
        self.target = target;
        if self.reduce_motion || (from == target && velocity == 0.0) {
            self.spring = None;
            return;
        }
        let travel = self.ends.travel().max(1.0);
        let config = Unfold::config().with_rest(REST_UNITS / travel, REST_SPEED_UNITS / travel);
        self.spring = Some(Spring::new(from, target, velocity, config, now));
    }

    /// The frame at `now`.
    pub fn frame(&self, now: f64) -> UnfoldFrame {
        at(&self.ends, self.progress(now))
    }

    /// Moves the motion on to `now`: once its spring rests, the box lands exactly on its end. Answers whether it
    /// still moves.
    pub fn step(&mut self, now: f64) -> bool {
        if self.spring.as_ref().is_some_and(|s| s.is_settled(now)) {
            self.spring = None;
        }
        self.spring.is_some()
    }

    /// Whether a frame drawn after `now` would differ.
    pub fn needs_frame(&self, now: f64) -> bool {
        self.spring.as_ref().is_some_and(|s| !s.is_settled(now))
    }

    /// Folded into the anchor and at rest: the host may take the box off screen.
    pub fn folded(&self, now: f64) -> bool {
        !self.opening() && !self.needs_frame(now)
    }
}

/// The frame at `progress` (held to 0..1).
pub fn at(ends: &Ends, progress: f64) -> UnfoldFrame {
    let p = progress.clamp(0.0, 1.0);
    let lerp = |a: f64, b: f64| a + (b - a) * p;
    let (a, f) = (ends.anchor, ends.full);
    // The ends exactly, not a lerp's rounding of them.
    let end = |rect: Rect, radius: f64| UnfoldFrame {
        rect,
        radius,
        content: content(p),
        progress: p,
    };
    if p <= 0.0 {
        return end(a, ends.anchor_radius);
    }
    if p >= 1.0 {
        return end(f, ends.full_radius);
    }
    let left = lerp(a[0], f[0]);
    let top = lerp(a[1], f[1]);
    let right = lerp(a[0] + a[2], f[0] + f[2]);
    let bottom = lerp(a[1] + a[3], f[1] + f[3]);
    UnfoldFrame {
        rect: [left, top, right - left, bottom - top],
        radius: lerp(ends.anchor_radius, ends.full_radius),
        content: content(p),
        progress: p,
    }
}

/// The content's opacity at `progress`: none until the box is past [`CONTENT_FROM`] of its way, then a smoothstep.
pub fn content(progress: f64) -> f64 {
    let t = ((progress - CONTENT_FROM) / (1.0 - CONTENT_FROM)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where the content starts to show, as a share of the way.
pub const CONTENT_FROM: f64 = 0.3;

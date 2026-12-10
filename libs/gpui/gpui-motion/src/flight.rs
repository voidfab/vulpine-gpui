//! Flight: a shared element's flight. A card flies from the seat it was drawn in to the seat it will be drawn in, so
//! the eye connects the two places; both ends are measured, so at each end it lies exactly over the real one and
//! nothing seems to jump. Its chrome (a pill, a shadow) shows only in the air, the seat it lands on comes up only as it
//! lands, then that seat glows once. It ends like every motion here: nothing is left drawn and nothing asks for a frame
//! ([`Flight::needs_frame`]).
//!
//! After fibo's sidebar flight (`chrome`, `landed`, `rest`, `glow` and their 420 / 600 / 70 / 30 ms; MIT, Copyright (c)
//! 2026 Fibo (formerly Mooring) Contributors; the notice in `LICENSE-fibo` beside this crate), re-derived as pure maths
//! over rects and seconds; the seats registry that measures the two ends in paint is `vulpine_gpui_charts::seats`.

/// A box: its top-left corner and its size, in the host's units (points).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    /// `self` turned `t` of the way to `to`.
    pub fn lerp(&self, to: &Rect, t: f64) -> Rect {
        let l = |a: f64, b: f64| a + (b - a) * t;
        Rect::new(
            l(self.x, to.x),
            l(self.y, to.y),
            l(self.w, to.w),
            l(self.h, to.h),
        )
    }
}

/// How long the flight itself takes.
pub const FLY_SECS: f64 = 0.42;
/// How long the landing glow takes to fade.
pub const GLOW_SECS: f64 = 0.6;
/// The chrome shows and goes over this much of each end of the flight.
pub const FADE_SECS: f64 = 0.07;
/// How long the seat it lands on takes to come up: short, as the two would read double.
pub const COME_UP_SECS: f64 = 0.03;

fn part(elapsed: f64, span: f64) -> f64 {
    if span <= 0.0 {
        return if elapsed >= 0.0 { 1.0 } else { 0.0 };
    }
    (elapsed / span).clamp(0.0, 1.0)
}

fn ease_in_out(t: f64) -> f64 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (2.0 - 2.0 * t).powi(3) / 2.0
    }
}

fn ease_out(t: f64) -> f64 {
    1.0 - (1.0 - t).powi(3)
}

/// One flight from a seat to another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    from: Rect,
    to: Rect,
    start: f64,
    fly: f64,
    glow: bool,
    reduced: bool,
}

impl Flight {
    /// A flight from `from` to `to` starting at `start` (seconds, the caller's clock).
    pub fn new(from: Rect, to: Rect, start: f64) -> Flight {
        Flight {
            from,
            to,
            start,
            fly: FLY_SECS,
            glow: true,
            reduced: false,
        }
    }

    /// The same flight taking `secs` in the air (a character's pacing).
    pub fn with_secs(mut self, secs: f64) -> Flight {
        self.fly = secs.max(0.0);
        self
    }

    /// The same flight with no landing glow (a move that needs no notice).
    pub fn without_glow(mut self) -> Flight {
        self.glow = false;
        self
    }

    /// Under Reduce Motion a flight lands at once: no flight, no chrome, no glow, no frame.
    pub fn reduced(mut self, on: bool) -> Flight {
        self.reduced = on;
        self
    }

    /// A flight to where it already is does not fly.
    fn still(&self) -> bool {
        self.reduced || self.from == self.to || self.fly <= 0.0
    }

    fn elapsed(&self, now: f64) -> f64 {
        now - self.start
    }

    pub fn fly_secs(&self) -> f64 {
        self.fly
    }

    /// The flight and its glow.
    pub fn total_secs(&self) -> f64 {
        self.fly + if self.glow { GLOW_SECS } else { 0.0 }
    }

    pub fn to(&self) -> Rect {
        self.to
    }

    /// Where the card is drawn at `now`: exactly `from` at the start and exactly `to` once landed.
    pub fn at(&self, now: f64) -> Rect {
        if self.still() {
            return self.to;
        }
        let p = part(self.elapsed(now), self.fly);
        if p >= 1.0 {
            return self.to;
        }
        self.from.lerp(&self.to, ease_in_out(p))
    }

    /// How much of the chrome shows: none at either end, whole in the air.
    pub fn chrome(&self, now: f64) -> f64 {
        if self.still() {
            return 0.0;
        }
        let e = self.elapsed(now);
        part(e, FADE_SECS).min(part(self.fly - e, FADE_SECS))
    }

    /// How much of the seat it lands on is drawn: none in the air, whole as it lands.
    pub fn landed(&self, now: f64) -> f64 {
        if self.still() {
            return 1.0;
        }
        let e = self.elapsed(now);
        if e >= self.fly {
            return 1.0;
        }
        part(e - (self.fly - COME_UP_SECS), COME_UP_SECS)
    }

    /// The landing glow: none in the air, 1 as it lands, gone [`GLOW_SECS`] later.
    pub fn glow(&self, now: f64) -> f64 {
        let e = self.elapsed(now);
        if self.still() || !self.glow || e < self.fly {
            return 0.0;
        }
        1.0 - ease_out(part(e - self.fly, GLOW_SECS))
    }

    /// Whether the flight and its glow are over.
    pub fn ended(&self, now: f64) -> bool {
        self.still() || self.elapsed(now) >= self.total_secs()
    }

    /// Whether the host should ask for another frame: only while it flies or glows.
    pub fn needs_frame(&self, now: f64) -> bool {
        !self.ended(now)
    }

    /// Lands on `to` instead, keeping the flight's start and its timing (the destination measured once the new layout
    /// is drawn; early in a flight the eased path moves by almost nothing).
    pub fn reland(&mut self, to: Rect) {
        self.to = to;
    }

    /// Turns the flight toward `to` at `now`, from where it is drawn then, so nothing jumps.
    pub fn turn(&mut self, to: Rect, now: f64) {
        self.from = self.at(now);
        self.to = to;
        self.start = now;
    }
}

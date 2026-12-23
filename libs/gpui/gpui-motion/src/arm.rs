//! Arm: one page in two skins, and the front that carries it from one to the other. The plain skin is the page as an
//! ordinary page; the lit skin is the same layout powered up. A press on a control sends a front out from it, and each
//! part changes skin as the front reaches it: its outline re-traces round its box while its plain weight falls and its
//! lit weight rises. Press again and the same sweep runs back.
//!
//! - [`Arm`]: the sweep over one page's parts, a pure function of its clock (seconds since a press at full rate). The
//!   front is the library's [`wavefront`](crate::wavefront) ring, launched from the control's box with no anticipation
//!   on an ease-out curve; a part starts when the ring's radius reaches the nearest point of
//!   its box ([`Arm::starts`], monotone in that distance), then re-traces over [`TRACE_SECS`]. [`Arm::part`] gives a
//!   part's [`ArmFrame`]: its own progress, the two skins' weights (a smoothstep, flat at both ends) and the trace.
//!   [`Arm::at_level`] reads the same at a level from 0 (plain) to 1 (lit), for a scrub or a still.
//! - [`ArmClock`]: the press's clock. It runs forward to lit or back to plain at rate 1, and its rate turns over
//!   [`RAMP_SECS`] instead of flipping, so a press mid-way moves no value and no velocity in a jump. It rests exactly at
//!   either end (no frame asked), and a host can scrub it to any point.
//!
//! The two skins are the host's: this module gives weights, never colors. Plain numbers, no toolkit; an original
//! design.

use crate::easing::smoothstep_f64;
use crate::wavefront::{Front, Rect, Style, Way};
use crate::Easing;

/// Seconds a part takes to re-trace its outline and change skin, at full rate.
pub const TRACE_SECS: f64 = 0.34;
/// Seconds the clock's rate takes to go from rest to full (twice that to turn from forward to back).
pub const RAMP_SECS: f64 = 0.12;
/// The front's speed when a host gives none that makes sense, pt per second.
const DEFAULT_SPEED: f64 = 2000.0;

/// One part at a moment of the sweep.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmFrame {
    /// The part's own progress from plain (0) to lit (1).
    pub progress: f32,
    /// How much of the lit skin shows, 0 to 1 (flat at both ends).
    pub lit: f32,
    /// How much of the plain skin shows: `1 - lit`.
    pub plain: f32,
    /// How much of the outline is drawn, round from its top-left corner, while it re-traces (else none).
    pub trace: Option<f32>,
}

impl ArmFrame {
    /// The plain skin, at rest.
    pub const PLAIN: ArmFrame = ArmFrame {
        progress: 0.0,
        lit: 0.0,
        plain: 1.0,
        trace: None,
    };
    /// The lit skin, at rest.
    pub const LIT: ArmFrame = ArmFrame {
        progress: 1.0,
        lit: 1.0,
        plain: 0.0,
        trace: None,
    };

    /// The frame at a part's own progress `p` (clamped into 0..1).
    pub fn at(p: f64) -> ArmFrame {
        let p = if p.is_nan() { 0.0 } else { p.clamp(0.0, 1.0) };
        // within a nanosecond's worth of either end it is there (a clock summed from a start and a trace)
        if p <= 1e-9 {
            return ArmFrame::PLAIN;
        }
        if p >= 1.0 - 1e-9 {
            return ArmFrame::LIT;
        }
        let lit = smoothstep_f64(0.0, 1.0, p) as f32;
        ArmFrame {
            progress: p as f32,
            lit,
            plain: 1.0 - lit,
            trace: Some(p as f32),
        }
    }
}

/// The sweep over one page's parts.
#[derive(Clone, Debug)]
pub struct Arm {
    source: Rect,
    size: (f64, f64),
    style: Style,
    distances: Vec<f64>,
    starts: Vec<f64>,
    trace: f64,
}

impl Arm {
    /// A sweep from the control at `source` across a page of `size` (pt, y down), whose front moves at about `speed`
    /// pt per second (its travel is the distance to the page's farthest corner over `speed`), over the parts at
    /// `boxes`, in the host's order.
    pub fn new(source: Rect, size: (f64, f64), speed: f64, boxes: &[Rect]) -> Arm {
        let speed = if speed.is_finite() && speed > 0.0 {
            speed
        } else {
            DEFAULT_SPEED
        };
        let mid = (source.x + source.w / 2.0, source.y + source.h / 2.0);
        let reach = [(0.0, 0.0), (size.0, 0.0), (0.0, size.1), (size.0, size.1)]
            .iter()
            .map(|(x, y)| (x - mid.0).hypot(y - mid.1))
            .fold(1.0, f64::max);
        let mut style = Style::pane(Way::Center);
        style.anticipation = 0.0;
        style.inhale = 0.0;
        style.launch_gap = 0.0;
        style.travel = (reach / speed).clamp(0.05, 30.0);
        // an ease-out quad: the front leaves at about twice its mean speed and slows as it nears the far corner, so a
        // reader sees it cross (the wave's own curve covers half the page in its first tenth)
        style.easing = Easing::CubicBezier(0.25, 0.46, 0.45, 0.94);
        // the front's clock is the sweep's: the wave's whole life must outlast its travel
        style.particle_life = style.particle_life.max(style.travel);
        let distances: Vec<f64> = boxes.iter().map(|b| nearest(mid, b)).collect();
        let mut arm = Arm {
            source,
            size,
            style,
            starts: Vec::new(),
            distances,
            trace: TRACE_SECS,
        };
        arm.starts = arm.distances.iter().map(|d| arm.reaches(*d)).collect();
        arm
    }

    /// The same sweep with each part re-tracing over `secs` instead of [`TRACE_SECS`].
    pub fn with_trace(mut self, secs: f64) -> Arm {
        if secs.is_finite() && secs > 0.0 {
            self.trace = secs;
        }
        self
    }

    /// How many parts.
    pub fn len(&self) -> usize {
        self.starts.len()
    }

    /// No parts.
    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    /// Each part's start, seconds of the clock: when the front reaches the nearest point of its box.
    pub fn starts(&self) -> &[f64] {
        &self.starts
    }

    /// Part `i`'s distance from the control's middle to the nearest point of its box, pt (0 when the box holds it).
    pub fn distance(&self, i: usize) -> f64 {
        self.distances.get(i).copied().unwrap_or(0.0)
    }

    /// Seconds each part takes to change skin.
    pub fn trace_secs(&self) -> f64 {
        self.trace
    }

    /// Seconds of the clock from all plain to all lit: the last part's start and its trace.
    pub fn span(&self) -> f64 {
        self.starts.iter().copied().fold(0.0, f64::max) + self.trace
    }

    /// The front's style (the library's wave, as a ring with no anticipation): a painter's colors and widths.
    pub fn style(&self) -> &Style {
        &self.style
    }

    /// The front at `clock` seconds after the press (clamped at both ends).
    pub fn front(&self, clock: f64) -> Front {
        let life = self.style.duration().max(1e-6);
        let clock = if clock.is_nan() { 0.0 } else { clock };
        Front::at(clock / life, self.source, self.size, &self.style, None)
    }

    /// The front's radius from the control's middle at `clock`, pt: it grows and never shrinks.
    pub fn front_radius(&self, clock: f64) -> f64 {
        self.front(clock).radius
    }

    /// Part `i` at `clock` seconds of the sweep (a part past the last is plain).
    pub fn part(&self, i: usize, clock: f64) -> ArmFrame {
        let Some(start) = self.starts.get(i) else {
            return ArmFrame::PLAIN;
        };
        ArmFrame::at((clock - start) / self.trace)
    }

    /// Part `i` at `level` of the way from plain (0) to lit (1).
    pub fn at_level(&self, i: usize, level: f64) -> ArmFrame {
        self.part(i, level.clamp(0.0, 1.0) * self.span())
    }

    /// The first clock at which the front's radius reaches `d` (the radius is monotone in the clock).
    fn reaches(&self, d: f64) -> f64 {
        if self.front_radius(0.0) >= d {
            return 0.0;
        }
        let (mut lo, mut hi) = (0.0, self.style.travel);
        if self.front_radius(hi) < d {
            return hi;
        }
        for _ in 0..48 {
            let mid = 0.5 * (lo + hi);
            if self.front_radius(mid) >= d {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        hi
    }
}

/// The distance from `p` to the nearest point of `b` (0 inside it).
fn nearest(p: (f64, f64), b: &Rect) -> f64 {
    let dx = (b.x - p.0).max(p.0 - (b.x + b.w)).max(0.0);
    let dy = (b.y - p.1).max(p.1 - (b.y + b.h)).max(0.0);
    dx.hypot(dy)
}

/// The press's clock: seconds of the sweep, running to lit (forward) or to plain (back) at rate 1, its rate turning
/// over [`RAMP_SECS`] so it never jumps. A pure function of the wall time given the last press.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmClock {
    span: f64,
    /// The last press: its wall time, the clock and its rate then, and where it is going (+1 lit, -1 plain, 0 held).
    at: f64,
    clock: f64,
    rate: f64,
    aim: f64,
}

impl ArmClock {
    /// At rest, plain, over a sweep of `span` seconds (the longest of the host's pages' [`Arm::span`]).
    pub fn plain(span: f64) -> ArmClock {
        ArmClock {
            span: sane_span(span),
            at: 0.0,
            clock: 0.0,
            rate: 0.0,
            aim: -1.0,
        }
    }

    /// At rest, lit.
    pub fn lit(span: f64) -> ArmClock {
        let span = sane_span(span);
        ArmClock {
            span,
            at: 0.0,
            clock: span,
            rate: 0.0,
            aim: 1.0,
        }
    }

    /// The sweep's length, seconds.
    pub fn span(&self) -> f64 {
        self.span
    }

    /// Going to lit (or there).
    pub fn armed(&self) -> bool {
        self.aim > 0.0
    }

    /// Runs to lit from where it is at `now`.
    pub fn arm(&mut self, now: f64) {
        self.aim_at(1.0, now);
    }

    /// Runs back to plain from where it is at `now`.
    pub fn disarm(&mut self, now: f64) {
        self.aim_at(-1.0, now);
    }

    /// Turns the way it runs at `now`; true when it now runs to lit.
    pub fn toggle(&mut self, now: f64) -> bool {
        if self.armed() {
            self.disarm(now);
        } else {
            self.arm(now);
        }
        self.armed()
    }

    /// Holds it at `clock` (clamped into the span) from `now`, at rest: a scrub.
    pub fn scrub(&mut self, clock: f64, now: f64) {
        let clock = if clock.is_nan() { 0.0 } else { clock };
        *self = ArmClock {
            span: self.span,
            at: now,
            clock: clock.clamp(0.0, self.span),
            rate: 0.0,
            aim: 0.0,
        };
    }

    /// The clock at `now`, seconds of the sweep (0 plain to [`ArmClock::span`] lit).
    pub fn clock(&self, now: f64) -> f64 {
        self.state(now).0
    }

    /// The clock's rate at `now` (-1 to 1).
    pub fn rate(&self, now: f64) -> f64 {
        self.state(now).1
    }

    /// The clock at `now` as a level from plain (0) to lit (1).
    pub fn level(&self, now: f64) -> f64 {
        self.clock(now) / self.span
    }

    /// It moves at `now`: false at rest at either end, and while held.
    pub fn needs_frame(&self, now: f64) -> bool {
        let (c, r) = self.state(now);
        r != 0.0 || (self.aim > 0.0 && c < self.span) || (self.aim < 0.0 && c > 0.0)
    }

    fn aim_at(&mut self, aim: f64, now: f64) {
        let (clock, rate) = self.state(now);
        *self = ArmClock {
            span: self.span,
            at: now,
            clock,
            rate,
            aim,
        };
    }

    /// The clock and its rate at `now`: the rate ramps from the press's toward its aim at 1 / [`RAMP_SECS`] a second,
    /// then holds; the clock is its integral, stopped (rate 0) at either end of the span.
    fn state(&self, now: f64) -> (f64, f64) {
        let (mut t0, mut c0, mut r0) = (self.at, self.clock, self.rate);
        let aim = self.aim;
        let span = self.span;
        // at most two stops at an end: each one re-anchors there, at rest
        for _ in 0..3 {
            let dt = if now.is_nan() {
                0.0
            } else {
                (now - t0).max(0.0)
            };
            let acc = if aim > r0 {
                1.0 / RAMP_SECS
            } else if aim < r0 {
                -1.0 / RAMP_SECS
            } else {
                0.0
            };
            let t1 = if acc == 0.0 { 0.0 } else { (aim - r0) / acc };
            // at an end and going out of it: at rest there
            if (c0 <= 0.0 && r0 <= 0.0 && acc <= 0.0) || (c0 >= span && r0 >= 0.0 && acc >= 0.0) {
                return (c0.clamp(0.0, span), 0.0);
            }
            if let Some((hit, bound)) = first_exit(c0, r0, acc, span, dt.min(t1)) {
                t0 += hit;
                c0 = bound;
                r0 = 0.0;
                continue;
            }
            if dt <= t1 {
                return (c0 + r0 * dt + 0.5 * acc * dt * dt, r0 + acc * dt);
            }
            let c1 = c0 + r0 * t1 + 0.5 * acc * t1 * t1;
            let c = c1 + aim * (dt - t1);
            if c <= 0.0 && aim < 0.0 {
                return (0.0, 0.0);
            }
            if c >= span && aim > 0.0 {
                return (span, 0.0);
            }
            return (c.clamp(0.0, span), aim);
        }
        (c0.clamp(0.0, span), 0.0)
    }
}

/// The first time in (0, until] at which `c0 + r0 t + acc t^2 / 2` leaves 0..span going outward, and that end.
fn first_exit(c0: f64, r0: f64, acc: f64, span: f64, until: f64) -> Option<(f64, f64)> {
    let mut first: Option<(f64, f64)> = None;
    for bound in [0.0, span] {
        // a t^2 + b t + c = 0
        let (a, b, c) = (0.5 * acc, r0, c0 - bound);
        let mut roots = [f64::NAN; 2];
        if a.abs() < 1e-12 {
            if b.abs() > 1e-12 {
                roots[0] = -c / b;
            }
        } else {
            let disc = b * b - 4.0 * a * c;
            if disc >= 0.0 {
                let s = disc.sqrt();
                roots = [(-b - s) / (2.0 * a), (-b + s) / (2.0 * a)];
            }
        }
        for t in roots {
            if !(t > 1e-12 && t <= until) {
                continue;
            }
            let v = r0 + acc * t;
            let out = if bound == 0.0 { v < 0.0 } else { v > 0.0 };
            if out && first.is_none_or(|(f, _)| t < f) {
                first = Some((t, bound));
            }
        }
    }
    first
}

fn sane_span(span: f64) -> f64 {
    if span.is_finite() && span > 0.0 {
        span
    } else {
        TRACE_SECS
    }
}

#[cfg(test)]
#[path = "arm_tests.rs"]
mod tests;

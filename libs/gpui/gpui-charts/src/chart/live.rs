//! A live line: a stream of readings drawn as a monotone curve whose tip glides to each new reading, whose value range
//! eases to fit what is on screen, with a momentum word and a capped burst of motes on a large swing. After liveline
//! (MIT, Copyright (c) 2025-2026 Benji Taylor; `LICENSE-liveline` beside this crate's manifest): its range, momentum,
//! adaptive-speed lerp and Fritsch-Carlson spline (src/math/range.ts, momentum.ts, lerp.ts, spline.ts,
//! src/useLivelineEngine.ts's adaptive speed, src/draw/particles.ts's burst limits) ported to Rust; no React, canvas
//! or engine code.
//!
//! - [`range`]: the visible values' span with a 12 % margin, a flat span widened to a minimum;
//! - [`momentum`]: up, down or flat from the last five readings against 12 % of the last twenty's span;
//! - [`adaptive_speed`]: the tip moves slowly over a big jump and quickly over a small tick;
//! - [`monotone`] / [`spline_points`]: the curve through the readings never overshoots a reading;
//! - [`LiveSeries`]: a bounded ring of `(t, v)` readings; [`LiveLine`]: the series and what is on screen (the tip, the
//!   range, the motes), stepped once a draw by [`LiveLine::step`]; [`LiveChart`]: one frame of it as a [`Chart`].
//!
//! Frames: [`LiveLine::step`] says through [`Underway`] whether the tip, the range or a mote still moves; once the tip
//! and range are within [`SNAP`] of their targets and no mote is left it rests, so a live line between readings draws
//! 0 frames. Under Reduce Motion every step lands at once and no burst fires.
//!
//! Library-shaped: numbers and a color in, nothing about what they mean, no vulpine type.

use std::collections::VecDeque;

use gpui::Rgba;

use super::settle::{lerp_dt, Underway, FRAME_MS};
use super::{fx, Chart};
use vulpine_gpui_components::look::{with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// The margin added above and below the visible span, as a share of it (range.ts).
pub const MARGIN: f32 = 0.12;
/// Relative floor from range.ts, in addition to the caller's absolute floor.
pub const MIN_SPAN_SHARE: f32 = 0.1;
/// The least span drawn for flat data, in the readings' unit (range.ts' 0.4; [`LiveOpts::min_span`] overrides it).
pub const MIN_SPAN: f32 = 0.4;
/// The tip's base speed per 60 Hz frame and the boost it gains as the gap shrinks (LINE_LERP_BASE, ADAPTIVE_BOOST).
pub const LERP_BASE: f32 = 0.08;
pub const ADAPTIVE_BOOST: f32 = 0.2;
/// The range's speed and boost (RANGE_LERP_SPEED, RANGE_ADAPTIVE_BOOST).
pub const RANGE_LERP: f32 = 0.15;
pub const RANGE_BOOST: f32 = 0.2;
/// A tip or range edge this close to its target (a share of the span) lands on it (VALUE_SNAP_THRESHOLD).
pub const SNAP: f32 = 0.001;
/// Momentum: the last [`MOMENTUM_TAIL`] readings must move more than this share of the last [`MOMENTUM_LOOKBACK`]'s
/// span (momentum.ts).
pub const MOMENTUM_SHARE: f32 = 0.12;
pub const MOMENTUM_TAIL: usize = 5;
pub const MOMENTUM_LOOKBACK: usize = 20;
/// A burst fires on a swing larger than this share of the span (particles.ts MAGNITUDE_THRESHOLD) ...
pub const BURST_SHARE: f32 = 0.08;
/// ... at most this often (COOLDOWN_MS) ...
pub const BURST_COOLDOWN_MS: f32 = 400.0;
/// ... at most this many times running before a calm swing (MAX_BURSTS) ...
pub const BURSTS_RUNNING: u8 = 3;
/// ... with at most this many motes alive (MAX_PARTICLES), each living this long (PARTICLE_LIFETIME).
pub const MOTES_MOST: usize = 80;
pub const MOTE_LIFE_S: f32 = 1.0;
/// The ring's default length.
pub const RING: usize = 512;

/// Which way the readings are going.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Momentum {
    Up,
    Down,
    #[default]
    Flat,
}

impl Momentum {
    /// The word an accessible value says.
    pub fn word(self) -> &'static str {
        match self {
            Momentum::Up => "rising",
            Momentum::Down => "falling",
            Momentum::Flat => "steady",
        }
    }
}

/// The span drawn for `visible` readings, the current value and an optional reference line (always kept in view):
/// a 12 % margin about the data, widened symmetrically to at least `min_span`.
pub fn range(
    visible: impl IntoIterator<Item = f32>,
    current: f32,
    reference: Option<f32>,
    min_span: f32,
) -> (f32, f32) {
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for v in visible
        .into_iter()
        .chain(std::iter::once(current))
        .chain(reference)
    {
        if v.is_finite() {
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    if !(lo.is_finite() && hi.is_finite()) {
        return (-min_span / 2.0, min_span / 2.0);
    }
    let raw = hi - lo;
    let least = min_span.max(raw * MIN_SPAN_SHARE);
    let margin = (raw * MARGIN).max((least - raw) * 0.5);
    (lo - margin, hi + margin)
}

/// Which way `values` (oldest first) are going: under five readings, or a flat lookback, is flat; else the last five
/// readings' change against 12 % of the last twenty's span (momentum.ts).
pub fn momentum(values: &[f32]) -> Momentum {
    if values.len() < MOMENTUM_TAIL {
        return Momentum::Flat;
    }
    let start = values.len().saturating_sub(MOMENTUM_LOOKBACK);
    let look = &values[start..];
    let (lo, hi) = look
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(*v), hi.max(*v))
        });
    let span = hi - lo;
    if span == 0.0 || !span.is_finite() {
        return Momentum::Flat;
    }
    let tail = values.len().saturating_sub(MOMENTUM_TAIL).max(start);
    let delta = values[values.len() - 1] - values[tail];
    let threshold = span * MOMENTUM_SHARE;
    if delta > threshold {
        Momentum::Up
    } else if delta < -threshold {
        Momentum::Down
    } else {
        Momentum::Flat
    }
}

/// The tip's speed per 60 Hz frame for a gap from `shown` to `value` over a span `lo..hi`: slow for a jump as big as
/// the span, up to `LERP_BASE + ADAPTIVE_BOOST` for a tick; 1 (at once) under Reduce Motion (`reduce`).
pub fn adaptive_speed(value: f32, shown: f32, (lo, hi): (f32, f32), reduce: bool) -> f32 {
    if reduce {
        return 1.0;
    }
    let span = if hi - lo > 0.0 { hi - lo } else { 1.0 };
    let gap = ((value - shown).abs() / span).min(1.0);
    LERP_BASE + (1.0 - gap) * ADAPTIVE_BOOST
}

/// A Fritsch-Carlson monotone cubic through `points` (x increasing), one cubic Bezier per gap as its four control
/// points: the curve never rises above or falls below the readings at either end of its gap (spline.ts). Fewer than
/// two points: none; two: a straight segment.
pub fn monotone(points: &[(f32, f32)]) -> Vec<[(f32, f32); 4]> {
    let n = points.len();
    if n < 2 {
        return Vec::new();
    }
    let h: Vec<f32> = points.windows(2).map(|p| p[1].0 - p[0].0).collect();
    let delta: Vec<f32> = points
        .windows(2)
        .zip(&h)
        .map(|(p, h)| {
            if *h == 0.0 {
                0.0
            } else {
                (p[1].1 - p[0].1) / h
            }
        })
        .collect();
    let mut m = vec![0.0_f32; n];
    m[0] = delta[0];
    m[n - 1] = delta[n - 2];
    for i in 1..n - 1 {
        m[i] = if delta[i - 1] * delta[i] <= 0.0 {
            0.0
        } else {
            (delta[i - 1] + delta[i]) / 2.0
        };
    }
    for i in 0..n - 1 {
        if delta[i] == 0.0 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let (a, b) = (m[i] / delta[i], m[i + 1] / delta[i]);
            let s2 = a * a + b * b;
            if s2 > 9.0 {
                let s = 3.0 / s2.sqrt();
                m[i] = s * a * delta[i];
                m[i + 1] = s * b * delta[i];
            }
        }
    }
    (0..n - 1)
        .map(|i| {
            let (p, q, hi) = (points[i], points[i + 1], h[i]);
            [
                p,
                (p.0 + hi / 3.0, p.1 + m[i] * hi / 3.0),
                (q.0 - hi / 3.0, q.1 - m[i + 1] * hi / 3.0),
                q,
            ]
        })
        .collect()
}

/// A point `t` (0..1) along a cubic Bezier.
pub fn bezier_at(c: &[(f32, f32); 4], t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let (a, b, d, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    (
        a * c[0].0 + b * c[1].0 + d * c[2].0 + e * c[3].0,
        a * c[0].1 + b * c[1].1 + d * c[2].1 + e * c[3].1,
    )
}

/// The monotone curve through `points` as a polyline, `per_gap` steps a gap (the painter draws polylines).
pub fn spline_points(points: &[(f32, f32)], per_gap: usize) -> Vec<(f32, f32)> {
    let curves = monotone(points);
    if curves.is_empty() {
        return points.to_vec();
    }
    let per_gap = per_gap.max(1);
    let mut out = Vec::with_capacity(curves.len() * per_gap + 1);
    out.push(points[0]);
    for c in &curves {
        for k in 1..=per_gap {
            out.push(bezier_at(c, k as f32 / per_gap as f32));
        }
    }
    out
}

/// A bounded ring of readings `(t, v)`, `t` in seconds and increasing.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveSeries {
    points: VecDeque<(f64, f32)>,
    cap: usize,
}

impl Default for LiveSeries {
    fn default() -> Self {
        LiveSeries::with_capacity(RING)
    }
}

impl LiveSeries {
    pub fn with_capacity(cap: usize) -> LiveSeries {
        LiveSeries {
            points: VecDeque::with_capacity(cap.max(2)),
            cap: cap.max(2),
        }
    }

    /// Adds a reading; the oldest goes once the ring is full. A reading that is not a number, or older than the last,
    /// is dropped.
    pub fn push(&mut self, t: f64, v: f32) -> bool {
        if !v.is_finite() || !t.is_finite() || self.last().is_some_and(|(lt, _)| t < lt) {
            return false;
        }
        if self.points.len() == self.cap {
            self.points.pop_front();
        }
        self.points.push_back((t, v));
        true
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    pub fn last(&self) -> Option<(f64, f32)> {
        self.points.back().copied()
    }

    /// The readings within `window_secs` of the last one, oldest first.
    pub fn visible(&self, window_secs: f64) -> impl Iterator<Item = (f64, f32)> + '_ {
        let left = self.last().map_or(0.0, |(t, _)| t - window_secs);
        self.points.iter().copied().filter(move |(t, _)| *t >= left)
    }

    /// The readings' momentum (the last [`MOMENTUM_LOOKBACK`]).
    pub fn momentum(&self) -> Momentum {
        let skip = self.points.len().saturating_sub(MOMENTUM_LOOKBACK);
        let values: Vec<f32> = self.points.iter().skip(skip).map(|(_, v)| *v).collect();
        momentum(&values)
    }
}

/// How a live line is drawn.
#[derive(Clone, Copy, Debug)]
pub struct LiveOpts {
    /// How many seconds of readings are on screen.
    pub window_secs: f64,
    pub color: Rgba,
    pub reduce_motion: bool,
    /// A dashed line always in view (a budget).
    pub reference: Option<(f32, Rgba)>,
    /// The least span drawn even for nearly flat data, in the readings' unit.
    pub min_span: f32,
    /// Whether a large swing bursts.
    pub bursts: bool,
    /// A reading in words, for the accessible value.
    pub formatter: fn(f32) -> String,
}

impl LiveOpts {
    pub fn new(window_secs: f64, color: Rgba) -> LiveOpts {
        LiveOpts {
            window_secs,
            color,
            reduce_motion: false,
            reference: None,
            min_span: MIN_SPAN,
            bursts: true,
            formatter: |v| format!("{v:.0}"),
        }
    }
}

/// One mote of a burst, in shares of the chart's box (so it needs no size until it is painted).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mote {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    /// 1 when born, 0 when gone.
    pub life: f32,
    pub r: f32,
}

/// The burst limiter and the motes alive (particles.ts).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SwingBurst {
    pub motes: Vec<Mote>,
    cooldown_ms: f32,
    running: u8,
    seed: u32,
}

impl SwingBurst {
    fn cool(&mut self, dt_ms: f32) {
        self.cooldown_ms = (self.cooldown_ms - dt_ms).max(0.0);
    }

    /// A burst of motes from `(x, y)` (box shares) for a swing of `share` of the span going `way`, after `dt_ms`;
    /// the burst's falloff (1, 0.6, 0.35) or 0 when it did not fire. Down swings do not burst.
    pub fn fire(&mut self, way: Momentum, share: f32, (x, y): (f32, f32), dt_ms: f32) -> f32 {
        self.cool(dt_ms);
        if way == Momentum::Flat || self.cooldown_ms > 0.0 {
            return 0.0;
        }
        if share < BURST_SHARE {
            self.running = 0;
            return 0.0;
        }
        if way == Momentum::Down || self.running >= BURSTS_RUNNING {
            return 0.0;
        }
        self.cooldown_ms = BURST_COOLDOWN_MS;
        let mag = (share * 5.0).min(1.0);
        let falloff = if mag > 0.6 {
            1.0
        } else {
            [1.0, 0.6, 0.35][usize::from(self.running).min(2)]
        };
        self.running += 1;
        let count = ((12.0 + mag * 20.0) * falloff).round() as usize;
        let speed = 1.0 + mag * 0.8;
        for _ in 0..count {
            if self.motes.len() >= MOTES_MOST {
                break;
            }
            let angle =
                -std::f32::consts::FRAC_PI_2 + (self.noise() - 0.5) * std::f32::consts::PI * 1.2;
            let v = (0.15 + self.noise() * 0.25) * speed;
            let (nx, ny, nr) = (self.noise(), self.noise(), self.noise());
            self.motes.push(Mote {
                x: x + (nx - 0.5) * 0.05,
                y: y + (ny - 0.5) * 0.02,
                vx: angle.cos() * v,
                vy: angle.sin() * v,
                life: 1.0,
                r: (1.0 + nr * 1.2) * falloff,
            });
        }
        falloff
    }

    /// Moves every mote on by `dt_ms` and drops the spent ones.
    pub fn age(&mut self, dt_ms: f32) {
        let dt = dt_ms / 1000.0;
        let drag = 0.95_f32.powf(dt_ms / FRAME_MS);
        self.motes.retain_mut(|m| {
            m.life -= dt / MOTE_LIFE_S;
            m.x += m.vx * dt;
            m.y += m.vy * dt;
            m.vx *= drag;
            m.vy *= drag;
            m.life > 0.0
        });
    }

    /// A repeatable noise in 0..1 (xorshift), so a burst draws the same in a test and a film.
    fn noise(&mut self) -> f32 {
        let mut s = if self.seed == 0 {
            0x9e37_79b9
        } else {
            self.seed
        };
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        self.seed = s;
        (s >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// A live line's readings and what is on screen.
#[derive(Clone, Debug)]
pub struct LiveLine {
    pub series: LiveSeries,
    pub opts: LiveOpts,
    shown: f32,
    span: (f32, f32),
    started: bool,
    swing: Option<f32>,
    burst: SwingBurst,
}

impl LiveLine {
    pub fn new(opts: LiveOpts) -> LiveLine {
        LiveLine {
            series: LiveSeries::default(),
            opts,
            shown: 0.0,
            span: (0.0, 1.0),
            started: false,
            swing: None,
            burst: SwingBurst::default(),
        }
    }

    /// A new reading: the tip glides to it on the next steps.
    pub fn push(&mut self, t: f64, v: f32) {
        let before = self.series.last().map(|(_, v)| v);
        if self.series.push(t, v)
            && let Some(b) = before
        {
            let span = (self.span.1 - self.span.0).max(f32::EPSILON);
            self.swing = Some((v - b).abs() / span);
        }
    }

    /// The tip, as drawn now.
    pub fn shown(&self) -> f32 {
        self.shown
    }

    /// The span, as drawn now.
    pub fn span(&self) -> (f32, f32) {
        self.span
    }

    /// The motes alive.
    pub fn motes(&self) -> &[Mote] {
        &self.burst.motes
    }

    /// Where the tip and span are headed.
    pub fn target(&self) -> Option<(f32, (f32, f32))> {
        let (_, v) = self.series.last()?;
        let visible = self.series.visible(self.opts.window_secs).map(|(_, v)| v);
        let span = range(
            visible,
            v,
            self.opts.reference.map(|(r, _)| r),
            self.opts.min_span,
        );
        Some((v, span))
    }

    /// One draw's step after `dt_ms`: the tip and the span approach their targets (landing within [`SNAP`]), a
    /// pending swing may burst, the motes age. Whether anything still moves.
    pub fn step(&mut self, dt_ms: f32) -> Underway<()> {
        let Some((value, (tlo, thi))) = self.target() else {
            return Underway::rest(());
        };
        let reduce = self.opts.reduce_motion;
        if !self.started || reduce {
            self.started = true;
            self.shown = value;
            self.span = (tlo, thi);
            self.swing = None;
            self.burst = SwingBurst::default();
            return Underway::rest(());
        }
        let (lo, hi) = self.span;
        let span = (hi - lo).max(f32::EPSILON);
        let speed = adaptive_speed(value, self.shown, self.span, false);
        // High refresh rates and small differences between large readings
        // can leave a lerp stuck one or more ULPs short. A zero-time retarget
        // still holds its original position.
        let approach = |from, to, speed| {
            let next = lerp_dt(from, to, speed, dt_ms);
            if (next - to).abs() < span * SNAP || (dt_ms > 0. && next == from) {
                to
            } else {
                next
            }
        };
        self.shown = approach(self.shown, value, speed);
        let gap = ((tlo - lo).abs().max((thi - hi).abs()) / span).min(1.0);
        let rspeed = RANGE_LERP + (1.0 - gap) * RANGE_BOOST;
        self.span = (approach(lo, tlo, rspeed), approach(hi, thi, rspeed));
        self.burst.age(dt_ms);
        if let Some(share) = self.swing.take()
            && self.opts.bursts
        {
            let way = self.series.momentum();
            let tip = (1.0, 1.0 - super::share(self.shown, self.span));
            self.burst.fire(way, share, tip, dt_ms);
        } else {
            self.burst.cool(dt_ms);
        }
        let moving = self.shown != value || self.span != (tlo, thi) || !self.burst.motes.is_empty();
        Underway { now: (), moving }
    }

    /// What is on screen now as a chart.
    pub fn chart(&self) -> LiveChart {
        let mut points: Vec<(f64, f32)> = self.series.visible(self.opts.window_secs).collect();
        if let Some(last) = points.last_mut() {
            last.1 = self.shown;
        }
        // A second arrival can move the previous (still easing) tip into
        // history. History is exact: fit it even before the margins settle.
        let span = points
            .iter()
            .fold(self.span, |(lo, hi), &(_, v)| (lo.min(v), hi.max(v)));
        let right = self.series.last().map_or(0.0, |(t, _)| t);
        LiveChart {
            points,
            x_span: (right - self.opts.window_secs, right),
            span,
            color: self.opts.color,
            reference: self.opts.reference,
            motes: self.burst.motes.clone(),
        }
    }

    /// The line in words: "1.29 s, rising".
    pub fn says(&self) -> String {
        match self.series.last() {
            None => "no readings yet".into(),
            Some((_, v)) => format!(
                "{}, {}",
                (self.opts.formatter)(v),
                self.series.momentum().word()
            ),
        }
    }
}

/// One frame of a live line: the readings on screen (the last at the tip), the time and value spans, the motes.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveChart {
    pub points: Vec<(f64, f32)>,
    pub x_span: (f64, f64),
    pub span: (f32, f32),
    pub color: Rgba,
    pub reference: Option<(f32, Rgba)>,
    pub motes: Vec<Mote>,
}

impl LiveChart {
    /// A reading's px in a `w` x `h` box.
    pub fn to_px(&self, (t, v): (f64, f32), w: f32, h: f32) -> (f32, f32) {
        let (l, r) = self.x_span;
        let sx = if r > l {
            ((t - l) / (r - l)) as f32
        } else {
            1.0
        };
        (
            (sx * w).clamp(0.0, w),
            ((1.0 - super::share(v, self.span)) * h).clamp(0.0, h),
        )
    }

    fn flat(&self, w: f32, h: f32) -> Vec<Figure> {
        let mut out = Vec::new();
        if let Some((r, color)) = self.reference {
            let y = self.to_px((self.x_span.1, r), w, h).1;
            out.push(Figure::Line {
                points: vec![(0.0, y), (w, y)],
                width: 1.0,
                color,
                dashed: true,
            });
        }
        let px: Vec<(f32, f32)> = self.points.iter().map(|p| self.to_px(*p, w, h)).collect();
        if px.len() >= 2 {
            let curve: Vec<(f32, f32)> = spline_points(&px, 8)
                .into_iter()
                .map(|(x, y)| (x.clamp(0.0, w), y.clamp(0.0, h)))
                .collect();
            let mut area = curve.clone();
            area.push((curve[curve.len() - 1].0, h));
            area.push((curve[0].0, h));
            out.push(Figure::Area {
                points: area,
                color: with_alpha(self.color, 0.14),
            });
            out.push(Figure::Line {
                points: curve,
                width: 2.0,
                color: self.color,
                dashed: false,
            });
        }
        if let Some(&(x, y)) = px.last() {
            let x = x.min(w - 4.0).max(0.0);
            out.push(Figure::Dot {
                x,
                y,
                r: 7.0_f32.min(h / 2.0),
                color: with_alpha(self.color, 0.22),
            });
            out.push(Figure::Dot {
                x,
                y,
                r: 3.5_f32.min(h / 2.0),
                color: self.color,
            });
        }
        for m in &self.motes {
            let (x, y) = ((m.x * w).clamp(0.0, w), (m.y * h).clamp(0.0, h));
            out.push(Figure::Dot {
                x,
                y,
                r: m.r * (0.5 + m.life * 0.5),
                color: with_alpha(self.color, m.life * 0.55),
            });
        }
        out
    }
}

impl Chart for LiveChart {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        fx::relook(self.flat(w, h), look, w, h)
    }
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;

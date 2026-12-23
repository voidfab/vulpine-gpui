//! Ring instrument: a round readout of a few live values, one ring each, round a center numeral. A ring is a
//! [`InstrumentRing`] (its radius and band width against the instrument's outer radius, its [`RingKind`] and the range its
//! value reads over), and its marks are pure functions of its value and the time:
//!
//! - [`RingKind::Gauge`]: a segmented arc, its cells lit up to the value, a hot edge on the last lit cell;
//! - [`RingKind::Ticks`]: a tick ring, long and short ticks that turn slowly the other way from the gauges (by a phase
//!   the host springs a step on each beat, so it never turns at rest), and one bright tick at its value;
//! - [`RingKind::Hand`]: a sweep hand on a hairline track, sprung to the value, its lit arc behind it, a faint wake
//!   ahead of it to where it is going, and an optional mark (a budget, a limit) across the band;
//! - [`RingKind::Iris`]: an iris of spokes whose lengths are a series, the newest one hot;
//! - a center numeral, seven-segment digits made of bars ([`numeral_marks`]).
//!
//! [`RingInstrument`] holds the rings and drives them: values, the iris's series, the tick ring's phase, the isolate
//! move and the hover each move on the library's springs ([`crate::Stepper`]); [`RingInstrument::assemble`] builds
//! the instrument ring by ring, outer first, the numeral last ([`Assemble`]); [`RingInstrument::isolate`] pulls one
//! ring out (it thickens and brightens while the others part away from it and dim) and folds it back.
//! [`RingInstrument::needs_frame`] is false once every spring has settled and the assembly has ended, so a host at rest
//! asks for no frame.
//!
//! Marks are bands of arc and bars ([`MarkShape`]) in the host's units, with [`RingMark::outline`] as a polygon a host fills
//! as a path (arcs as paths, never a quad per pixel); every mark of every ring lies inside the outer radius for all
//! values, assembled or isolated ([`RingMark::reach`]). Angles are radians from 3 o'clock, clockwise on a y-down
//! screen. Plain numbers, no toolkit and no colors: the host colors each [`RingMarkKind`]. Our own design.

use std::f32::consts::{PI, TAU};

use crate::easing::smoothstep;
use crate::spring::SpringConfig;
use crate::stepper::Stepper;

/// What a ring shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RingKind {
    /// A segmented arc gauge: `segments` cells over `sweep` radians, centered on 12 o'clock.
    Gauge { segments: u16, sweep: f32 },
    /// A tick ring: `ticks` round the circle, every `major`-th one long.
    Ticks { ticks: u16, major: u16 },
    /// A sweep hand over `sweep` radians centered on 12 o'clock, with an optional `mark` across the band (a value in
    /// the ring's range: a budget, a limit).
    Hand { sweep: f32, mark: Option<f32> },
    /// An iris of `spokes` round the circle, their lengths the latest `spokes` values of a series (0 to 1 each).
    Iris { spokes: u16 },
}

/// One ring: its radius and band width as fractions of the instrument's outer radius, what it shows, and the range
/// `lo..hi` its value reads over (an iris reads its series as 0 to 1 and its value only for a readout).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InstrumentRing {
    pub radius: f32,
    pub width: f32,
    pub kind: RingKind,
    pub lo: f32,
    pub hi: f32,
}

impl InstrumentRing {
    pub const fn new(radius: f32, width: f32, kind: RingKind, lo: f32, hi: f32) -> InstrumentRing {
        InstrumentRing {
            radius,
            width,
            kind,
            lo,
            hi,
        }
    }

    /// `value` as a share of the ring's range, 0 to 1.
    pub fn share(&self, value: f32) -> f32 {
        let span = self.hi - self.lo;
        if span.abs() < f32::EPSILON || !value.is_finite() {
            return 0.0;
        }
        ((value - self.lo) / span).clamp(0.0, 1.0)
    }
}

/// A mark's shape, in the host's units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MarkShape {
    /// A band of a circle round (`cx`, `cy`) from radius `r0` to `r1`, angle `a0` to `a1` (`a1` > `a0`).
    Arc {
        cx: f32,
        cy: f32,
        r0: f32,
        r1: f32,
        a0: f32,
        a1: f32,
    },
    /// A bar from (`x0`, `y0`) to (`x1`, `y1`), `half` either side of that line, square-ended.
    Bar {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        half: f32,
    },
}

/// What a [`RingMark`] is, so a host colors it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RingMarkKind {
    /// A gauge's cell (its `lit` says how far lit), and the hand ring's lit arc.
    Cell,
    /// The hot edge of a gauge's lit run.
    Hot,
    /// A hairline: the hand's track, the iris's base circle.
    Track,
    /// A short and a long tick of the tick ring.
    Tick,
    TickMajor,
    /// A bright tick at a value: the tick ring's value, the hand ring's mark.
    Bug,
    /// The sweep hand, and its faint wake ahead of it.
    Hand,
    Wake,
    /// An iris spoke, and the newest one.
    Spoke,
    SpokeTip,
    /// A lit segment of the numeral, and an unlit one.
    Digit,
    DigitOff,
}

/// One mark: its shape, its ring (`u8::MAX` for the numeral), its kind, how strongly a host fills it (0 to 1, the
/// assembly and the isolate's dimming included), how lit it is (0 to 1) and how much its ring is in focus (hovered or
/// isolated, 0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingMark {
    pub shape: MarkShape,
    pub ring: u8,
    pub kind: RingMarkKind,
    pub alpha: f32,
    pub lit: f32,
    pub focus: f32,
}

/// The numeral's ring index in [`RingMark::ring`].
pub const NUMERAL: u8 = u8::MAX;

impl RingMark {
    /// The mark as a closed polygon, its arcs cut every `step` units of arc length or finer.
    pub fn outline(&self, step: f32) -> Vec<(f32, f32)> {
        match self.shape {
            MarkShape::Arc {
                cx,
                cy,
                r0,
                r1,
                a0,
                a1,
            } => {
                let n = (((a1 - a0) * r1 / step.max(0.25)).ceil() as usize).clamp(1, 256);
                let at = |r: f32, a: f32| (cx + r * a.cos(), cy + r * a.sin());
                let mut pts = Vec::with_capacity(2 * n + 2);
                for i in 0..=n {
                    pts.push(at(r1, a0 + (a1 - a0) * i as f32 / n as f32));
                }
                for i in (0..=n).rev() {
                    pts.push(at(r0, a0 + (a1 - a0) * i as f32 / n as f32));
                }
                pts
            }
            MarkShape::Bar {
                x0,
                y0,
                x1,
                y1,
                half,
            } => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let len = (dx * dx + dy * dy).sqrt().max(1e-6);
                let (nx, ny) = (-dy / len * half, dx / len * half);
                vec![
                    (x0 + nx, y0 + ny),
                    (x1 + nx, y1 + ny),
                    (x1 - nx, y1 - ny),
                    (x0 - nx, y0 - ny),
                ]
            }
        }
    }

    /// The farthest the mark reaches from (`cx`, `cy`).
    pub fn reach(&self, cx: f32, cy: f32) -> f32 {
        match self.shape {
            MarkShape::Arc { r1, .. } => r1,
            MarkShape::Bar { .. } => self
                .outline(1.0)
                .iter()
                .map(|(x, y)| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt())
                .fold(0.0, f32::max),
        }
    }

    /// The box `[x, y, w, h]` round the mark.
    pub fn bbox(&self) -> [f32; 4] {
        let pts = self.outline(2.0);
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in pts {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        [x0, y0, x1 - x0, y1 - y0]
    }

    /// How much of its own arc the mark lights: a lit cell's share of its angle, else 0.
    pub fn lit_angle(&self) -> f32 {
        match (self.kind, self.shape) {
            (RingMarkKind::Cell, MarkShape::Arc { a0, a1, .. }) => self.lit * (a1 - a0),
            _ => 0.0,
        }
    }
}

/// One ring at one moment: where it sits (radius and band width, host units), its value as a share of its range and
/// where that value is heading, the tick ring's phase, its series (an iris), how far it has assembled (0 to 1), how
/// strongly it shows (0 to 1) and how much it is in focus (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingPose<'a> {
    pub radius: f32,
    pub width: f32,
    pub value: f32,
    pub target: f32,
    pub phase: f32,
    pub series: &'a [f32],
    pub assemble: f32,
    pub alpha: f32,
    pub focus: f32,
}

fn arc(c: (f32, f32), r0: f32, r1: f32, a0: f32, a1: f32) -> MarkShape {
    MarkShape::Arc {
        cx: c.0,
        cy: c.1,
        r0,
        r1,
        a0: a0.min(a1),
        a1: a0.max(a1),
    }
}

fn spoke(c: (f32, f32), r0: f32, r1: f32, a: f32, half: f32) -> MarkShape {
    let (s, k) = a.sin_cos();
    MarkShape::Bar {
        x0: c.0 + r0 * k,
        y0: c.1 + r0 * s,
        x1: c.0 + r1 * k,
        y1: c.1 + r1 * s,
        half,
    }
}

/// A ring's marks at `pose`, round `c`, appended to `out`. `unit` sizes hairlines and bars (an outer radius of 150
/// is unit 1). Pure: the same spec and pose give the same marks.
pub fn ring_marks(
    spec: &InstrumentRing,
    ring: u8,
    c: (f32, f32),
    unit: f32,
    pose: &RingPose,
    out: &mut Vec<RingMark>,
) {
    let a = pose.assemble.clamp(0.0, 1.0);
    if a <= 0.0 || pose.alpha <= 0.0 {
        return;
    }
    let (r, w) = (pose.radius, pose.width.max(0.0));
    let (inner, outer) = (r - w * 0.5, r + w * 0.5);
    let v = pose.value.clamp(0.0, 1.0);
    let mut push = |shape: MarkShape, kind: RingMarkKind, alpha: f32, lit: f32| {
        out.push(RingMark {
            shape,
            ring,
            kind,
            alpha: (alpha * pose.alpha).clamp(0.0, 1.0),
            lit: lit.clamp(0.0, 1.0),
            focus: pose.focus,
        });
    };
    match spec.kind {
        RingKind::Gauge { segments, sweep } => {
            let n = segments.max(1) as usize;
            let start = -PI * 0.5 - sweep * 0.5;
            let span = sweep / n as f32;
            // cells pop in one after another along the sweep as the ring assembles
            let shown = (a * n as f32).ceil() as usize;
            for j in 0..shown.min(n) {
                let a0 = start + j as f32 * span + span * 0.09;
                let lit = v * n as f32 - j as f32;
                push(
                    arc(c, inner, outer, a0, a0 + span * 0.82),
                    RingMarkKind::Cell,
                    1.0,
                    lit,
                );
            }
            if a >= 1.0 && v > 0.0 {
                let at = start + v * sweep;
                push(
                    arc(c, inner, outer, at - 0.6 * span, at),
                    RingMarkKind::Hot,
                    1.0,
                    1.0,
                );
            }
        }
        RingKind::Ticks { ticks, major } => {
            let n = ticks.max(1) as usize;
            let shown = (a * n as f32).ceil() as usize;
            for j in 0..shown.min(n) {
                let ang = j as f32 / n as f32 * TAU - pose.phase;
                let long = major > 0 && j % major as usize == 0;
                let (r0, half, kind, s) = if long {
                    (inner, 0.85 * unit, RingMarkKind::TickMajor, 0.8)
                } else {
                    (outer - 0.42 * w, 0.5 * unit, RingMarkKind::Tick, 0.45)
                };
                push(spoke(c, r0, outer - half, ang, half), kind, s, 0.0);
            }
            if a >= 1.0 {
                let ang = -PI * 0.5 + v * TAU;
                let half = 1.4 * unit;
                push(
                    spoke(c, inner, outer - half, ang, half),
                    RingMarkKind::Bug,
                    1.0,
                    1.0,
                );
            }
        }
        RingKind::Hand { sweep, mark } => {
            let start = -PI * 0.5 - sweep * 0.5;
            let hair = (0.06 * w).max(0.6 * unit);
            let shown = sweep * a;
            push(
                arc(c, r - hair, r + hair, start, start + shown),
                RingMarkKind::Track,
                0.5,
                0.0,
            );
            // the lit arc behind the hand, and the hand: it swings out from the start as the ring assembles
            let at = start + v * sweep * a;
            let lit_w = 0.16 * w;
            if v > 0.0 {
                push(
                    arc(c, r - lit_w, r + lit_w, start, at),
                    RingMarkKind::Cell,
                    0.9,
                    1.0,
                );
            }
            let to = start + pose.target.clamp(0.0, 1.0) * sweep * a;
            if (to - at).abs() > 1e-3 {
                push(
                    arc(c, r - lit_w * 0.6, r + lit_w * 0.6, at, to),
                    RingMarkKind::Wake,
                    (4.0 * (to - at).abs()).min(0.6),
                    0.0,
                );
            }
            if let Some(m) = mark {
                let ang = start + spec.share(m) * sweep;
                if a >= 1.0 {
                    let half = 0.7 * unit;
                    push(
                        spoke(c, inner + 0.25 * w, outer - half, ang, half),
                        RingMarkKind::Bug,
                        0.8,
                        0.0,
                    );
                }
            }
            let half = 1.1 * unit;
            push(
                spoke(c, inner, outer - half, at, half),
                RingMarkKind::Hand,
                1.0,
                1.0,
            );
        }
        RingKind::Iris { spokes } => {
            let n = spokes.max(1) as usize;
            let hair = 0.5 * unit;
            push(
                arc(
                    c,
                    inner - hair,
                    inner + hair,
                    -PI * 0.5,
                    -PI * 0.5 + TAU * a,
                ),
                RingMarkKind::Track,
                0.45,
                0.0,
            );
            let tail = &pose.series[pose.series.len().saturating_sub(n)..];
            for (j, s) in tail.iter().enumerate() {
                // spokes grow out one after another as the ring assembles
                let grow = smoothstep(0.0, 1.0, a * 1.6 - j as f32 / n as f32 * 0.6);
                if grow <= 0.0 {
                    continue;
                }
                let len = (s.clamp(0.0, 1.0) * w).max(0.08 * w) * grow;
                let newest = j + 1 == tail.len();
                let half = if newest { 1.1 * unit } else { 0.75 * unit };
                let ang = -PI * 0.5 + (j as f32 + 0.5) / n as f32 * TAU;
                push(
                    spoke(c, inner + hair, (inner + len).min(outer - half), ang, half),
                    if newest {
                        RingMarkKind::SpokeTip
                    } else {
                        RingMarkKind::Spoke
                    },
                    0.35 + 0.65 * s.clamp(0.0, 1.0),
                    if newest { 1.0 } else { 0.0 },
                );
            }
        }
    }
}

/// Which segments (a to g: top, upper right, lower right, bottom, lower left, upper left, middle) light for `ch`.
fn segments(ch: char) -> Option<u8> {
    Some(match ch {
        '0' => 0b0111111,
        '1' => 0b0000110,
        '2' => 0b1011011,
        '3' => 0b1001111,
        '4' => 0b1100110,
        '5' => 0b1101101,
        '6' => 0b1111101,
        '7' => 0b0000111,
        '8' => 0b1111111,
        '9' => 0b1101111,
        '-' => 0b1000000,
        ' ' => 0,
        _ => return None,
    })
}

/// The numeral `text` (digits, `-`, `.` and spaces; anything else is skipped) as seven-segment bars `height` tall,
/// centered on `c`, appended to `out`: lit segments as [`RingMarkKind::Digit`], unlit ones faint as
/// [`RingMarkKind::DigitOff`]. Nothing below `assemble` 0.5; the unlit segments come first, the lit ones as it nears 1.
pub fn numeral_marks(
    text: &str,
    c: (f32, f32),
    height: f32,
    alpha: f32,
    assemble: f32,
    out: &mut Vec<RingMark>,
) {
    let a = smoothstep(0.5, 1.0, assemble);
    if a <= 0.0 || alpha <= 0.0 || height <= 0.0 {
        return;
    }
    let (dw, gap, half) = (0.55 * height, 0.2 * height, 0.055 * height);
    let cells: Vec<char> = text
        .chars()
        .filter(|ch| segments(*ch).is_some() || *ch == '.')
        .collect();
    let width_of = |ch: char| if ch == '.' { 0.25 * height } else { dw };
    let total: f32 = cells.iter().map(|ch| width_of(*ch)).sum::<f32>()
        + gap * cells.len().saturating_sub(1) as f32;
    let mut x = c.0 - total * 0.5;
    let (top, mid, bot) = (c.1 - height * 0.5, c.1, c.1 + height * 0.5);
    for ch in cells {
        let bar = |x0: f32, y0: f32, x1: f32, y1: f32| MarkShape::Bar {
            x0,
            y0,
            x1,
            y1,
            half,
        };
        if ch == '.' {
            out.push(RingMark {
                shape: bar(x + half, bot - half * 2.0, x + half * 3.0, bot - half * 2.0),
                ring: NUMERAL,
                kind: RingMarkKind::Digit,
                alpha: alpha * a,
                lit: 1.0,
                focus: 0.0,
            });
            x += width_of(ch) + gap;
            continue;
        }
        let on = segments(ch).unwrap_or(0);
        let (l, r) = (x + half, x + dw - half);
        let inset = half * 1.6;
        let segs = [
            bar(l + inset, top + half, r - inset, top + half),
            bar(r, top + inset, r, mid - inset),
            bar(r, mid + inset, r, bot - inset),
            bar(l + inset, bot - half, r - inset, bot - half),
            bar(l, mid + inset, l, bot - inset),
            bar(l, top + inset, l, mid - inset),
            bar(l + inset, mid, r - inset, mid),
        ];
        for (k, shape) in segs.into_iter().enumerate() {
            let lit = on & (1 << k) != 0;
            out.push(RingMark {
                shape,
                ring: NUMERAL,
                kind: if lit {
                    RingMarkKind::Digit
                } else {
                    RingMarkKind::DigitOff
                },
                alpha: alpha
                    * if lit {
                        smoothstep(0.6, 1.0, a)
                    } else {
                        0.12 * a
                    },
                lit: if lit { 1.0 } else { 0.0 },
                focus: 0.0,
            });
        }
        x += dw + gap;
    }
}

/// The assembly: ring `i` (outer first) builds from `i × stagger` seconds for `each` seconds; the numeral last.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Assemble {
    pub stagger: f32,
    pub each: f32,
}

impl Assemble {
    pub const DEFAULT: Assemble = Assemble {
        stagger: 0.2,
        each: 0.6,
    };

    /// How far ring `i` has built `t` seconds into the assembly, 0 to 1 (eased).
    pub fn ring(&self, i: usize, t: f32) -> f32 {
        smoothstep(
            0.0,
            1.0,
            (t - i as f32 * self.stagger) / self.each.max(1e-3),
        )
    }

    /// How far the numeral has built, after `rings` rings.
    pub fn numeral(&self, rings: usize, t: f32) -> f32 {
        self.ring(rings, t)
    }

    /// How long the whole assembly of `rings` rings and the numeral takes, seconds.
    pub fn secs(&self, rings: usize) -> f32 {
        rings as f32 * self.stagger + self.each
    }
}

/// Where a ring sits at one moment of the isolate move: radius and band width (host units), how strongly it shows
/// and how much it is in focus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingGeo {
    pub radius: f32,
    pub width: f32,
    pub alpha: f32,
    pub focus: f32,
}

/// How far the other rings part from the isolated one, and how much it thickens, at the move's end.
const PART: f32 = 0.05;
const GROW: f32 = 0.8;

/// Every ring's place with `pick` isolated `amount` of the way (0 none, 1 fully pulled out), for an instrument of
/// outer radius `outer`: the pick thickens and brightens, the others part away from it (inner rings inward, outer
/// ones outward), thin and dim. No band passes the outer radius.
pub fn layout(
    rings: &[InstrumentRing],
    outer: f32,
    pick: Option<usize>,
    amount: f32,
) -> Vec<RingGeo> {
    let a = amount.clamp(0.0, 1.0);
    rings
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let (r, w) = (s.radius * outer, s.width * outer);
            let geo = match pick {
                Some(p) if p == i => RingGeo {
                    radius: r,
                    width: w * (1.0 + GROW * a),
                    alpha: 1.0,
                    focus: a,
                },
                Some(p) if p < rings.len() => {
                    let away = (s.radius - rings[p].radius).signum();
                    RingGeo {
                        radius: r + away * PART * outer * a,
                        width: w * (1.0 - 0.3 * a),
                        alpha: 1.0 - 0.72 * a,
                        focus: 0.0,
                    }
                }
                _ => RingGeo {
                    radius: r,
                    width: w,
                    alpha: 1.0,
                    focus: 0.0,
                },
            };
            RingGeo {
                radius: geo.radius.min(outer - geo.width * 0.5),
                ..geo
            }
        })
        .collect()
}

/// What the instrument's springs drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Value(u8),
    Phase,
    Iris,
    Isolate,
    Hover(u8),
}

/// Values glide with a small overshoot and settle in about half a second, so a feed beating every second leaves the
/// instrument at rest between beats; the hand ring is livelier; the tick ring's step is critically damped.
const VALUE: SpringConfig = SpringConfig {
    stiffness: 220.0,
    damping: 26.0,
    mass: 1.0,
    rest_delta: 0.0005,
    rest_speed: 0.005,
};
const HAND: SpringConfig = SpringConfig {
    stiffness: 260.0,
    damping: 24.0,
    ..VALUE
};
const PHASE: SpringConfig = SpringConfig {
    stiffness: 120.0,
    damping: 22.0,
    ..VALUE
};
const ISOLATE: SpringConfig = SpringConfig {
    stiffness: 160.0,
    damping: 21.0,
    rest_delta: 0.001,
    rest_speed: 0.01,
    mass: 1.0,
};
const HOVER: SpringConfig = SpringConfig {
    stiffness: 400.0,
    damping: 40.0,
    rest_delta: 0.002,
    rest_speed: 0.02,
    mass: 1.0,
};

/// A ring instrument: its rings, its outer radius, and the springs that move it.
#[derive(Clone, Debug)]
pub struct RingInstrument {
    pub outer: f32,
    pub rings: Vec<InstrumentRing>,
    /// The numeral's height against the outer radius.
    pub numeral: f32,
    pub assembly: Assemble,
    stepper: Stepper<Key>,
    /// The iris's series it is leaving and the one it is heading for (blended by the `Iris` spring, 0 to 1).
    series: (Vec<f32>, Vec<f32>),
    /// The share each value is heading for.
    targets: Vec<f32>,
    pick: Option<usize>,
    /// The ring last isolated, kept while it folds back.
    folding: Option<usize>,
    hover: Option<usize>,
    /// Where the tick ring's phase is heading.
    phase_target: f64,
    assembled_from: Option<f64>,
    now: f64,
}

impl RingInstrument {
    /// An instrument of `outer` radius, its `rings` assembled and at rest on their lows.
    pub fn new(outer: f32, rings: Vec<InstrumentRing>) -> RingInstrument {
        let mut stepper = Stepper::new(false);
        for i in 0..rings.len() {
            stepper.set(Key::Value(i as u8), 0.0);
            stepper.set(Key::Hover(i as u8), 0.0);
        }
        stepper.set(Key::Phase, 0.0);
        stepper.set(Key::Iris, 1.0);
        stepper.set(Key::Isolate, 0.0);
        RingInstrument {
            outer,
            targets: vec![0.0; rings.len()],
            rings,
            numeral: 0.17,
            assembly: Assemble::DEFAULT,
            stepper,
            series: (Vec::new(), Vec::new()),
            pick: None,
            folding: None,
            hover: None,
            phase_target: 0.0,
            assembled_from: None,
            now: f64::NEG_INFINITY,
        }
    }

    /// The size of hairlines and bars: an outer radius of 150 is 1.
    pub fn unit(&self) -> f32 {
        (self.outer / 150.0).max(0.25)
    }

    /// Under reduce-motion every spring snaps to its target.
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.stepper.set_reduce_motion(on);
    }

    /// Builds the instrument again, ring by ring, from `now`.
    pub fn assemble(&mut self, now: f64) {
        self.assembled_from = Some(now);
    }

    /// Seconds into the assembly at `now`; past its end once built, or when it never began.
    fn assembly_t(&self, now: f64) -> f32 {
        self.assembled_from
            .map_or(f32::MAX, |from| (now - from) as f32)
    }

    /// Springs ring `i` to `value` (in its range).
    pub fn set_value(&mut self, i: usize, value: f32, now: f64) {
        let Some(spec) = self.rings.get(i) else {
            return;
        };
        let share = spec.share(value);
        self.targets[i] = share;
        let config = if matches!(spec.kind, RingKind::Hand { .. }) {
            HAND
        } else {
            VALUE
        };
        self.stepper
            .spring_to(Key::Value(i as u8), f64::from(share), config, now);
    }

    /// Places ring `i` on `value` at once (a first reading).
    pub fn place(&mut self, i: usize, value: f32) {
        if let Some(spec) = self.rings.get(i) {
            let share = spec.share(value);
            self.targets[i] = share;
            self.stepper.set(Key::Value(i as u8), f64::from(share));
        }
    }

    /// Places the iris on `series` at once (a first reading).
    pub fn place_series(&mut self, series: &[f32]) {
        self.series = (series.to_vec(), series.to_vec());
        self.stepper.set(Key::Iris, 1.0);
    }

    /// The iris's new series: its spokes glide from what they show now to it.
    pub fn set_series(&mut self, series: &[f32], now: f64) {
        let shown = self.series_shown();
        self.series = (shown, series.to_vec());
        self.stepper.set(Key::Iris, 0.0);
        self.stepper.spring_to(Key::Iris, 1.0, VALUE, now);
    }

    /// The iris's series as it shows now.
    pub fn series_shown(&self) -> Vec<f32> {
        let b = self.stepper.value(&Key::Iris).unwrap_or(1.0) as f32;
        let (from, to) = &self.series;
        // a series that grew or shifted blends against the old one aligned at its newest end
        to.iter()
            .enumerate()
            .map(|(j, v)| {
                let back = to.len() - j;
                let old = from.len().checked_sub(back).map_or(*v, |k| from[k]);
                old + (v - old) * b
            })
            .collect()
    }

    /// Turns the tick ring on by `by` radians (a beat's step), on its slow spring.
    pub fn turn(&mut self, by: f32, now: f64) {
        // a step while still turning adds to where it is heading, so beats never lose a step
        self.phase_target += f64::from(by);
        self.stepper
            .spring_to(Key::Phase, self.phase_target, PHASE, now);
    }

    /// Pulls ring `pick` out (or folds the isolated ring back with `None`).
    pub fn isolate(&mut self, pick: Option<usize>, now: f64) {
        let pick = pick.filter(|p| *p < self.rings.len());
        if pick == self.pick {
            return;
        }
        if let (Some(_), Some(new)) = (self.pick, pick) {
            // a different ring while one is out: the move restarts from the new ring
            self.stepper.set(Key::Isolate, 0.0);
            self.folding = Some(new);
        }
        if pick.is_some() {
            self.folding = pick;
        }
        self.pick = pick;
        let to = if pick.is_some() { 1.0 } else { 0.0 };
        self.stepper.spring_to(Key::Isolate, to, ISOLATE, now);
    }

    /// The ring isolated, if any.
    pub fn picked(&self) -> Option<usize> {
        self.pick
    }

    /// How far the isolate move is out, 0 to 1, and the ring it moves.
    pub fn isolation(&self) -> (Option<usize>, f32) {
        let a = self.stepper.value(&Key::Isolate).unwrap_or(0.0) as f32;
        (self.folding.filter(|_| a > 1e-4), a.clamp(0.0, 1.0))
    }

    /// The ring under the pointer (or none): its light comes up.
    pub fn hover(&mut self, ring: Option<usize>, now: f64) {
        if ring == self.hover {
            return;
        }
        if let Some(old) = self.hover {
            self.stepper
                .spring_to(Key::Hover(old as u8), 0.0, HOVER, now);
        }
        if let Some(new) = ring.filter(|r| *r < self.rings.len()) {
            self.stepper
                .spring_to(Key::Hover(new as u8), 1.0, HOVER, now);
        }
        self.hover = ring;
    }

    pub fn hovered(&self) -> Option<usize> {
        self.hover
    }

    /// Advances every spring to `now` (once a frame).
    pub fn step(&mut self, now: f64) {
        self.now = now;
        self.stepper.step(now);
        if self.stepper.value(&Key::Isolate).unwrap_or(0.0) <= 0.0 && self.pick.is_none() {
            self.folding = None;
        }
    }

    /// Whether anything moves at `now`: a spring not yet settled, or the assembly not yet done. False at rest.
    pub fn needs_frame(&self, now: f64) -> bool {
        self.stepper.needs_frame() || self.assembly_t(now) < self.assembly.secs(self.rings.len())
    }

    /// Ring `i`'s value as it shows now, in its range.
    pub fn shown(&self, i: usize) -> f32 {
        let Some(spec) = self.rings.get(i) else {
            return 0.0;
        };
        let share = self.stepper.value(&Key::Value(i as u8)).unwrap_or(0.0) as f32;
        spec.lo + (spec.hi - spec.lo) * share.clamp(0.0, 1.0)
    }

    /// How far the whole instrument has assembled at `now`, 0 to 1 (the numeral's share, the last to build).
    pub fn assembled(&self, now: f64) -> f32 {
        self.assembly
            .numeral(self.rings.len(), self.assembly_t(now))
    }

    /// Every ring's place now.
    pub fn layout(&self) -> Vec<RingGeo> {
        let (pick, a) = self.isolation();
        layout(&self.rings, self.outer, pick, a)
    }

    /// The ring at (`dx`, `dy`) from the center: the one whose band (padded by a third of its width) holds that
    /// distance, nearest first; none in the numeral's middle or outside the outer radius.
    pub fn hit(&self, dx: f32, dy: f32) -> Option<usize> {
        let d = (dx * dx + dy * dy).sqrt();
        if d > self.outer {
            return None;
        }
        self.layout()
            .iter()
            .enumerate()
            .filter(|(_, g)| (d - g.radius).abs() <= g.width * 0.5 + g.width / 3.0)
            .min_by(|a, b| (d - a.1.radius).abs().total_cmp(&(d - b.1.radius).abs()))
            .map(|(i, _)| i)
    }

    /// Every mark at `now` round `c`, back to front (the rings outer first, then the numeral showing `numeral`),
    /// appended to `out`.
    pub fn marks(&self, c: (f32, f32), numeral: &str, now: f64, out: &mut Vec<RingMark>) {
        let t = self.assembly_t(now);
        let unit = self.unit();
        let series = self.series_shown();
        let phase = self.stepper.value(&Key::Phase).unwrap_or(0.0) as f32;
        for (i, (spec, geo)) in self.rings.iter().zip(self.layout()).enumerate() {
            let hover = self.stepper.value(&Key::Hover(i as u8)).unwrap_or(0.0) as f32;
            let pose = RingPose {
                radius: geo.radius,
                width: geo.width,
                value: self.stepper.value(&Key::Value(i as u8)).unwrap_or(0.0) as f32,
                target: self.targets[i],
                phase,
                series: &series,
                assemble: self.assembly.ring(i, t),
                alpha: geo.alpha + (1.0 - geo.alpha) * 0.5 * hover,
                focus: geo.focus.max(hover * 0.6),
            };
            ring_marks(spec, i as u8, c, unit, &pose, out);
        }
        numeral_marks(
            numeral,
            c,
            self.numeral * self.outer,
            1.0,
            self.assembly.numeral(self.rings.len(), t),
            out,
        );
    }
}

#[cfg(test)]
#[path = "ring_instrument_tests.rs"]
mod tests;

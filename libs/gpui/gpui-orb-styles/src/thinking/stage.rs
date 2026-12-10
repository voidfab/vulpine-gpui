//! Ours: the stage a styled orb is composed on before a look draws it. The engine's frame of the leg shown (and,
//! through a hand-off, of the leg before it) is set down with everything the turn adds: the breath, the voice (a swell
//! and a ripple running out from the centre), the bloom and the fold, the wag (the tail sweeping the new leg in over
//! the old), the tool call's spark in orbit and the ring of its landing.

use super::geom::radius_scale;
use super::turn::{ease_in_out, ease_out, smooth, Wag};
use super::{Dot, Line, Linework};
use std::f32::consts::{PI, TAU};

/// What the turn adds to a frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fx {
    pub size: f32,
    pub wall: f64,
    pub breath: f32,
    pub level: f32,
    pub reveal: f32,
    pub wag: Option<Wag>,
    pub spark: f32,
    pub glow: f32,
}

impl Fx {
    /// Reduce Motion's still: nothing eases, a tool call's spark sits at one place.
    pub(crate) fn still(size: f32, tool: bool) -> Fx {
        Fx {
            size,
            wall: 0.0,
            breath: 1.0,
            level: 0.0,
            reveal: 1.0,
            wag: None,
            spark: if tool { 1.0 } else { 0.0 },
            glow: 0.0,
        }
    }
}

/// The wag's pivot sits this many sizes under the orb's centre (the tail's root), and the sweep runs this many radians
/// either side of straight up.
const PIVOT: f32 = 1.15;
const SWEEP: f32 = 0.42;
/// The soft edge of the wag's front, as a share of the sweep.
const EDGE: f32 = 0.14;
/// The spark's orbit, in sizes from the centre (the sphere's own edge is at 0.41).
pub(crate) const SPARK_ORBIT: f32 = 0.445;

/// Where a point is along the sweep: 0 where the wag starts, 1 where it ends.
fn along(fx: &Fx, dir: f32, x: f32, y: f32) -> f32 {
    let c = fx.size / 2.0;
    let phi = (x - c).atan2(c + PIVOT * fx.size - y);
    0.5 + 0.5 * dir * phi / SWEEP
}

/// The landing's glow at `rn` of the way from the centre to the edge: one ring that leaves the core as the spark
/// arrives and runs out to the rim as it cools (`glow` falls 1 to 0). Only the dots the ring is passing are hot, so
/// the accent stays on what is live and the orb never turns orange whole.
fn landing(glow: f32, rn: f32) -> f32 {
    if glow <= 0.0 {
        return 0.0;
    }
    let d = (rn - (0.1 + 0.8 * (1.0 - glow))) / 0.12;
    0.9 * glow.sqrt() * (-d * d).exp()
}

struct Wagging {
    dir: f32,
    /// The front's place along the sweep.
    front: f32,
    /// How lit the brush is (0 at both ends of the wag).
    lit: f32,
}

/// One frame's dots and edges onto the stage. `new`: the leg being wagged in (behind the front); else the leg leaving.
fn lay(src: &Linework, new: bool, fx: &Fx, wag: Option<&Wagging>, out: &mut Linework) {
    let c = fx.size / 2.0;
    let swell = fx.breath * (1.0 + 0.05 * fx.level);
    let phase = ((fx.wall * 10.0) % f64::from(TAU)) as f32;
    let edge = ease_out(fx.reveal) * 1.3;
    let place = |x: f32, y: f32| {
        let (dx, dy) = (x - c, y - c);
        let rn = (dx * dx + dy * dy).sqrt() / c;
        let ripple = fx.level * 0.055 * (rn * 6.5 - phase).sin();
        let k = swell + ripple / rn.max(0.3);
        (c + dx * k, c + dy * k, rn)
    };
    let mask = |x: f32, y: f32, rn: f32| {
        let shown = 1.0 - smooth((rn - (edge - 0.3)) / 0.3);
        let (side, heat) = match wag {
            Some(w) => {
                let f = along(fx, w.dir, x, y);
                let behind = 1.0 - smooth((f - (w.front - EDGE)) / EDGE);
                let d = (f - (w.front - EDGE * 0.5)) / 0.1;
                (
                    if new { behind } else { 1.0 - behind },
                    (-d * d).exp() * w.lit,
                )
            }
            None => (1.0, 0.0),
        };
        (shown * side, heat)
    };
    for l in &src.lines {
        let (x1, y1, _) = place(l.x1, l.y1);
        let (x2, y2, _) = place(l.x2, l.y2);
        let (mx, my) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
        let rn = ((mx - c).powi(2) + (my - c).powi(2)).sqrt() / c;
        let (m, _) = mask(mx, my, rn);
        out.lines.push(Line {
            x1,
            y1,
            x2,
            y2,
            a: l.a * m,
            ..*l
        });
    }
    for d in &src.dots {
        let (x, y, rn) = place(d.x, d.y);
        let (m, swept) = mask(x, y, rn);
        let near = 1.0 - d.white.clamp(0.0, 1.0);
        out.dots.push(Dot {
            x,
            y,
            r: d.r * (1.0 + 0.25 * fx.level * (0.35 + 0.65 * near)),
            a: d.a * m,
            heat: d.heat.max(swept * 0.9).max(landing(fx.glow, rn)),
            ..*d
        });
    }
}

/// The stage for this frame: `cur` the leg shown, `prev` the leg it is taking over from (through a hand-off).
pub(crate) fn compose(cur: &Linework, prev: Option<&Linework>, fx: &Fx, out: &mut Linework) {
    out.clear();
    let c = fx.size / 2.0;
    // marks of ours are sized as the engine sizes its own: sub-linear, a little heavier on a small orb
    let unit = radius_scale(f64::from(fx.size), 0.6) as f32 * (1.0 + 12.0 / fx.size);
    let wagging = fx.wag.zip(prev).map(|(wag, _)| Wagging {
        dir: wag.dir,
        front: -0.25 + 1.5 * ease_in_out(wag.m),
        lit: (PI * wag.m.clamp(0.0, 1.0)).sin().max(0.0).powf(0.6),
    });
    if let (Some(prev), Some(w)) = (prev, &wagging) {
        lay(prev, false, fx, Some(w), out);
    }
    lay(cur, true, fx, wagging.as_ref(), out);
    if let Some(w) = &wagging {
        // the brush itself: root at the pivot under the orb, bushy in the middle, a pale tip
        let phi = (2.0 * (w.front - EDGE * 0.5) - 1.0) * SWEEP * w.dir;
        let (px, py) = (c, c + PIVOT * fx.size);
        const N: usize = 11;
        for k in 0..N {
            let u = k as f32 / (N - 1) as f32;
            let reach = (0.7 + 0.88 * u) * fx.size;
            let (x, y) = (px + phi.sin() * reach, py - phi.cos() * reach);
            let rn = ((x - c).powi(2) + (y - c).powi(2)).sqrt() / c;
            if rn > 0.9 {
                continue;
            }
            let bushy = (PI * u.powf(0.7)).sin().max(0.0).powf(0.8);
            out.dots.push(Dot {
                x,
                y,
                z: 2.0,
                r: unit * (1.2 + 2.8 * bushy),
                white: 0.5 - 0.42 * u,
                a: w.lit,
                heat: if u < 0.72 {
                    1.0
                } else {
                    1.0 - (u - 0.72) / 0.28 * 0.85
                },
            });
        }
    }
    if fx.spark > 0.01 {
        // the tool call: a spark that leaves the core, holds an orbit just off the sphere and falls back in
        let reach = SPARK_ORBIT * fx.size * ease_out(fx.spark);
        let turn = ((fx.wall * 2.8) % f64::from(TAU)) as f32 - 0.9;
        let shown = ease_out(fx.reveal);
        for k in 0..5 {
            let kf = k as f32;
            let a = turn - 0.2 * kf * (0.4 + 0.6 * fx.spark);
            out.dots.push(Dot {
                x: c + a.cos() * reach,
                y: c + a.sin() * reach * 0.96,
                z: 3.0,
                r: unit * 3.2 * (0.6 + 0.4 * fx.spark) * 0.78_f32.powf(kf),
                white: 0.08,
                a: (fx.spark * 3.0).min(1.0) * 0.62_f32.powf(kf) * shown,
                heat: 1.0,
            });
        }
    }
}

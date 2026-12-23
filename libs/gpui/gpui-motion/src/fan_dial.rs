//! Fan dial: a small radial picker that blooms out of the control whose choice just changed. A half-disc fan opens
//! below the control's foot, one sector per choice laid left to right, each marked by a glyph of nine dots; its rim
//! unrolls left to right as it opens, a needle swings on a spring from the old choice to the new one, overshoots once
//! and settles, the chosen sector lights, and a tick ring and an inner ring turn against each other. Then the whole
//! fan folds back into the control. It runs once per change of choice, never on a timer, and nothing draws at rest.
//!
//! - [`FanDial::pose`]: the fan at a moment (how far open, the needle's angle, how lit the chosen sector is, how far
//!   the rings have turned), a pure function of the time since the change; none before it and once folded.
//! - [`FanDial::marks`]: the fan at a pose as boxes a host fills in its own colors (the backing plate, the rim, the
//!   glyphs, the rings, the needle and its hub), each with a [`FanMarkKind`] and how lit it is.
//! - [`FanDial::reach`] and [`FanDial::open_bounds`]: the farthest any mark lands from the pivot and the box the open
//!   fan covers, so a host can place it where it covers nothing it must not.
//! - [`FanDial::spring`] and [`sector_angle`]: the needle's spring and each sector's middle, plain numbers.
//! - [`place`] and [`FanDial::clears`]: the largest fan, below one of the feet a host offers, whose open bounds stay
//!   inside the host's box and cover none of the boxes it must keep clear (its labels), or none.
//!
//! Plain numbers, no toolkit and no colors. Our own design, first drawn out of a page's look button and moved here so
//! any picker with a handful of choices can bloom one.

use std::f32::consts::PI;

use crate::easing::smoothstep;

/// How long a fan dial lasts, open to folded, seconds.
pub const FAN_DIAL_SECS: f32 = 1.1;

/// A fan dial's shape and timing, in the host's own units and seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FanDial {
    /// The rim's radius when open.
    pub radius: f32,
    /// The size of the marks (dots, ring gaps, glyph pitch) against a fan 112 units wide at the rim: `radius / 112`,
    /// kept between 0.7 and 1 so a small fan's dots stay visible.
    pub unit: f32,
    /// Open to folded, seconds.
    pub secs: f32,
    /// How long the fan takes to open, seconds.
    pub open_secs: f32,
    /// When the needle is let go, seconds.
    pub swing_from: f32,
    /// When the fan starts to fold, seconds.
    pub fold_from: f32,
    /// When the chosen sector starts to light, and when it is fully lit, seconds.
    pub lit_from: f32,
    pub lit_to: f32,
    /// The needle's spring: its natural frequency (rad/s) and damping ratio.
    pub spring_w: f32,
    pub spring_z: f32,
}

/// The fan at one moment: how far open (0 folded, 1 open), the needle's angle (radians, 0 right, PI/2 straight down,
/// PI left, y growing down), how lit the chosen sector is (0 to 1) and how far the rings have turned (seconds).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FanPose {
    pub open: f32,
    pub needle: f32,
    pub lit: f32,
    pub spin: f32,
}

/// What a [`FanMark`] is, so a host colors it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FanMarkKind {
    /// A row of the backing plate, a half-disc under the fan that hides what is behind it.
    Plate,
    /// A dot of a sector's arc on the rim.
    Rim,
    /// A dot of a sector's glyph.
    Glyph,
    /// A dot of the tick ring outside the rim; a long tick carries an outer dot.
    Tick,
    TickOuter,
    /// A dot of the inner ring, turning the other way.
    Inner,
    /// A dot of the needle's shaft, and of its hot tip.
    Needle,
    NeedleTip,
    /// The hub at the pivot, and its core.
    Hub,
    HubCore,
}

/// One mark of the fan: a box from its top-left corner, how strongly a host fills it (its alpha, the fan's opening
/// included), and how lit it is (up to 1 on the chosen sector once the needle has landed, else 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FanMark {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub kind: FanMarkKind,
    pub alpha: f32,
    pub lit: f32,
}

/// Sector `i`'s middle of `n`: the fan spans the lower half from the left (PI) to the right (0), y growing down.
pub fn sector_angle(i: usize, n: usize) -> f32 {
    PI - (i as f32 + 0.5) * PI / n.max(1) as f32
}

/// The rim dots each sector's arc is cut into.
const PER_SECTOR: usize = 22;
/// The tick ring's ticks and the inner ring's dots, round the whole circle (only the lower half shows).
const TICKS: usize = 48;
const INNER: usize = 30;
/// The needle's dots, hub to tip.
const NEEDLE_STEPS: usize = 18;

/// A square mark `side` wide centered on (x, y).
fn dot(x: f32, y: f32, side: f32, kind: FanMarkKind, alpha: f32, lit: f32) -> FanMark {
    FanMark {
        x: x - side * 0.5,
        y: y - side * 0.5,
        w: side,
        h: side,
        kind,
        alpha,
        lit,
    }
}

impl FanDial {
    /// A fan `radius` units at the rim, opening in 0.28 s, its needle let go at 0.1 s on a spring that overshoots once
    /// and settles by about 0.5 s, lit from 0.32 to 0.5 s, folding from 0.8 s and gone at [`FAN_DIAL_SECS`].
    pub fn new(radius: f32) -> FanDial {
        FanDial {
            radius,
            unit: (radius / 112.0).clamp(0.7, 1.0),
            secs: FAN_DIAL_SECS,
            open_secs: 0.28,
            swing_from: 0.1,
            fold_from: 0.8,
            lit_from: 0.32,
            lit_to: 0.5,
            spring_w: 16.0,
            spring_z: 0.38,
        }
    }

    /// The needle's spring from 1 to 0, `tau` seconds after it is let go: no speed at the start, one overshoot at
    /// this damping.
    pub fn spring(&self, tau: f32) -> f32 {
        if tau <= 0.0 {
            return 1.0;
        }
        let (w, z) = (self.spring_w, self.spring_z.clamp(0.0, 0.999));
        let wd = w * (1.0 - z * z).sqrt();
        (-z * w * tau).exp() * ((wd * tau).cos() + z * w / wd * (wd * tau).sin())
    }

    /// Whether the fan is still out `elapsed` seconds after the change.
    pub fn needs_frame(&self, elapsed: f64) -> bool {
        (0.0..f64::from(self.secs)).contains(&elapsed)
    }

    /// The fan `elapsed` seconds after a change from choice `from` to choice `to` of `n`; none before it begins and
    /// once it has folded.
    pub fn pose(&self, from: usize, to: usize, n: usize, elapsed: f64) -> Option<FanPose> {
        let t = elapsed as f32;
        if !(0.0..self.secs).contains(&t) {
            return None;
        }
        let opening = 1.0 - (1.0 - (t / self.open_secs.max(1e-3)).clamp(0.0, 1.0)).powi(3);
        let fold = 1.0 - smoothstep(self.fold_from, self.secs, t);
        let (a, b) = (sector_angle(from, n), sector_angle(to, n));
        Some(FanPose {
            open: opening * fold,
            // the fan's two ends are stops: a long swing's overshoot rests against the end, never rises past it
            needle: (b + (a - b) * self.spring(t - self.swing_from)).clamp(0.0, PI),
            lit: smoothstep(self.lit_from, self.lit_to, t) * fold,
            spin: t,
        })
    }

    /// The farthest any mark reaches from the pivot when the fan is fully open: the tick ring's outer dots.
    pub fn reach(&self) -> f32 {
        self.radius + 11.0 * self.unit + 0.7 * self.unit
    }

    /// The box `[x, y, w, h]` the fully open fan covers below a pivot at `(px, py)`: the lower half of a disc of
    /// [`FanDial::reach`] round it, and the hub's half above the pivot.
    pub fn open_bounds(&self, px: f32, py: f32) -> [f32; 4] {
        let r = self.reach();
        let up = 2.5 * self.unit;
        [px - r, py - up, 2.0 * r, r + up]
    }

    /// The fan's marks at `pose` for a pivot at `(px, py)`, the chosen choice `to` of `n`, appended to `out` back to
    /// front (the plate first, the hub last). `glyphs` gives each sector's glyph as nine dots row by row (the top-left
    /// dot the highest bit), repeated if there are fewer than `n`; none if it is empty. Nothing while folded.
    pub fn marks(
        &self,
        (px, py): (f32, f32),
        pose: &FanPose,
        to: usize,
        n: usize,
        glyphs: &[u16],
        out: &mut Vec<FanMark>,
    ) {
        let u = self.unit;
        let r = self.radius * pose.open;
        if r < 3.0 * u || n == 0 {
            return;
        }
        let a = pose.open.min(1.0);
        // the backing plate, in rows, so the fan reads over anything behind it
        let (plate, row) = (r + 7.0 * u, 2.0 * u);
        let mut y = 0.0;
        while y < plate {
            let hw = (plate * plate - y * y).max(0.0).sqrt();
            out.push(FanMark {
                x: px - hw,
                y: py + y,
                w: hw * 2.0,
                h: row.min(plate - y),
                kind: FanMarkKind::Plate,
                alpha: a,
                lit: 0.0,
            });
            y += row;
        }
        let span = PI / n as f32;
        for i in 0..n {
            let lit = if i == to { pose.lit } else { 0.0 };
            // the rim: the sector's arc of dots, a gap at its ends, unrolled left to right as the fan opens
            for j in 0..PER_SECTOR {
                let v = (j as f32 + 0.5) / PER_SECTOR as f32;
                if !(0.07..0.93).contains(&v) {
                    continue;
                }
                let ang = PI - (i as f32 + v) * span;
                if (PI - ang) / PI > pose.open * 1.25 {
                    continue;
                }
                out.push(dot(
                    px + r * ang.cos(),
                    py + r * ang.sin(),
                    (1.7 + 0.9 * lit) * u,
                    FanMarkKind::Rim,
                    a * (0.6 + 0.4 * lit),
                    lit,
                ));
            }
            // the glyph, inside the rim on the sector's middle
            if glyphs.is_empty() {
                continue;
            }
            let mid = sector_angle(i, n);
            let (gx, gy) = (px + 0.7 * r * mid.cos(), py + 0.7 * r * mid.sin());
            // a glyph shows once its top row clears the pivot's line (early in the bloom, or on a sector lying close
            // to the fan's ends, it would poke up past the hub into whatever sits above the control)
            if gy - py < 2.25 * u {
                continue;
            }
            let bits = glyphs[i % glyphs.len()];
            for k in 0..9u16 {
                if bits & (1 << (8 - k)) == 0 {
                    continue;
                }
                let (cx, cy) = (f32::from(k % 3) - 1.0, f32::from(k / 3) - 1.0);
                out.push(dot(
                    gx + cx * 3.6 * u,
                    gy + cy * 3.6 * u,
                    2.3 * u,
                    FanMarkKind::Glyph,
                    a * (0.45 + 0.55 * lit),
                    lit,
                ));
            }
        }
        // the tick ring outside the rim, turning clockwise; only its lower half shows
        for k in 0..TICKS {
            let ang = k as f32 / TICKS as f32 * 2.0 * PI + pose.spin * 0.9;
            if ang.sin() < 0.02 {
                continue;
            }
            let long = k % 4 == 0;
            let rr = r + 7.0 * u;
            let (side, strength) = if long { (2.0 * u, 0.7) } else { (1.1 * u, 0.4) };
            out.push(dot(
                px + rr * ang.cos(),
                py + rr * ang.sin(),
                side,
                FanMarkKind::Tick,
                a * strength,
                0.0,
            ));
            if long {
                let rr = r + 11.0 * u;
                out.push(dot(
                    px + rr * ang.cos(),
                    py + rr * ang.sin(),
                    1.4 * u,
                    FanMarkKind::TickOuter,
                    a * 0.5,
                    0.0,
                ));
            }
        }
        // the inner ring, turning the other way
        for k in 0..INNER {
            let ang = k as f32 / INNER as f32 * 2.0 * PI - pose.spin * 1.4;
            if ang.sin() < 0.02 || k % 5 == 4 {
                continue;
            }
            let rr = 0.42 * r;
            out.push(dot(
                px + rr * ang.cos(),
                py + rr * ang.sin(),
                1.3 * u,
                FanMarkKind::Inner,
                a * 0.35,
                0.0,
            ));
        }
        // the needle from the hub to the rim, its tip hot
        for s in 1..=NEEDLE_STEPS {
            let v = s as f32 / NEEDLE_STEPS as f32;
            let rr = 6.0 * u + (r - 12.0 * u).max(0.0) * v;
            let tip = v > 0.85;
            let (side, kind) = if tip {
                (2.6 * u, FanMarkKind::NeedleTip)
            } else {
                (1.6 * u, FanMarkKind::Needle)
            };
            out.push(dot(
                px + rr * pose.needle.cos(),
                py + rr * pose.needle.sin(),
                side,
                kind,
                a * (0.5 + 0.5 * v),
                0.0,
            ));
        }
        out.push(dot(px, py, 5.0 * u, FanMarkKind::Hub, a, 0.0));
        out.push(dot(px, py, 2.2 * u, FanMarkKind::HubCore, a, 0.0));
    }

    /// Whether the fully open fan below a pivot at `(px, py)` stays inside `within` and covers none of `keep_clear`
    /// (boxes `[x, y, w, h]`; touching an edge is not covering).
    pub fn clears(&self, (px, py): (f32, f32), keep_clear: &[[f32; 4]], within: [f32; 4]) -> bool {
        let b = self.open_bounds(px, py);
        let inside = b[0] >= within[0]
            && b[1] >= within[1]
            && b[0] + b[2] <= within[0] + within[2]
            && b[1] + b[3] <= within[1] + within[3];
        inside && keep_clear.iter().all(|k| !overlaps(b, *k))
    }
}

/// Where a placed fan dial blooms: which of the offered feet it hangs from, that pivot, and the fan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FanPlace {
    pub foot: usize,
    pub pivot: (f32, f32),
    pub dial: FanDial,
}

/// The step the placement searches radii by, in the host's units.
const PLACE_STEP: f32 = 0.5;

/// Places a fan dial where it covers nothing it must not: below one of `feet` (the pivots a host offers, the
/// control's foot first), the largest rim radius from `max` down to `min` whose open fan stays inside `within` and
/// covers none of `keep_clear` (a host's labels and words, padded as it likes). The largest radius wins; on a tie, the
/// earlier foot. None when no foot fits even `min`, so a host can fall back to a still picker.
pub fn place(
    feet: &[(f32, f32)],
    keep_clear: &[[f32; 4]],
    within: [f32; 4],
    min: f32,
    max: f32,
) -> Option<FanPlace> {
    let mut best: Option<FanPlace> = None;
    for (foot, &pivot) in feet.iter().enumerate() {
        let mut r = max;
        while r >= min {
            let dial = FanDial::new(r);
            if dial.clears(pivot, keep_clear, within) {
                if best.is_none_or(|b| r > b.dial.radius) {
                    best = Some(FanPlace { foot, pivot, dial });
                }
                break;
            }
            r -= PLACE_STEP;
        }
    }
    best
}

/// Whether two boxes `[x, y, w, h]` share any area (an edge alone is not).
fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

#[cfg(test)]
#[path = "fan_dial_tests.rs"]
mod tests;

//! Ours: the dot-matrix look. The stage's loose dots are not drawn: each one deposits its ink into the cells of a fixed
//! lattice around it, and the lattice is what is drawn. A cell's light rises fast and dies slowly (a phosphor), so a
//! moving dot leaves a short trail and a change of state cross-fades by itself; a cell's dot only grows, shrinks and
//! fades in place, so nothing crosses a pixel centre and nothing shimmers, at any size.
//!
//! The lattice is a diamond one (a square grid's every other cell, a halftone screen's 45 degrees), whole device
//! pixels wide, with a cell on the orb's centre, so it mirrors and every dot is rasterised alike. A dot grows with its
//! cell's light; the unlit cells are a faint panel behind. The exposure follows the state (a sparse one, a tail on a
//! ring, is lit as well as a dense globe) and eases, the way an eye does.

use super::{Linework, Mark, Marks, MIN_DOT_RADIUS, SKIP_ALPHA};
use std::f32::consts::{PI, SQRT_2};

/// Seconds a cell takes to light and to die.
const ATTACK: f32 = 0.045;
const RELEASE: f32 = 0.13;
/// The exposure: the mean light of the lit cells it aims for (as deposited energy), its limits and its ease.
const EXPOSURE: f32 = 0.4;
const GAIN: [f32; 2] = [0.7, 6.0];
const ADAPT: f32 = 0.35;
/// How much the voice at full level drives the panel past its exposure.
const DRIVE: f32 = 0.7;
/// The unlit panel's alpha.
const PANEL: f32 = 0.13;
/// The lattice stops this many sizes from the centre.
const REACH: f32 = 0.47;

/// The lattice at a size: the underlying square grid's cell side in logical pixels (a whole number of device pixels)
/// and its cells a side (odd: a cell sits on the centre). Neighbouring dots are a cell's diagonal apart.
fn layout(size: f32, scale: f32) -> (f32, usize) {
    let scale = if scale.is_finite() {
        scale.max(1.0)
    } else {
        1.0
    };
    // seven dots across a 20 px orb, twenty across the orb window's 130
    let pitch = 0.8 * size.max(1.0).powf(0.43);
    let q = (pitch / SQRT_2 * scale).round().max(2.0) / scale;
    let half = (size / (2.0 * q)).floor().max(1.0) as usize;
    (q, 2 * half + 1)
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Field {
    key: Option<(u32, u32)>,
    size: f32,
    q: f32,
    n: usize,
    /// The cells drawn: index, centre.
    cells: Vec<(u32, f32, f32)>,
    /// Each cell's light, heat and depth ink, eased.
    v: Vec<f32>,
    h: Vec<f32>,
    w: Vec<f32>,
    /// This frame's deposits: energy, and energy times heat and ink.
    e: Vec<f32>,
    eh: Vec<f32>,
    ew: Vec<f32>,
    /// The exposure's gain (0: not set yet).
    gain: f32,
    live: bool,
}

impl Field {
    /// Lay the lattice out for `size` at `scale` (a change of either starts it dark).
    pub(crate) fn fit(&mut self, size: f32, scale: f32) {
        let key = (size.to_bits(), scale.to_bits());
        if self.key == Some(key) {
            return;
        }
        let (q, n) = layout(size, scale);
        (self.q, self.n, self.size) = (q, n, size);
        self.key = Some(key);
        self.cells.clear();
        let (c, mid) = (size / 2.0, (n as f32 - 1.0) / 2.0);
        for j in 0..n {
            for i in (j % 2..n).step_by(2) {
                let (x, y) = (c + (i as f32 - mid) * q, c + (j as f32 - mid) * q);
                if ((x - c).powi(2) + (y - c).powi(2)).sqrt() <= REACH * size {
                    self.cells.push(((j * n + i) as u32, x, y));
                }
            }
        }
        for buf in [
            &mut self.v,
            &mut self.h,
            &mut self.w,
            &mut self.e,
            &mut self.eh,
            &mut self.ew,
        ] {
            buf.clear();
            buf.resize(n * n, 0.0);
        }
        (self.gain, self.live) = (0.0, false);
    }

    /// Dark at once (a host at rest).
    pub(crate) fn clear(&mut self) {
        for buf in [
            &mut self.v,
            &mut self.h,
            &mut self.e,
            &mut self.eh,
            &mut self.ew,
        ] {
            buf.fill(0.0);
        }
        (self.gain, self.live) = (0.0, false);
    }

    /// Some cell is still lit.
    pub(crate) fn live(&self) -> bool {
        self.live
    }

    pub(crate) fn centres(&self) -> impl Iterator<Item = [f32; 2]> + '_ {
        self.cells.iter().map(|&(_, x, y)| [x, y])
    }

    /// Ink at a point, shared between the four lattice cells around it. The diamond lattice is a square one turned
    /// 45 degrees: (u, v) are its axes.
    fn deposit(&mut self, x: f32, y: f32, e: f32, heat: f32, white: f32) {
        let (c, mid, n) = (self.size / 2.0, (self.n as f32 - 1.0) / 2.0, self.n as f32);
        let (gx, gy) = ((x - c) / self.q, (y - c) / self.q);
        let (u, v) = ((gx + gy) * 0.5, (gx - gy) * 0.5);
        let (u0, v0) = (u.floor(), v.floor());
        let (fu, fv) = (u - u0, v - v0);
        for (du, wu) in [(0.0, 1.0 - fu), (1.0, fu)] {
            for (dv, wv) in [(0.0, 1.0 - fv), (1.0, fv)] {
                let (uu, vv) = (u0 + du, v0 + dv);
                let (i, j) = (uu + vv + mid, uu - vv + mid);
                if i < 0.0 || j < 0.0 || i >= n || j >= n {
                    continue;
                }
                let k = j as usize * self.n + i as usize;
                let part = e * wu * wv;
                self.e[k] += part;
                self.eh[k] += part * heat;
                self.ew[k] += part * white;
            }
        }
    }

    /// The stage's ink onto the lattice.
    pub(crate) fn splat(&mut self, stage: &Linework) {
        let area = 2.0 * self.q * self.q;
        for d in &stage.dots {
            let e = d.a.clamp(0.0, 1.0) * PI * d.r * d.r / area;
            if e > 0.0 && e.is_finite() {
                self.deposit(d.x, d.y, e, d.heat, d.white);
            }
        }
        for l in &stage.lines {
            let len = ((l.x2 - l.x1).powi(2) + (l.y2 - l.y1).powi(2)).sqrt();
            let steps = (len / (self.q * 0.5)).ceil().clamp(1.0, 64.0);
            let e = l.a.clamp(0.0, 1.0) * l.w * len / area / steps;
            if !(e > 0.0 && e.is_finite()) {
                continue;
            }
            for k in 0..steps as usize {
                let t = (k as f32 + 0.5) / steps;
                self.deposit(
                    l.x1 + (l.x2 - l.x1) * t,
                    l.y1 + (l.y2 - l.y1) * t,
                    e,
                    0.0,
                    l.white,
                );
            }
        }
    }

    /// One step of the phosphor: every cell eases toward what was deposited (`instant`: it is there at once, the
    /// Reduce Motion still), and the deposits are spent. `level`: the voice, which drives the panel harder.
    pub(crate) fn step(&mut self, dt: f32, instant: bool, level: f32) {
        let rate = |seconds: f32| {
            if instant {
                1.0
            } else {
                1.0 - (-dt.max(0.0) / seconds).exp()
            }
        };
        let (up, down) = (rate(ATTACK), rate(RELEASE));
        // the exposure: the lit cells' mean energy, brought to the same light whatever the state
        let (mut sum, mut lit) = (0.0_f32, 0usize);
        for &(k, ..) in &self.cells {
            let e = self.e[k as usize];
            if e > 1e-3 {
                sum += e;
                lit += 1;
            }
        }
        if lit > 0 {
            let want = (EXPOSURE / (sum / lit as f32)).clamp(GAIN[0], GAIN[1]);
            if self.gain <= 0.0 {
                self.gain = want;
            } else {
                self.gain += (want - self.gain) * rate(ADAPT);
            }
        }
        let gain = self.gain.max(GAIN[0]) * (1.0 + DRIVE * level.clamp(0.0, 1.0));
        let mut live = false;
        for &(k, ..) in &self.cells {
            let k = k as usize;
            let e = self.e[k];
            let target = 1.0 - (-e * gain).exp();
            let was = self.v[k];
            self.v[k] += (target - was) * if target > was { up } else { down };
            if e > 1e-4 {
                let (heat, white) = (self.eh[k] / e, self.ew[k] / e);
                if was <= 0.0 {
                    (self.h[k], self.w[k]) = (heat, white);
                } else {
                    self.h[k] += (heat - self.h[k]) * up;
                    self.w[k] += (white - self.w[k]) * up;
                }
            } else {
                self.h[k] -= self.h[k] * down;
            }
            if self.v[k] < 0.012 {
                self.v[k] = 0.0;
            } else {
                live = true;
            }
        }
        self.e.fill(0.0);
        self.eh.fill(0.0);
        self.ew.fill(0.0);
        self.live = live;
    }

    /// The lattice as marks. `panel`: how much of the unlit panel shows (the bloom and the fold).
    pub(crate) fn emit(&self, scale: f32, panel: f32, out: &mut Marks) {
        out.clear();
        let dev = if scale.is_finite() {
            scale.max(1.0)
        } else {
            1.0
        };
        let pitch = self.q * SQRT_2;
        let (r_max, r_min) = (pitch * 0.47, (pitch * 0.11).max(MIN_DOT_RADIUS / dev));
        for &(k, x, y) in &self.cells {
            let k = k as usize;
            let v = self.v[k];
            let lit = (v * 3.0).min(1.0).powf(0.8);
            let a = PANEL * panel * (1.0 - lit) + lit;
            if a < SKIP_ALPHA {
                continue;
            }
            out.marks.push(Mark {
                x,
                y,
                // a little steeper than a halftone's square root: a dim cell stays small, so a dense state keeps its form
                r: r_min + (r_max - r_min) * v.powf(0.8),
                white: 0.7 + (self.w[k] - 0.7) * lit,
                heat: self.h[k] * lit,
                a,
            });
        }
    }
}

/// The centres of the cells the dot matrix draws on at `size` logical pixels and `scale` device pixels a logical
/// one. A mark of that look is only ever at one of them.
pub fn lattice(size: f32, scale: f32) -> Vec<[f32; 2]> {
    let mut field = Field::default();
    field.fit(
        super::resolve(super::ThinkingState::Working, size).size,
        scale,
    );
    field.centres().collect()
}

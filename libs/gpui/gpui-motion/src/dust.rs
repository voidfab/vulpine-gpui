//! Dust, a list row that leaves by coming apart. A front crosses the row from its left edge; behind it the row is gone
//! and in its place the grains it shed drift right and fade, a few rising or sinking a little; once the last grain is
//! out the row's space closes. The list's store of what left ([`Leaving`]) gives every row back on one press, in the
//! order they went.
//!
//! - [`Dust::frame`]: at a progress (0 to 1) how much of the row, from the left, is hidden, and how much of its height
//!   is still held.
//! - [`Dust::grains`]: the grains loose at a progress over a box: where each came from, where it is, its size and its
//!   light. A grain sits on a grid of sites (a site sheds a grain or not by its own hash), comes loose when the front
//!   reaches it (leaned early or late by its hash, so the front is ragged) and lives a fixed share of the run.
//! - A frame never sheds more than [`MAX_GRAINS`]: a large box spreads its sites out ([`Dust::pitch_for`]).
//! - [`Leaving`]: rows on their way out and gone, keyed by the host's own id, on a clock in seconds the host gives (a
//!   still window lets a row go at once, with no run).
//!
//! The reference was a short screen recording of a dark list card (a private reference): a row's trash button turned
//! it to specks that blew off to the right, the rows below closed up, and the header counted the rows to restore.
//! Re-derived here from watching it; nothing of it is copied. Plain data, no toolkit: the host draws the grains
//! (vulpine-gpui-components' `dust`).

use crate::cellfx::mix;
use crate::easing::smoothstep;

/// The most grains a frame sheds, whatever the row's size: a grain is one quad (two triangles), so a frame is at most
/// 900 quads, 1,800 triangles.
pub const MAX_GRAINS: usize = 900;

/// How long a row takes to leave, from the press to its space closed, in seconds.
pub const RUN_SECS: f64 = 1.4;

/// A row coming apart, as shares of its run (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dust {
    /// The share of the run the front takes to cross the row.
    pub sweep: f32,
    /// The share of the run a grain lives once loose.
    pub life: f32,
    /// The share of the run over which the row's space closes (after the last grain is out).
    pub collapse: (f32, f32),
    /// How far a grain's release leans early or late by its hash, as a share of the crossing.
    pub ragged: f32,
    /// The distance between grain sites, in px (raised for a large box, [`Dust::pitch_for`]).
    pub pitch: f32,
    /// The share of sites that shed a grain.
    pub density: f32,
    /// How far a grain travels over its life, in px: right (the fastest grain), and up or down at most.
    pub drift: (f32, f32),
    /// Picks the hashes: the same seed sheds the same dust each time.
    pub seed: u32,
}

/// What the row shows at a progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Erosion {
    /// How much of the row's width, from its left edge, is gone (0 to 1).
    pub hidden: f32,
    /// How much of the row's height is still held (1 to 0).
    pub height: f32,
}

/// A grain loose at a progress, in px in the row's box (it may have drifted past the box's right edge).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speck {
    /// Where it came loose.
    pub from: (f32, f32),
    pub x: f32,
    pub y: f32,
    /// Its side, in px (1 or 2).
    pub size: f32,
    /// Its light, 0 to 1 (the host's ink at this share of its alpha).
    pub alpha: f32,
}

impl Dust {
    /// The reference's dust: the front crosses in 40 % of the run, a grain lives 32 %, the space closes over the last
    /// quarter; grains every 3 px, a little under half of them shed, drifting up to 120 px right.
    pub const ROW: Dust = Dust {
        sweep: 0.4,
        life: 0.32,
        collapse: (0.74, 1.0),
        ragged: 0.1,
        pitch: 3.0,
        density: 0.45,
        drift: (120.0, 10.0),
        seed: 0x1d54_0004,
    };

    /// The row at progress `t` (not a number: the start).
    #[must_use]
    pub fn frame(&self, t: f32) -> Erosion {
        let t = progress(t);
        let ragged = self.ragged.clamp(0.0, 0.9);
        let crossed = if self.sweep > 0.0 {
            t / self.sweep
        } else {
            1.0
        };
        let hidden = ((crossed - ragged * 0.5) / (1.0 - ragged)).clamp(0.0, 1.0);
        let hidden = if crossed >= 1.0 { 1.0 } else { hidden };
        let (from, to) = self.collapse;
        let height = if t >= to {
            0.0
        } else {
            1.0 - smoothstep(from, to.max(from + f32::EPSILON), t)
        };
        Erosion { hidden, height }
    }

    /// Whether the run is over at `t` (the row gone and its space closed).
    #[must_use]
    pub fn at_rest(&self, t: f32) -> bool {
        progress(t) >= 1.0
    }

    /// The distance between sites over a `size` box: the pitch, raised so the box sheds at most [`MAX_GRAINS`].
    #[must_use]
    pub fn pitch_for(&self, size: (f32, f32)) -> f32 {
        let pitch = self.pitch.max(1.0);
        let Some((w, h)) = usable(size) else {
            return pitch;
        };
        let shed = (w / pitch) * (h / pitch) * self.density.clamp(0.0, 1.0);
        if shed <= MAX_GRAINS as f32 {
            pitch
        } else {
            pitch * (shed / MAX_GRAINS as f32).sqrt() * 1.01
        }
    }

    /// How many sites a `size` box has at its pitch (none for a box of no size).
    #[must_use]
    pub fn sites(&self, size: (f32, f32)) -> usize {
        let Some((w, h)) = usable(size) else {
            return 0;
        };
        let pitch = self.pitch_for(size);
        ((w / pitch).ceil() as usize) * ((h / pitch).ceil() as usize)
    }

    /// The grains loose at progress `t` over a `size` box, into `out` (cleared first; a host keeps one buffer).
    pub fn grains(&self, size: (f32, f32), t: f32, out: &mut Vec<Speck>) {
        out.clear();
        let Some((w, h)) = usable(size) else {
            return;
        };
        if t.is_nan() {
            return;
        }
        let t = progress(t);
        let (sweep, life) = (self.sweep.max(f32::EPSILON), self.life.max(f32::EPSILON));
        if t <= 0.0 || t >= sweep + life {
            return;
        }
        let pitch = self.pitch_for(size);
        let (cols, rows) = ((w / pitch).ceil() as u32, (h / pitch).ceil() as u32);
        let ragged = self.ragged.clamp(0.0, 0.9);
        let density = self.density.clamp(0.0, 1.0);
        for row in 0..rows {
            for col in 0..cols {
                if out.len() >= MAX_GRAINS {
                    return;
                }
                let index = row.wrapping_mul(0x9e37) ^ col.wrapping_mul(0x85eb_ca6b);
                let hash =
                    |salt: u32| unit(mix(index ^ self.seed ^ salt.wrapping_mul(0x27d4_eb2d)));
                if hash(1) >= density {
                    continue;
                }
                let from = (
                    ((col as f32 + hash(2)) * pitch).min(w),
                    ((row as f32 + hash(3)) * pitch).min(h),
                );
                let order = (1.0 - ragged) * (from.0 / w) + ragged * hash(4);
                let age = (t - order * sweep) / life;
                if !(0.0..1.0).contains(&age) {
                    continue;
                }
                // The wind picks it up: slow at first, faster as it goes; some grains are carried further than others.
                let speed = 0.45 + 0.55 * hash(5);
                let lift = hash(6) * 2.0 - 1.0 - 0.15;
                let x = from.0 + self.drift.0 * speed * age.powf(1.4);
                let y = from.1 + (self.drift.1 * lift * age).clamp(-self.drift.1, self.drift.1);
                let light = 0.35 + 0.65 * hash(7);
                out.push(Speck {
                    from,
                    x,
                    y,
                    size: if hash(8) < 0.22 { 2.0 } else { 1.0 },
                    alpha: (light * (1.0 - age).powf(1.3)).clamp(0.0, 1.0),
                });
            }
        }
    }
}

/// Rows on their way out (with when each started) and gone, in the order they went.
#[derive(Clone, Debug)]
pub struct Leaving<K> {
    run_secs: f64,
    going: Vec<(K, f64)>,
    gone: Vec<K>,
    /// Every row removed and not restored, in the order it went (going and gone).
    order: Vec<K>,
}

impl<K: Clone + PartialEq> Leaving<K> {
    /// A store whose rows take `run_secs` to leave.
    #[must_use]
    pub fn new(run_secs: f64) -> Leaving<K> {
        Leaving {
            run_secs: if run_secs.is_finite() && run_secs > 0.0 {
                run_secs
            } else {
                RUN_SECS
            },
            going: Vec::new(),
            gone: Vec::new(),
            order: Vec::new(),
        }
    }

    /// The row `key` starts to leave at `now` (seconds), or is gone at once in a `still` window. A row already
    /// leaving or gone is left as it is.
    pub fn remove(&mut self, key: K, now: f64, still: bool) {
        if self.hides(&key) {
            return;
        }
        self.order.push(key.clone());
        if still {
            self.gone.push(key);
        } else {
            self.going.push((key, now));
        }
    }

    /// How far through its run the row `key` is at `now` (0 to 1); none for a row not on its way out.
    #[must_use]
    pub fn progress(&self, key: &K, now: f64) -> Option<f32> {
        self.going
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, at)| ((now - at) / self.run_secs).clamp(0.0, 1.0) as f32)
    }

    /// Whether the row `key` is leaving or gone (the host draws it dissolving, or not at all).
    #[must_use]
    pub fn hides(&self, key: &K) -> bool {
        self.order.contains(key)
    }

    /// Whether the row `key` has gone (its run over).
    #[must_use]
    pub fn is_gone(&self, key: &K) -> bool {
        self.gone.contains(key)
    }

    /// The rows whose run is over at `now` go.
    pub fn settle(&mut self, now: f64) {
        let run = self.run_secs;
        let (over, still): (Vec<_>, Vec<_>) = std::mem::take(&mut self.going)
            .into_iter()
            .partition(|(_, at)| now - at >= run);
        self.going = still;
        self.gone.extend(over.into_iter().map(|(k, _)| k));
    }

    /// How many rows a restore would give back (leaving and gone).
    #[must_use]
    pub fn removed(&self) -> usize {
        self.order.len()
    }

    /// Whether a row is on its way out (the host asks for frames only then).
    #[must_use]
    pub fn moving(&self) -> bool {
        !self.going.is_empty()
    }

    /// Every row back, in the order they went (a row mid-run comes back too); the store is empty after.
    pub fn restore(&mut self) -> Vec<K> {
        self.going.clear();
        self.gone.clear();
        std::mem::take(&mut self.order)
    }
}

fn progress(t: f32) -> f32 {
    if t.is_nan() {
        0.0
    } else {
        t.clamp(0.0, 1.0)
    }
}

fn usable(size: (f32, f32)) -> Option<(f32, f32)> {
    let ok = |v: f32| v.is_finite() && v >= 1.0;
    (ok(size.0) && ok(size.1)).then_some(size)
}

fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / (1u32 << 24) as f32
}

#[cfg(test)]
#[path = "dust_tests.rs"]
mod tests;

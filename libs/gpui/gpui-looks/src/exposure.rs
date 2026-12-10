//! Auto exposure's rules: a picture's brightness measured as a histogram of its log2 luminance with the outliers
//! clipped, an exposure (EV) chosen from that measure, and the eye's adaptation toward it, fast and slow, that settles
//! and then asks for nothing. Pure and library-shaped: no window, no device, nothing of vulpine's. `passes::spd` (the
//! luminance mip pyramid in one dispatch) and `passes::exposure` (the histogram and the exposed picture) run the same
//! rules on the GPU, and their tests hold the GPU to the CPU twins here ([`pyramid`], [`histogram`], [`expose`]).
//!
//! - **Measure.** Each pixel's log2 luminance (Rec. 709 weights, in linear light: an encoded picture is decoded first),
//!   averaged over the real pixels down a mip pyramid (a NaN pixel left out) ([`Layout`], [`pyramid`]); the histogram ([`histogram`], [`BINS`] bins over
//!   [`MIN_LOG2`]..[`MAX_LOG2`]) counts one small mip, each cell weighted toward the picture's centre.
//! - **Choose.** [`clipped_mean_log2`] drops a share of the darkest and brightest entries and averages the rest;
//!   [`Exposure::target`] goes a share of the way from that mean to the key, held to a range.
//! - **Adapt.** [`Eye`] follows the target through two exponential filters, fast and slow, and shows their mean; once
//!   it is within [`SETTLE`] of the target it snaps there and holds: 0 frames at rest. Under Reduce Motion it goes
//!   straight to the target.
//! - **Show.** [`expose`] scales the picture by `2^ev` and, while it brightens, rolls the highlights off above a knee
//!   so a lifted night does not blow out its moon.
//!
//! After kajiya (Copyright (c) 2019 Embark Studios; MIT OR Apache-2.0, taken under MIT; notices
//! `libs/gpui/gpui-looks/LICENSE-kajiya`):
//! the clipped histogram mean is `renderers/post.rs`'s `read_back_histogram` (lines 184-228), the fast and slow
//! filters `world_renderer.rs`'s `DynamicExposureState::update` (lines 224-260), the centre weight
//! `luminance_histogram_calculate.hlsl`'s. The key, the strength, the range, the settle rule and the highlight
//! shoulder are this crate's.

/// The histogram's bins.
pub const BINS: usize = 128;
/// The darkest log2 luminance the histogram tells apart (below it, the first bin).
pub const MIN_LOG2: f32 = -12.0;
/// The brightest (above it, the last bin).
pub const MAX_LOG2: f32 = 4.0;
/// How close the shown exposure must come to the target before it snaps there and rests, EV (a 1.4 % step: unseen).
pub const SETTLE: f32 = 0.02;
/// The longest frame gap the adaptation reads, seconds (a stalled window does not leap in one frame).
pub const MAX_DT: f32 = 0.1;
/// The largest picture side the pyramid measures (64 tiles of 64): a larger picture is shown unexposed.
pub const MAX_SIDE: u32 = 4096;
/// The histogram counts the first mip no wider and no taller than this.
pub const HIST_SIDE: u32 = 128;
/// The pyramid's tile: one workgroup reduces a tile to one value.
pub const TILE: u32 = 64;

/// One scene's exposure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exposure {
    /// Off: the pass steps aside and the picture is the scene's own.
    pub on: bool,
    /// The mean log2 luminance shown at 0 EV (the scene's reference picture).
    pub key_log2: f32,
    /// How far toward the key the exposure goes, 0 (nowhere) to 1 (all the way).
    pub strength: f32,
    /// The most it darkens and the most it brightens, EV.
    pub down: f32,
    pub up: f32,
    /// The shares of the darkest and brightest histogram entries left out of the mean.
    pub clip_low: f32,
    pub clip_high: f32,
    /// How fast the eye adapts: its filters' rates (1 and 1/4 a second) times 2 to this power (kajiya's `speed_log2`).
    pub speed_log2: f32,
    /// How much faster it darkens than it brightens, as a power of 2 (an eye stops down for a bright scene quicker than
    /// it opens up for a dark one, so a night turning to day is not shown blown out for long).
    pub darken_log2: f32,
    /// Where the highlight shoulder begins, luminance 0..1 (a brightened pixel past it rolls off toward white).
    pub knee: f32,
    /// The histogram weights the picture's centre (the subject) over its edges.
    pub centre: bool,
}

impl Exposure {
    /// Off.
    pub const OFF: Exposure = Exposure {
        on: false,
        ..Exposure::SCENE
    };

    /// A general scene: middle grey (18 %) as the key, all the way there within four stops either side, a tenth
    /// clipped at each end, the filters at 4 and 1 a second (a two-stop change settles in under four seconds).
    pub const SCENE: Exposure = Exposure {
        on: true,
        key_log2: -2.473_931_3,
        strength: 1.0,
        down: 4.0,
        up: 4.0,
        clip_low: 0.1,
        clip_high: 0.1,
        speed_log2: 2.0,
        darken_log2: 1.0,
        knee: 0.8,
        centre: true,
    };

    /// The exposure for a picture whose clipped mean log2 luminance is `mean_log2`, EV.
    pub fn target(&self, mean_log2: f32) -> f32 {
        let ev = self.strength.clamp(0.0, 1.0) * (self.key_log2 - mean_log2);
        if ev.is_finite() {
            ev.clamp(-self.down.max(0.0), self.up.max(0.0))
        } else {
            0.0
        }
    }

    /// The slow filter's rate, per second (brightening: the slower way).
    fn slow_rate(&self) -> f32 {
        0.25 * self.speed_log2.exp2()
    }

    /// The fast filter's rate, per second.
    fn fast_rate(&self) -> f32 {
        self.speed_log2.exp2()
    }

    /// The rates' factor for a step toward `target` from `ev`: darkening runs [`Exposure::darken_log2`] faster.
    fn way(&self, ev: f32, target: f32) -> f32 {
        if target < ev {
            self.darken_log2.max(0.0).exp2()
        } else {
            1.0
        }
    }

    /// The longest the eye takes to settle after the target moves by `delta` EV, seconds (the slow filter's time to
    /// come within [`SETTLE`]; the shown mean is nearer still).
    pub fn settle_bound_s(&self, delta: f32) -> f32 {
        let delta = delta.abs();
        if delta <= SETTLE {
            0.0
        } else {
            (delta / SETTLE).ln() / self.slow_rate()
        }
    }
}

impl Default for Exposure {
    fn default() -> Self {
        Exposure::SCENE
    }
}

/// The eye: the exposure shown, adapting to the newest measure (kajiya's fast and slow filters, their mean shown).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eye {
    fast: f32,
    slow: f32,
    mean: Option<f32>,
}

impl Eye {
    /// At 0 EV, nothing measured.
    pub const fn new() -> Eye {
        Eye {
            fast: 0.0,
            slow: 0.0,
            mean: None,
        }
    }

    /// The exposure shown, EV.
    pub fn ev(&self) -> f32 {
        (self.fast + self.slow) * 0.5
    }

    /// The newest measure (the clipped mean log2 luminance), if any came.
    pub fn mean(&self) -> Option<f32> {
        self.mean
    }

    /// The newest measure.
    pub fn measured(&mut self, mean_log2: f32) {
        if mean_log2.is_finite() {
            self.mean = Some(mean_log2);
        }
    }

    /// Where the eye is going under `x`, once something was measured.
    pub fn target(&self, x: &Exposure) -> Option<f32> {
        self.mean.map(|m| x.target(m))
    }

    /// One frame `dt` seconds after the last: both filters toward the target (straight there with `snap`, Reduce
    /// Motion's), and once the shown exposure is within [`SETTLE`] of it, there. Answers the exposure shown.
    pub fn step(&mut self, x: &Exposure, dt: f32, snap: bool) -> f32 {
        let Some(target) = self.target(x) else {
            return self.ev();
        };
        if snap {
            self.fast = target;
            self.slow = target;
            return target;
        }
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MAX_DT)
        } else {
            0.0
        };
        let dt = dt * x.way(self.ev(), target);
        let t_fast = 1.0 - (-x.fast_rate() * dt).exp();
        self.fast += (target - self.fast) * t_fast;
        let t_slow = 1.0 - (-x.slow_rate() * dt).exp();
        self.slow += (target - self.slow) * t_slow;
        if (self.ev() - target).abs() < SETTLE {
            self.fast = target;
            self.slow = target;
        }
        self.ev()
    }

    /// At the target and holding: the eye asks for no frame.
    pub fn settled(&self, x: &Exposure) -> bool {
        self.target(x)
            .is_some_and(|t| self.fast == t && self.slow == t)
    }

    /// Back to 0 EV, nothing measured (the look turned off).
    pub fn reset(&mut self) {
        *self = Eye::new();
    }
}

/// Whether the pass waits for a frame's own measure, and whether it may rest without one. A GPU that does not
/// answer a wait is waited on once: after that the pass waits no more (no frame blocks again) and rests on the exposure
/// it has, until a measure comes back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Patience {
    stalled: bool,
}

impl Patience {
    /// Wait for this frame's measure: the first (`fresh`, nothing measured yet) or a frame the eye would rest on,
    /// when a measure was encoded (`can_measure`).
    pub fn should_wait(&self, fresh: bool, would_rest: bool, can_measure: bool) -> bool {
        !self.stalled && can_measure && (fresh || would_rest)
    }

    /// The wait ended; `answered`: its measure came back.
    pub fn waited(&mut self, answered: bool) {
        if !answered {
            self.stalled = true;
        }
    }

    /// A measure came back (the GPU answers again).
    pub fn answered(&mut self) {
        self.stalled = false;
    }

    /// A wait went unanswered and none has come back since.
    pub fn stalled(&self) -> bool {
        self.stalled
    }

    /// The pass may answer the scene's own wake: the eye settled with nothing in flight, or the GPU stopped answering
    /// (it rests on the exposure it has rather than ask for frames it cannot measure).
    pub fn may_rest(&self, settled: bool, in_flight: bool) -> bool {
        self.stalled || (settled && !in_flight)
    }
}

/// sRGB's transfer, decoded to linear light, signed (extended sRGB keeps its sign).
pub fn decode(c: f32) -> f32 {
    let a = c.abs();
    let l = if a <= 0.040_45 {
        a / 12.92
    } else {
        ((a + 0.055) / 1.055).powf(2.4)
    };
    l.copysign(c)
}

/// Linear light encoded with sRGB's transfer, signed.
pub fn encode(l: f32) -> f32 {
    let a = l.abs();
    let c = if a <= 0.003_130_8 {
        a * 12.92
    } else {
        1.055 * a.powf(1.0 / 2.4) - 0.055
    };
    c.copysign(l)
}

/// Rec. 709's luminance of linear RGB.
pub fn luminance(rgb: [f32; 3]) -> f32 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

fn linear_rgb(rgb: [f32; 3], linear: bool) -> [f32; 3] {
    if linear {
        rgb
    } else {
        rgb.map(decode)
    }
}

/// A pixel's log2 luminance as the pyramid's first level holds it (`linear`: the picture is linear light; else
/// encoded sRGB), never under [`MIN_LOG2`]; NaN when its luminance is not finite (the pyramid leaves it out).
pub fn log_lum(rgb: [f32; 3], linear: bool) -> f32 {
    let l = luminance(linear_rgb(rgb, linear));
    if !l.is_finite() {
        return f32::NAN;
    }
    l.max(MIN_LOG2.exp2()).log2()
}

/// The highlight shoulder: `y` past the knee rolled off toward 1, with slope 1 at the knee.
fn shoulder(y: f32, knee: f32) -> f32 {
    let knee = knee.clamp(0.0, 0.99);
    if y <= knee {
        return y;
    }
    let w = 1.0 - knee;
    knee + w * (1.0 - (-(y - knee) / w).exp())
}

/// A pixel exposed by `gain` (`2^ev`): its luminance scaled, hue kept; while brightening, a luminance past the knee
/// rolls off toward white (never under the pixel's own), so highlights hold their detail. Encoded in, encoded out
/// (linear in, linear out with `linear`).
pub fn expose(rgb: [f32; 3], gain: f32, knee: f32, linear: bool) -> [f32; 3] {
    let lin = linear_rgb(rgb, linear);
    let l = luminance(lin);
    let y = l * gain;
    let scale = if l <= 1e-8 || gain <= 1.0 || y <= knee {
        gain
    } else {
        shoulder(y, knee).max(l) / l
    };
    let out = lin.map(|c| c * scale);
    if linear {
        out
    } else {
        out.map(encode)
    }
}

/// Where the pyramid's levels sit in one buffer of floats: level `m` (1..=`levels`) is `ceil(w / 2^m)` by
/// `ceil(h / 2^m)`, the last 1 x 1 (the whole picture's mean log2 luminance).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub size: (u32, u32),
    /// The levels past the picture; the last is 1 x 1.
    pub levels: u32,
    /// The 64 x 64 tiles across and down (the workgroups of the one dispatch; level 6's size).
    pub groups: (u32, u32),
    /// Each level's offset, width and height (`mips[m - 1]` is level `m`).
    pub mips: Vec<(u32, u32, u32)>,
    /// The floats the buffer holds.
    pub floats: u32,
    /// The level the histogram counts.
    pub hist_level: u32,
}

impl Layout {
    /// The layout for a picture of `size` pixels; none for an empty one or one with a side over [`MAX_SIDE`].
    pub fn new(size: (u32, u32)) -> Option<Layout> {
        let (w, h) = size;
        if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
            return None;
        }
        let dims = |m: u32| (w.div_ceil(1 << m), h.div_ceil(1 << m));
        let mut levels = 1;
        while dims(levels) != (1, 1) {
            levels += 1;
        }
        let mut mips = Vec::with_capacity(levels as usize);
        let mut floats = 0;
        for m in 1..=levels {
            let (mw, mh) = dims(m);
            mips.push((floats, mw, mh));
            floats += mw * mh;
        }
        let hist_level = (1..=levels)
            .find(|&m| {
                let (mw, mh) = dims(m);
                mw <= HIST_SIDE && mh <= HIST_SIDE
            })
            .unwrap_or(levels);
        Some(Layout {
            size,
            levels,
            groups: (w.div_ceil(TILE), h.div_ceil(TILE)),
            mips,
            floats,
            hist_level,
        })
    }

    /// Level `m`'s offset, width and height.
    pub fn mip(&self, m: u32) -> (u32, u32, u32) {
        self.mips[(m - 1) as usize]
    }

    /// The whole picture's mean log2 luminance, from a filled buffer.
    pub fn top(&self, mips: &[f32]) -> f32 {
        mips[self.mip(self.levels).0 as usize]
    }
}

/// Four (value, weight) pairs merged in the order the GPU sums them, (0,0), (1,0), (0,1), (1,1): the weighted mean and
/// the weights' sum; no weight at all is [`MIN_LOG2`] with weight 0 (a cell of NaN pixels or past the picture).
fn merge4(a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32)) -> (f32, f32) {
    let w = a.1 + b.1 + c.1 + d.1;
    if w <= 0.0 {
        return (MIN_LOG2, 0.0);
    }
    ((a.0 * a.1 + b.0 * b.1 + c.0 * c.1 + d.0 * d.1) / w, w)
}

/// One stage of the reduction (a 64 x 64 region per tile, read through `fetch` as (value, weight)) down to 1 x 1 a
/// tile, level by level in the GPU's order: each level written where it falls inside the layout's.
fn reduce_stage(
    layout: &Layout,
    out: &mut [f32],
    base: u32,
    tiles: (u32, u32),
    fetch: impl Fn(u32, u32) -> (f32, f32),
) -> Vec<(f32, f32)> {
    let (tw, th) = (tiles.0 * TILE, tiles.1 * TILE);
    let mut prev: Vec<(f32, f32)> = (0..th)
        .flat_map(|y| (0..tw).map(move |x| (x, y)))
        .map(|(x, y)| fetch(x, y))
        .collect();
    let (mut pw, mut ph) = (tw, th);
    for k in 1..=6 {
        let (nw, nh) = (pw / 2, ph / 2);
        let mut next = vec![(0.0, 0.0); (nw * nh) as usize];
        for y in 0..nh {
            for x in 0..nw {
                let at = |dx: u32, dy: u32| prev[((2 * y + dy) * pw + 2 * x + dx) as usize];
                next[(y * nw + x) as usize] = merge4(at(0, 0), at(1, 0), at(0, 1), at(1, 1));
            }
        }
        let m = base + k;
        if m <= layout.levels {
            let (off, mw, mh) = layout.mip(m);
            for y in 0..mh.min(nh) {
                for x in 0..mw.min(nw) {
                    out[(off + y * mw + x) as usize] = next[(y * nw + x) as usize].0;
                }
            }
        }
        prev = next;
        (pw, ph) = (nw, nh);
    }
    prev
}

/// The pyramid's CPU twin: every level of `layout` from the picture's log2 luminance (`log_lum`, row after row), as
/// `passes::spd` computes them. Each cell is the mean of the real pixels it covers: a pixel past the picture's edge, or
/// one whose value is not finite (a NaN), has no weight, so a partial tile is not biased toward its edge; past level 6
/// the tiles' means are reduced weighted by their pixel counts.
pub fn pyramid(layout: &Layout, log_lum: &[f32]) -> Vec<f32> {
    let (w, h) = layout.size;
    assert_eq!(log_lum.len(), (w * h) as usize, "one value a pixel");
    let mut out = vec![0.0; layout.floats as usize];
    let mid = reduce_stage(layout, &mut out, 0, layout.groups, |x, y| {
        if x >= w || y >= h {
            return (0.0, 0.0);
        }
        let v = log_lum[(y * w + x) as usize];
        if v.is_finite() {
            (v, 1.0)
        } else {
            (0.0, 0.0)
        }
    });
    if layout.levels > 6 {
        let (gw, gh) = layout.groups;
        reduce_stage(layout, &mut out, 6, (1, 1), |x, y| {
            if x >= gw || y >= gh {
                (0.0, 0.0)
            } else {
                mid[(y * gw + x) as usize]
            }
        });
    }
    out
}

/// The bin a log2 luminance falls in.
pub fn bin(log2: f32) -> usize {
    let t = ((log2 - MIN_LOG2) / (MAX_LOG2 - MIN_LOG2)).clamp(0.0, 1.0);
    ((t * BINS as f32) as usize).min(BINS - 1)
}

/// A cell's weight in the histogram: 256 everywhere, or, toward the centre, kajiya's `exp(-8 r^2)` (r from the centre
/// in the picture's unit square) quantized to 256ths.
pub fn weight(x: u32, y: u32, w: u32, h: u32, centre: bool) -> u32 {
    if !centre {
        return 256;
    }
    let u = (x as f32 + 0.5) / w as f32 - 0.5;
    let v = (y as f32 + 0.5) / h as f32 - 0.5;
    ((-8.0 * (u * u + v * v)).exp() * 256.0) as u32
}

/// The histogram's CPU twin: the layout's histogram level counted, cell by cell, by [`weight`]; a cell that is not
/// finite is not counted.
pub fn histogram(layout: &Layout, mips: &[f32], centre: bool) -> Vec<u32> {
    let (off, w, h) = layout.mip(layout.hist_level);
    let mut bins = vec![0u32; BINS];
    for y in 0..h {
        for x in 0..w {
            let v = mips[(off + y * w + x) as usize];
            if v.is_finite() {
                bins[bin(v)] += weight(x, y, w, h, centre);
            }
        }
    }
    bins
}

/// The histogram's mean log2 luminance with the darkest `low` and the brightest `high` shares of its entries left out
/// (kajiya's `read_back_histogram`, post.rs:184-228); none for an empty histogram.
pub fn clipped_mean_log2(bins: &[u32], low: f32, high: f32) -> Option<f32> {
    let lo = f64::from(low.clamp(0.0, 1.0));
    let hi = f64::from(high.clamp(0.0, 1.0)).min(1.0 - lo);
    let total: u64 = bins.iter().map(|&c| u64::from(c)).sum();
    if total == 0 {
        return None;
    }
    let mut reject = (total as f64 * lo) as u64;
    let mut take = (total as f64 * (1.0 - lo - hi)) as u64;
    let (mut sum, mut used) = (0.0f64, 0u64);
    for (i, &count) in bins.iter().enumerate() {
        let count = u64::from(count);
        let t = (i as f64 + 0.5) / bins.len() as f64;
        let n = count.saturating_sub(reject).min(take);
        reject = reject.saturating_sub(count);
        take = take.saturating_sub(n);
        sum += t * n as f64;
        used += n;
    }
    if used == 0 {
        return None;
    }
    let mean = sum / used as f64;
    Some((f64::from(MIN_LOG2) + mean * f64::from(MAX_LOG2 - MIN_LOG2)) as f32)
}

#[cfg(test)]
#[path = "exposure_tests.rs"]
mod tests;

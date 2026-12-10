//! onsets: where a sound starts, read off its spectrum: a pure adaptive-threshold onset detector, spectrum frames in,
//! three decaying pulses out (low, mid, high), at any frame rate and with no toolkit in it.
//!
//! Ported from audio-viz-1's analysis (`src/audio.js:79-130`, `analyze()`; MIT License, Copyright (c) 2026 Paul
//! Robello). Its key estimate (`:132-150`) and its scene shaders are not ported: this reads a voice, not music.
//!
//! - **Flux per group.** The bins split at 250 Hz and 2 kHz (the source's `melEdges`): low (a voice's fundamental and
//!   chest, the source's kick), mid (vowels and presence, its snare) and high (sibilance, its hat). Each frame, a
//!   group's flux is the sum of its bins' rises since the last frame over its bin count ([`Onsets::push`]).
//! - **Auto-gain.** Each group's flux is scaled by `0.4 / (level + 0.03)` clamped to 0.6..5, its level a rolling mean
//!   of the group (so a quiet voice fires as a loud one does).
//! - **Adaptive threshold.** A group fires when its flux passes 1.6 times (the high group 1.7 times) its own rolling
//!   mean and an absolute floor (0.020, 0.015, 0.010): a pulse jumps to 1 and decays.
//! - **Time, not frames.** The source runs once per browser frame and keeps its means and decays per frame (`* 0.94`,
//!   `* 0.97`, `* 0.90`); here each is the same factor per [`REFERENCE_RATE`] frame raised to `dt`, so the
//!   detector is the source's at 60 frames a second and keeps its time constants at any other rate. The flux itself
//!   stays a per-frame rise, as the source's: a host reading 30 times a second sees each rise in fewer, larger steps.
//! - **Order.** A push decays the pulses by its `dt` and then fires (the source fires, then decays the same frame);
//!   [`Onsets::after`] gives the pulses at any time after a push without changing anything, so a host draws the decay
//!   at its own frame rate between readings.
//! - **Rest is exact.** A pulse under [`REST`] snaps to 0, so a host asks for no frame once the pulses are spent.
//! - **A fresh start primes.** The first frame after [`Onsets::new`], [`Onsets::reset`] or a change of bin count is read
//!   as its own previous frame (the source starts from a zeroed spectrum and fires every group on a voice already
//!   playing; here that frame only fills the history and the rolling means).
//!
//! Input: each bin 0..1, a magnitude on a decibel scale (as a browser analyser's byte spectrum over 255, or the band tap
//! `vulpine_gpui_orb_styles::bands` the Glyph's meter sends); the bins are an FFT's ([`Onsets::new`]) or bands with known
//! centres ([`Onsets::with_centres`]).

pub mod level;

/// The frame rate the source's per-frame constants were written for (a browser's animation frame).
pub const REFERENCE_RATE: f32 = 60.0;
/// Where the groups split, Hz: low under the first, mid under the second, high above.
pub const SPLIT_HZ: [f32; 2] = [250.0, 2_000.0];
/// A pulse under this snaps to 0 (exact rest).
pub const REST: f32 = 1e-3;
/// The longest step a push takes, seconds: a stall or a gap between readings is read as this.
pub const MAX_STEP: f32 = 0.25;

/// The groups, low to high.
pub const GROUPS: usize = 3;

/// The knobs, at the source's numbers ([`Config::default`]). Every `*_keep` and `decay` is a factor per
/// [`REFERENCE_RATE`] frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// How far over its rolling mean a group's flux must rise to fire.
    pub ratio: [f32; GROUPS],
    /// The least flux that fires (after the auto-gain).
    pub floor: [f32; GROUPS],
    /// The flux's rolling mean: how much of the old mean a frame keeps.
    pub flux_keep: f32,
    /// The groups' rolling level (for the auto-gain): how much a frame keeps.
    pub level_keep: f32,
    /// How much of a pulse a frame keeps.
    pub decay: [f32; GROUPS],
    /// Scale each group's flux against its rolling level.
    pub auto_gain: bool,
}

impl Default for Config {
    /// audio-viz-1's `analyze()` constants (`src/audio.js:118-130`).
    fn default() -> Config {
        Config {
            ratio: [1.6, 1.6, 1.7],
            floor: [0.020, 0.015, 0.010],
            flux_keep: 0.94,
            level_keep: 0.97,
            decay: [0.90, 0.88, 0.84],
            auto_gain: true,
        }
    }
}

/// The auto-gain on a group whose rolling level is `level` (the source's `ng`).
pub fn auto_gain(level: f32) -> f32 {
    (0.4 / (level + 0.03)).clamp(0.6, 5.0)
}

/// A per-reference-frame factor over `dt` seconds.
fn keep(factor: f32, dt: f32) -> f32 {
    factor.powf(dt * REFERENCE_RATE)
}

/// The three pulses, each 0..1: 1 the moment its group fired, decaying after.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pulses {
    /// Under 250 Hz: a voice's fundamental and chest (the source's kick).
    pub low: f32,
    /// 250 Hz to 2 kHz: vowels and presence (the source's snare).
    pub mid: f32,
    /// Over 2 kHz: sibilance and bursts (the source's hat).
    pub high: f32,
}

impl Pulses {
    /// No pulse.
    pub const REST: Pulses = Pulses {
        low: 0.0,
        mid: 0.0,
        high: 0.0,
    };

    pub fn from_array([low, mid, high]: [f32; GROUPS]) -> Pulses {
        Pulses { low, mid, high }
    }

    pub fn to_array(self) -> [f32; GROUPS] {
        [self.low, self.mid, self.high]
    }

    /// The strongest of the three.
    pub fn max(self) -> f32 {
        self.low.max(self.mid).max(self.high)
    }

    /// Every pulse spent.
    pub fn is_rest(self) -> bool {
        self.low == 0.0 && self.mid == 0.0 && self.high == 0.0
    }
}

/// What the bins are: an FFT's magnitude bins (bin `i` of `n` at `i x rate / 2n` Hz), or bands with known centres.
#[derive(Clone, Debug, PartialEq)]
enum Layout {
    Fft { sample_rate: f32 },
    Centres(Vec<f32>),
}

/// The detector (see the module docs).
#[derive(Clone, Debug, PartialEq)]
pub struct Onsets {
    /// The knobs; change them in place.
    pub config: Config,
    layout: Layout,
    /// Each bin's group, for the bin count last pushed.
    groups: Vec<u8>,
    counts: [f32; GROUPS],
    prev: Vec<f32>,
    flux_mean: [f32; GROUPS],
    level: [f32; GROUPS],
    pulses: [f32; GROUPS],
    fired: [bool; GROUPS],
    /// Whether the history holds a real frame: the first frame after a start, a reset or a new bin count is read as
    /// its own previous frame (no rise), so a voice already playing never fires every group.
    primed: bool,
}

impl Onsets {
    /// A detector for an FFT's magnitude bins at `sample_rate` (n bins of a 2n-point transform), split as the
    /// source splits them (bin edges rounded to the nearest bin).
    pub fn new(sample_rate: f32) -> Onsets {
        Onsets::with_layout(Layout::Fft { sample_rate })
    }

    /// A detector for bands centred at `centres_hz` (low to high), each in the group its centre falls in.
    pub fn with_centres(centres_hz: &[f32]) -> Onsets {
        Onsets::with_layout(Layout::Centres(centres_hz.to_vec()))
    }

    fn with_layout(layout: Layout) -> Onsets {
        Onsets {
            config: Config::default(),
            layout,
            groups: Vec::new(),
            counts: [1.0; GROUPS],
            prev: Vec::new(),
            flux_mean: [1e-4; GROUPS],
            level: [0.05; GROUPS],
            pulses: [0.0; GROUPS],
            fired: [false; GROUPS],
            primed: false,
        }
    }

    /// Other knobs.
    pub fn with_config(mut self, config: Config) -> Onsets {
        self.config = config;
        self
    }

    /// Back to the start: no history, no pulse.
    pub fn reset(&mut self) {
        let layout = std::mem::replace(&mut self.layout, Layout::Centres(Vec::new()));
        *self = Onsets {
            config: self.config,
            ..Onsets::with_layout(layout)
        };
    }

    /// The group each of `n` bins belongs to, and each group's bin count (at least 1, as the source divides).
    fn regroup(&mut self, n: usize) {
        self.groups = match &self.layout {
            Layout::Fft { sample_rate } => {
                let bin_hz = sample_rate / (2.0 * n.max(1) as f32);
                let edge =
                    |hz: f32| ((hz / bin_hz).round() as usize).clamp(1, n.saturating_sub(1).max(1));
                let (low_end, mid_end) = (edge(SPLIT_HZ[0]), edge(SPLIT_HZ[1]));
                (0..n)
                    .map(|i| u8::from(i >= low_end) + u8::from(i >= mid_end))
                    .collect()
            }
            Layout::Centres(centres) => (0..n)
                .map(|i| {
                    let hz = centres.get(i).copied().unwrap_or(f32::INFINITY);
                    u8::from(hz >= SPLIT_HZ[0]) + u8::from(hz >= SPLIT_HZ[1])
                })
                .collect(),
        };
        let mut counts = [0.0f32; GROUPS];
        for g in &self.groups {
            counts[usize::from(*g)] += 1.0;
        }
        self.counts = counts.map(|c| c.max(1.0));
        self.prev = vec![0.0; n];
        self.primed = false;
    }

    /// One frame of `bins` (each 0..1), `dt` seconds after the last: the pulses now.
    pub fn push(&mut self, bins: &[f32], dt: f32) -> Pulses {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MAX_STEP)
        } else {
            0.0
        };
        if bins.len() != self.groups.len() {
            self.regroup(bins.len());
        }
        if !self.primed {
            // a fresh start: this frame is its own history (of, finding 5)
            for (prev, bin) in self.prev.iter_mut().zip(bins) {
                *prev = if bin.is_finite() {
                    bin.clamp(0.0, 1.0)
                } else {
                    0.0
                };
            }
            self.primed = true;
        }
        let c = self.config;
        let mut flux = [0.0f32; GROUPS];
        let mut mean = [0.0f32; GROUPS];
        for ((bin, prev), group) in bins.iter().zip(self.prev.iter_mut()).zip(&self.groups) {
            let v = if bin.is_finite() {
                bin.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let g = usize::from(*group);
            mean[g] += v;
            flux[g] += (v - *prev).max(0.0);
            *prev = v;
        }
        for g in 0..GROUPS {
            self.pulses[g] *= keep(c.decay[g], dt);
            let count = self.counts[g];
            let level_keep = keep(c.level_keep, dt);
            self.level[g] = self.level[g] * level_keep + mean[g] / count * (1.0 - level_keep);
            let gain = if c.auto_gain {
                auto_gain(self.level[g])
            } else {
                1.0
            };
            let f = flux[g] / count * gain;
            let flux_keep = keep(c.flux_keep, dt);
            self.flux_mean[g] = self.flux_mean[g] * flux_keep + f * (1.0 - flux_keep);
            self.fired[g] = f > self.flux_mean[g] * c.ratio[g] && f > c.floor[g];
            if self.fired[g] {
                self.pulses[g] = 1.0;
            } else if self.pulses[g] < REST {
                self.pulses[g] = 0.0;
            }
        }
        self.pulses()
    }

    /// Which groups fired on the last push (low, mid, high).
    pub fn fired(&self) -> [bool; GROUPS] {
        self.fired
    }

    /// The pulses as the last push left them.
    pub fn pulses(&self) -> Pulses {
        Pulses::from_array(self.pulses)
    }

    /// The pulses `elapsed` seconds after the last push (each decayed, under [`REST`] exact 0); nothing changes.
    pub fn after(&self, elapsed: f32) -> Pulses {
        let elapsed = if elapsed.is_finite() {
            elapsed.max(0.0)
        } else {
            0.0
        };
        let mut out = self.pulses;
        for (g, p) in out.iter_mut().enumerate() {
            *p *= keep(self.config.decay[g], elapsed);
            if *p < REST {
                *p = 0.0;
            }
        }
        Pulses::from_array(out)
    }

    /// Every pulse spent.
    pub fn at_rest(&self) -> bool {
        self.pulses().is_rest()
    }
}

#[cfg(test)]
#[path = "onsets_tests.rs"]
mod tests;

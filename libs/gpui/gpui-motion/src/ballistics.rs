//! ballistics: spectrum bars that fall the same at any frame rate, and the peak caps that hang over them, written fresh
//! from the formulas alone (after rav; no code of it read into this file, which is plain arithmetic on `std`).
//!
//! - **Bars.** A bar jumps up to its value at once (instant attack) and otherwise falls in a straight line,
//!   `falloff / 16` of the full scale per reference frame.
//! - **Caps.** Each cap rides on top of its bar. Pushed up, it takes the bar's height and a small starting velocity
//!   (`cap_start / 16` per reference frame: a start speed, not the growth some presets call `peak_falloff`); left alone
//!   it falls with a velocity that compounds by [`CAP_GROWTH`] (1.1) each reference frame, so it seems to hang and then drops away. The hang is emergent: there is no hold timer. A cap never sits
//!   under its bar.
//! - **Any frame rate.** The per-frame rates are given against a reference rate ([`REFERENCE_FPS`], 60) and stepped
//!   in closed form over `dt` (a line for the bar; `v · (g^τ − 1) / ln g` and `v · g^τ` for the cap, `τ` the reference
//!   frames in `dt`), so 30, 60 and 120 fps trace the same curves. Where a falling cap meets its falling bar inside a
//!   step, the cap re-seeds on the step's boundary, so two rates can differ there by up to one frame's fall. A step is
//!   read as at most [`MAX_STEP`] (0.25 s): after a longer stall the meter resumes from where 0.25 s would have taken
//!   it, not from where the whole stall would have (a host that clamps its own steps tighter falls slower still below
//!   its floor rate).
//! - **At rest.** Once every bar and every cap is 0, [`Ballistics::at_rest`] is true and a host asks for no frame
//!   (0 frames at rest). A step is O(bins).
//! - **A held peak** ([`HeldPeak`]): a fill that follows its reading at once and a peak tick that holds, then falls in
//!   a line, on the readings' own millisecond clock (the orb's Halo meter, moved here unchanged); no frame of its own.
//!   Ballistics' caps have no hold, so no figures of theirs draw it.
//! - **Colour by height.** [`Ramp`] colours a point by its height on the meter, never by the bar's own level: a bar's
//!   top and the unlit backdrop at that height read the same hue, so the backdrop shows the colour a bar will reach.

/// The rate the per-frame figures are given against: 60 frames a second.
pub const REFERENCE_FPS: f32 = 60.0;
/// How much a falling cap's velocity grows each reference frame.
pub const CAP_GROWTH: f32 = 1.1;
/// The share of a falloff figure taken each reference frame (the formulas' 1/16).
const SHARE: f32 = 1.0 / 16.0;
/// A step longer than this (a stall, a hidden window) is read as this, so a cap never jumps a whole fall at once.
pub const MAX_STEP: f32 = 0.25;

/// Bars and their hanging caps over `bins` values, stepped by the seconds between frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Ballistics {
    /// Each bar's fall, full scales a second.
    fall: f32,
    /// A cap's starting velocity, full scales a second.
    cap_start: f32,
    bars: Vec<f32>,
    caps: Vec<f32>,
    /// Each cap's velocity now, full scales a second.
    speed: Vec<f32>,
}

impl Ballistics {
    /// A bar falls `falloff / 16` of the scale per reference frame; a cap starts falling at `cap_start / 16` per
    /// reference frame and speeds up by [`CAP_GROWTH`] each frame. `cap_start` is a start speed: a preset's
    /// `peak_falloff` growth multiplier (1.1) is [`CAP_GROWTH`] here, and its seed of 3/3840 of the scale a frame is
    /// `cap_start` 0.0125. Negative or not-finite figures read as 0.
    pub fn new(falloff: f32, cap_start: f32) -> Ballistics {
        let rate = |x: f32| {
            if x.is_finite() && x > 0.0 {
                x * SHARE * REFERENCE_FPS
            } else {
                0.0
            }
        };
        Ballistics {
            fall: rate(falloff),
            cap_start: rate(cap_start),
            bars: Vec::new(),
            caps: Vec::new(),
            speed: Vec::new(),
        }
    }

    /// Steps every bar and cap `dt` seconds on and lets `values` (0..1, one a bin) in. The bins follow `values`'s
    /// length: new bins start at 0, gone bins are dropped.
    pub fn step(&mut self, values: &[f32], dt: f32) {
        let n = values.len();
        self.bars.resize(n, 0.0);
        self.caps.resize(n, 0.0);
        self.speed.resize(n, 0.0);
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MAX_STEP)
        } else {
            0.0
        };
        // reference frames in this step, and the cap's growth over them
        let frames = dt * REFERENCE_FPS;
        let ln_g = CAP_GROWTH.ln();
        let grown = (ln_g * frames).exp();
        // distance a cap moving at v covers in the step: v · (g^τ − 1) / ln g reference frames' worth of v
        let covered = (grown - 1.0) / ln_g / REFERENCE_FPS;
        for (i, &value) in values.iter().enumerate() {
            let value = if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let bar = (self.bars[i] - self.fall * dt).max(0.0).max(value);
            self.bars[i] = bar;
            let cap = self.caps[i];
            if bar >= cap {
                // pushed up (or met by its bar): the cap rides on top and starts its hang again
                self.caps[i] = bar;
                self.speed[i] = if bar > 0.0 { self.cap_start } else { 0.0 };
            } else {
                let fallen = cap - self.speed[i] * covered;
                self.speed[i] *= grown;
                if fallen <= bar {
                    self.caps[i] = bar;
                    self.speed[i] = if bar > 0.0 { self.cap_start } else { 0.0 };
                } else {
                    self.caps[i] = fallen;
                }
            }
        }
    }

    /// Each bar's height now (0..1).
    pub fn bars(&self) -> &[f32] {
        &self.bars
    }

    /// Each cap's height now (0..1), never under its bar.
    pub fn caps(&self) -> &[f32] {
        &self.caps
    }

    /// Every bar and every cap at 0: nothing moves until a value comes in, so a host asks for no frame.
    pub fn at_rest(&self) -> bool {
        self.bars.iter().chain(&self.caps).all(|&h| h == 0.0)
    }

    /// Back to nothing: every bar and cap at 0.
    pub fn clear(&mut self) {
        self.bars.iter_mut().for_each(|h| *h = 0.0);
        self.caps.iter_mut().for_each(|h| *h = 0.0);
        self.speed.iter_mut().for_each(|v| *v = 0.0);
    }
}

/// A colour (straight RGBA, 0..1) at each height of a meter: stops by height, mixed linearly between them.
#[derive(Clone, Debug, PartialEq)]
pub struct Ramp {
    stops: Vec<(f32, [f32; 4])>,
}

impl Ramp {
    /// Stops as (height 0..1, colour); sorted by height here. An empty list reads as one white stop.
    pub fn new(stops: &[(f32, [f32; 4])]) -> Ramp {
        let mut stops: Vec<(f32, [f32; 4])> = stops
            .iter()
            .filter(|(h, _)| h.is_finite())
            .map(|&(h, c)| (h.clamp(0.0, 1.0), c))
            .collect();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        if stops.is_empty() {
            stops.push((0.0, [1.0; 4]));
        }
        Ramp { stops }
    }

    /// The colour at `height` on the meter (0 the floor, 1 the top), whatever bar stands there.
    pub fn at(&self, height: f32) -> [f32; 4] {
        let h = if height.is_finite() {
            height.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let first = self.stops[0];
        if h <= first.0 {
            return first.1;
        }
        for pair in self.stops.windows(2) {
            let ((h0, c0), (h1, c1)) = (pair[0], pair[1]);
            if h <= h1 {
                let t = if h1 > h0 { (h - h0) / (h1 - h0) } else { 1.0 };
                return std::array::from_fn(|k| c0[k] + (c1[k] - c0[k]) * t);
            }
        }
        self.stops[self.stops.len() - 1].1
    }

    /// The unlit backdrop at `height`: the colour a bar will reach there, its alpha scaled by `dim` (0..1).
    pub fn unlit(&self, height: f32, dim: f32) -> [f32; 4] {
        let mut c = self.at(height);
        c[3] *= dim.clamp(0.0, 1.0);
        c
    }
}

/// A peak tick past this long between two readings falls only this far: a stall resumes calmly.
pub const HELD_STEP_MAX_MS: u64 = 250;

/// A level meter's fill and its peak tick on the readings' own clock (the orb's Halo meter).
///
/// - The fill follows its reading at once, down as well as up.
/// - The peak rises with the fill, holds `hold_ms` after its last rise, then falls `fall_per_s` full scales a second
///   over the time since the previous reading (read as at most [`HELD_STEP_MAX_MS`]), never under the fill.
/// - A reading of 0 (or one that cannot be read) rests both at once.
///
/// Time is the readings' clock in milliseconds, not a frame clock: the meter moves only when a reading comes in, so it
/// asks for no frame of its own. [`Ballistics`]'s caps have no hold (their hang is a fall that compounds from the first
/// frame), so no figures of theirs draw this tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldPeak {
    hold_ms: u64,
    fall_per_s: f32,
    fill: f32,
    peak: f32,
    peak_at: u64,
    at: Option<u64>,
}

impl HeldPeak {
    /// At rest; the peak holds `hold_ms`, then falls `fall_per_s` full scales a second.
    pub const fn new(hold_ms: u64, fall_per_s: f32) -> HeldPeak {
        HeldPeak {
            hold_ms,
            fall_per_s,
            fill: 0.0,
            peak: 0.0,
            peak_at: 0,
            at: None,
        }
    }

    /// One reading, `fill` (0..1) at `now` (milliseconds on the readings' clock).
    pub fn read(&mut self, fill: f32, now: u64) {
        let fill = if fill.is_finite() {
            fill.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let dt = self
            .at
            .filter(|&at| now >= at)
            .map_or(0, |at| (now - at).min(HELD_STEP_MAX_MS));
        self.at = Some(now);
        if fill <= 0.0 {
            (self.fill, self.peak, self.peak_at) = (0.0, 0.0, 0);
        } else if fill >= self.peak {
            (self.peak, self.peak_at) = (fill, now);
        } else if now.saturating_sub(self.peak_at) > self.hold_ms {
            self.peak = fill.max(self.peak - self.fall_per_s * dt as f32 / 1000.0);
        }
        self.fill = fill;
    }

    /// The fill now (0..1).
    pub fn fill(&self) -> f32 {
        self.fill
    }

    /// The peak tick now (0..1), never under the fill.
    pub fn peak(&self) -> f32 {
        self.peak
    }

    /// The fill and the tick as whole segments of `n` (a segment lights at half its step, so a whisper under 1/(2n)
    /// lights none); the tick is 0 unless it stands above the fill.
    pub fn segments(&self, n: u8) -> (u8, u8) {
        let (lit, peak) = (segments(self.fill, n), segments(self.peak, n));
        (lit, if peak > lit { peak } else { 0 })
    }
}

fn segments(value: f32, n: u8) -> u8 {
    (value * f32::from(n)).round().clamp(0.0, f32::from(n)) as u8
}

#[cfg(test)]
#[path = "ballistics_tests.rs"]
mod tests;

//! Reverbs.
//!
//! - [`Freeverb`]: Jezar at Dreampoint's Freeverb (June 2000), public domain, as anklang keeps it
//!   (devices/freeverb/{comb,allpass,revmodel,tuning}): eight low-pass-feedback combs and four allpasses a channel,
//!   the right channel 23 samples longer, the tuning table scaled from 44.1 kHz. Tone.js's Freeverb.ts (MIT) carries
//!   the same comb tunings.
//! - [`Verb`]: eurorack-js's VERB module (src/js/modules/verb/index.js:17-140, MIT, Copyright (c) 2026 Sean Cooper;
//!   LICENSE-eurorack-js): the same comb and allpass set behind six early-reflection taps a side, feedback
//!   0.7 + time × 0.28, damping × 0.4, wet × 1.5, then the module's soft limit.

use crate::filter::soft_limit;

/// Jezar's comb lengths in samples at 44.1 kHz (tuning.h).
pub const COMB_TUNING: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
/// Jezar's allpass lengths in samples at 44.1 kHz (tuning.h).
pub const ALLPASS_TUNING: [usize; 4] = [556, 441, 341, 225];
/// The right channel's extra length (tuning.h `stereospread`).
pub const STEREO_SPREAD: usize = 23;

fn scaled(len: usize, rate: u32) -> usize {
    ((len as f64) * rate as f64 / 44_100.0).round().max(1.0) as usize
}

fn undenormal(x: f32) -> f32 {
    if x.abs() < 1e-25 {
        0.0
    } else {
        x
    }
}

#[derive(Clone, Debug)]
struct Comb {
    buf: Vec<f32>,
    idx: usize,
    store: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
            store: 0.0,
        }
    }

    /// comb.hpp's `process`: the delayed sample out, its low-passed copy fed back.
    fn process(&mut self, input: f32, feedback: f32, damp1: f32, damp2: f32) -> f32 {
        let out = undenormal(self.buf[self.idx]);
        self.store = undenormal(out * damp2 + self.store * damp1);
        self.buf[self.idx] = input + self.store * feedback;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

#[derive(Clone, Debug)]
struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
        }
    }

    /// allpass.hpp's `process` (Schroeder's allpass as Freeverb runs it).
    fn process(&mut self, input: f32, feedback: f32) -> f32 {
        let bufout = undenormal(self.buf[self.idx]);
        let out = -input + bufout;
        self.buf[self.idx] = input + bufout * feedback;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

/// Freeverb's knobs, each 0..1, scaled as revmodel.cpp scales them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreeverbParams {
    /// Comb feedback 0.7 + room × 0.28.
    pub room: f32,
    /// Comb damping damp × 0.4.
    pub damp: f32,
    /// Wet gain wet × 3.
    pub wet: f32,
    /// Dry gain dry × 2.
    pub dry: f32,
    /// 1 keeps the channels apart, 0 folds them to mono.
    pub width: f32,
}

impl Default for FreeverbParams {
    /// tuning.h's initial values: room 0.5, damp 0.5, wet 1/3, dry 0, width 1.
    fn default() -> Self {
        Self {
            room: 0.5,
            damp: 0.5,
            wet: 1.0 / 3.0,
            dry: 0.0,
            width: 1.0,
        }
    }
}

/// Jezar's Freeverb, stereo in place.
#[derive(Clone, Debug)]
pub struct Freeverb {
    comb_l: Vec<Comb>,
    comb_r: Vec<Comb>,
    ap_l: Vec<Allpass>,
    ap_r: Vec<Allpass>,
    params: FreeverbParams,
}

impl Freeverb {
    pub fn new(rate: u32) -> Self {
        Self::with_params(rate, FreeverbParams::default())
    }

    pub fn with_params(rate: u32, params: FreeverbParams) -> Self {
        Self {
            comb_l: COMB_TUNING
                .iter()
                .map(|l| Comb::new(scaled(*l, rate)))
                .collect(),
            comb_r: COMB_TUNING
                .iter()
                .map(|l| Comb::new(scaled(*l + STEREO_SPREAD, rate)))
                .collect(),
            ap_l: ALLPASS_TUNING
                .iter()
                .map(|l| Allpass::new(scaled(*l, rate)))
                .collect(),
            ap_r: ALLPASS_TUNING
                .iter()
                .map(|l| Allpass::new(scaled(*l + STEREO_SPREAD, rate)))
                .collect(),
            params,
        }
    }

    pub fn set_params(&mut self, params: FreeverbParams) {
        self.params = params;
    }

    /// revmodel.cpp's `processreplace`: the sum of both inputs × 0.015 into the combs, the allpasses in series, then
    /// wet1/wet2 cross-mixed by width plus the dry input.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let p = self.params;
        let feedback = p.room.clamp(0.0, 1.0) * 0.28 + 0.7;
        let damp1 = p.damp.clamp(0.0, 1.0) * 0.4;
        let damp2 = 1.0 - damp1;
        let wet = p.wet * 3.0;
        let dry = p.dry * 2.0;
        let wet1 = wet * (p.width / 2.0 + 0.5);
        let wet2 = wet * ((1.0 - p.width) / 2.0);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let input = (*l + *r) * 0.015;
            let (mut out_l, mut out_r) = (0.0, 0.0);
            for (cl, cr) in self.comb_l.iter_mut().zip(self.comb_r.iter_mut()) {
                out_l += cl.process(input, feedback, damp1, damp2);
                out_r += cr.process(input, feedback, damp1, damp2);
            }
            for (al, ar) in self.ap_l.iter_mut().zip(self.ap_r.iter_mut()) {
                out_l = al.process(out_l, 0.5);
                out_r = ar.process(out_r, 0.5);
            }
            let (dl, dr) = (*l, *r);
            *l = out_l * wet1 + out_r * wet2 + dl * dry;
            *r = out_r * wet1 + out_l * wet2 + dr * dry;
        }
    }
}

const EARLY_TAPS_L: [f64; 6] = [0.011, 0.017, 0.023, 0.031, 0.041, 0.053];
const EARLY_TAPS_R: [f64; 6] = [0.013, 0.019, 0.029, 0.037, 0.047, 0.059];
const EARLY_GAINS: [f32; 6] = [0.35, 0.30, 0.25, 0.20, 0.15, 0.10];

/// eurorack-js's VERB: early reflections into a Freeverb tank, stereo in place.
#[derive(Clone, Debug)]
pub struct Verb {
    /// Decay, 0..1: comb feedback 0.7..0.98.
    pub time: f32,
    /// High damping, 0..1.
    pub damp: f32,
    /// Dry/wet, 0..1.
    pub mix: f32,
    comb_l: Vec<Comb>,
    comb_r: Vec<Comb>,
    ap_l: Vec<Allpass>,
    ap_r: Vec<Allpass>,
    early_l: Vec<f32>,
    early_r: Vec<f32>,
    early_idx: usize,
    taps_l: [usize; 6],
    taps_r: [usize; 6],
}

impl Verb {
    /// The module's defaults: time, damp and mix at 0.5.
    pub fn new(rate: u32) -> Self {
        // verb/index.js:42-63: floor(delay × rate / 44100) + 1 samples a line
        let line = |d: usize| ((d as f64 * rate as f64 / 44_100.0).floor() as usize) + 1;
        let early_len = (0.059 * rate as f64).floor() as usize + 1;
        let taps = |t: &[f64; 6]| -> [usize; 6] {
            std::array::from_fn(|i| (t[i] * rate as f64).floor() as usize)
        };
        Self {
            time: 0.5,
            damp: 0.5,
            mix: 0.5,
            comb_l: COMB_TUNING.iter().map(|d| Comb::new(line(*d))).collect(),
            comb_r: COMB_TUNING
                .iter()
                .map(|d| Comb::new(line(*d + STEREO_SPREAD)))
                .collect(),
            ap_l: ALLPASS_TUNING
                .iter()
                .map(|d| Allpass::new(line(*d)))
                .collect(),
            ap_r: ALLPASS_TUNING
                .iter()
                .map(|d| Allpass::new(line(*d + STEREO_SPREAD)))
                .collect(),
            early_l: vec![0.0; early_len],
            early_r: vec![0.0; early_len],
            early_idx: 0,
            taps_l: taps(&EARLY_TAPS_L),
            taps_r: taps(&EARLY_TAPS_R),
        }
    }

    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let feedback = 0.7 + self.time.clamp(0.0, 1.0) * 0.28;
        let damp1 = self.damp.clamp(0.0, 1.0) * 0.4;
        let damp2 = 1.0 - damp1;
        let mix = self.mix.clamp(0.0, 1.0);
        let n = self.early_l.len();
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let (in_l, in_r) = (*l, *r);
            self.early_l[self.early_idx] = in_l;
            self.early_r[self.early_idx] = in_r;
            let (mut early_l, mut early_r) = (0.0, 0.0);
            for ((tl, tr), gain) in self.taps_l.iter().zip(&self.taps_r).zip(EARLY_GAINS) {
                early_l += self.early_l[(self.early_idx + n - tl) % n] * gain;
                early_r += self.early_r[(self.early_idx + n - tr) % n] * gain;
            }
            self.early_idx = (self.early_idx + 1) % n;
            let input = ((in_l + in_r) * 0.5 + (early_l + early_r) * 0.3) * 0.015;
            let (mut wet_l, mut wet_r) = (0.0, 0.0);
            for (cl, cr) in self.comb_l.iter_mut().zip(self.comb_r.iter_mut()) {
                wet_l += cl.process(input, feedback, damp1, damp2);
                wet_r += cr.process(input, feedback, damp1, damp2);
            }
            for (al, ar) in self.ap_l.iter_mut().zip(self.ap_r.iter_mut()) {
                wet_l = al.process(wet_l, 0.5);
                wet_r = ar.process(wet_r, 0.5);
            }
            let full_l = early_l + wet_l * 1.5;
            let full_r = early_r + wet_r * 1.5;
            *l = soft_limit(in_l * (1.0 - mix) + full_l * mix);
            *r = soft_limit(in_r * (1.0 - mix) + full_r * mix);
        }
    }
}

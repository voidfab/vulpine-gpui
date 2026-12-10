//! Drums, each a one-shot rendered from its parameters.
//!
//! - [`Kick808`]: k-synth's is/is-kick-808.ks (MIT, Copyright (c) 2026 octetta / Joseph Stewart; LICENSE-k-synth):
//!   a sine swept 150 → 50 Hz, quantised to 12 bits, a 42 Hz three-harmonic sub and a low-passed noise beater,
//!   normalised as the recipe's `w` does.
//! - [`Clap808`]: k-synth's drums/drums-clap.ks (808-kit.md's clap row): three noise bursts band-passed 800-1800 Hz
//!   with staggered envelopes.
//! - [`Hat808`]: eurorack-js's HAT module (src/js/modules/hat/index.js:30-120, MIT, Copyright (c) 2026 Sean Cooper;
//!   LICENSE-eurorack-js): six free-running squares at 205-840 Hz × sizzle plus noise through its band-pass, tanh.
//! - [`Kick909`]: André Michelle's tr-909 bassdrum.ts (typescript/audio/tr909/dsp/bassdrum.ts:6-70, MIT,
//!   Copyright (c) 2022 André Michelle; LICENSE-tr-909): the one-pole pitch glide 274 → 53 Hz with `tune` as its time
//!   constant and the gain held for 60 ms then falling by `decay`. Upstream plays a sampled cycle and a sampled attack
//!   (resources/*.raw, hardware samples, not adopted); here the cycle is a sine and the attack a synthesised click.
//!
//! k-synth's coefficients are per sample at 44.1 kHz; [`ks_coeff`] keeps their time constants at other rates.

use std::f64::consts::TAU;

use crate::filter::{ks_coeff, KsFilter};
use crate::rng::Rng;

/// Scales a one-shot to a peak of 1 (k-synth's `w`).
pub fn normalise(x: &mut [f32]) {
    let pk = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    if pk > 1e-10 {
        let s = 1.0 / pk;
        for v in x.iter_mut() {
            *v *= s;
        }
    }
}

/// k-synth's 808 kick (is-kick-808.ks).
#[derive(Clone, Debug, PartialEq)]
pub struct Kick808 {
    /// Its length: 17640 samples at 44.1 kHz.
    pub length_s: f32,
    /// Where the sweep lands (`50+`).
    pub base_hz: f32,
    /// How far above it the sweep starts (`100*`).
    pub sweep_hz: f32,
    /// The sweep's rate over the length (`e(T*(0-50%N))`).
    pub sweep_rate: f32,
    /// The body's quantisation (`4096 v`: 12 bits).
    pub bits: u32,
    /// The sub layer's pitch.
    pub sub_hz: f32,
    /// The sub layer's level (0.3 in the recipe).
    pub sub_level: f32,
    /// The beater's level (0.2 in the recipe).
    pub click_level: f32,
    pub seed: u64,
}

impl Default for Kick808 {
    fn default() -> Self {
        Self {
            length_s: 0.4,
            base_hz: 50.0,
            sweep_hz: 100.0,
            sweep_rate: 50.0,
            bits: 12,
            sub_hz: 42.0,
            sub_level: 0.3,
            click_level: 0.2,
            seed: 808,
        }
    }
}

impl Kick808 {
    pub fn render(&self, rate: u32) -> Vec<f32> {
        let n = (self.length_s * rate as f32).round().max(1.0) as usize;
        let nf = n as f64;
        let step = TAU / rate as f64;
        let levels = 2f64.powi(self.bits.clamp(1, 24) as i32);
        let mut rng = Rng::new(self.seed);
        let mut beater = KsFilter::default();
        let ct = ks_coeff(0.1, rate as f32);
        let (mut phase, mut sub) = (0.0f64, 0.0f64);
        let mut out = vec![0.0f32; n];
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f64;
            let amp = (-6.9 * t / nf).exp();
            // P: +\D, a running sum of the per-sample phase step, so the first sample is already one step in
            phase += (self.base_hz as f64
                + self.sweep_hz as f64 * (-(self.sweep_rate as f64) * t / nf).exp())
                * step;
            let body = (phase.sin() * levels).floor() / levels;
            sub += self.sub_hz as f64 * step;
            let low = (sub.sin() - 0.111 * (3.0 * sub).sin() + 0.04 * (5.0 * sub).sin())
                * (-4.0 * t / nf).exp();
            let click = (-500.0 * t / nf).exp() as f32 * beater.tick(rng.bipolar(), ct, 0.0);
            *o = (amp * body * 0.9) as f32 + low as f32 * self.sub_level + click * self.click_level;
        }
        normalise(&mut out);
        out
    }
}

/// k-synth's 808 clap (drums-clap.ks).
#[derive(Clone, Debug, PartialEq)]
pub struct Clap808 {
    /// 8820 samples at 44.1 kHz.
    pub length_s: f32,
    pub seed: u64,
}

impl Default for Clap808 {
    fn default() -> Self {
        Self {
            length_s: 0.2,
            seed: 909,
        }
    }
}

impl Clap808 {
    pub fn render(&self, rate: u32) -> Vec<f32> {
        let n = (self.length_s * rate as f32).round().max(1.0) as usize;
        let nf = n as f32;
        let (hp_ct, lp_ct) = (ks_coeff(0.114, rate as f32), ks_coeff(0.256, rate as f32));
        let mut rng = Rng::new(self.seed);
        let mut out = vec![0.0f32; n];
        // (k, level): the early transient, the middle burst, the main clap
        for (k, level) in [(30.0f32, 0.3f32), (15.0, 0.5), (6.0, 1.0)] {
            let noise: Vec<f32> = (0..n).map(|_| rng.bipolar()).collect();
            let (mut hp, mut lp) = (KsFilter::default(), KsFilter::default());
            let band: Vec<f32> = noise
                .iter()
                .map(|r| lp.tick(r - hp.tick(*r, hp_ct, 0.0), lp_ct, 0.0))
                .collect();
            let mut env: Vec<f32> = (0..n)
                .map(|i| i as f32 * (-k * i as f32 / nf).exp())
                .collect();
            normalise(&mut env);
            for ((o, e), b) in out.iter_mut().zip(&env).zip(&band) {
                *o += e * b * level;
            }
        }
        normalise(&mut out);
        out
    }
}

/// eurorack-js's 808 hat.
///
/// Its "band-pass" is upstream's as written (hat/index.js:78-86, 141): `y = (alpha·x - a1·y1 - a2·y2) / (1 + alpha)`
/// with no `-alpha·x[n-2]` term, so it is a two-pole resonator at the band-pass frequency, not the cookbook band-pass:
/// it has no zero at DC and passes low frequencies at about alpha / (2 - 2cos w0 + 2alpha) of the input. The squares
/// are mean-zero and the output is tanh'd, so the port keeps upstream's sound rather than adding the zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Hat808 {
    /// 0..1: closed 10-80 ms, open 100-800 ms to the module's decay point.
    pub decay: f32,
    /// 0..1: the squares ×0.5-2 and the band-pass 4-12 kHz.
    pub sizzle: f32,
    /// 0..1: metal to noise.
    pub blend: f32,
    pub open: bool,
    pub seed: u64,
}

impl Default for Hat808 {
    fn default() -> Self {
        Self {
            decay: 0.5,
            sizzle: 0.5,
            blend: 0.5,
            open: false,
            seed: 12_345,
        }
    }
}

const HAT_FREQS: [f32; 6] = [205.0, 295.0, 370.0, 523.0, 620.0, 840.0];

impl Hat808 {
    /// Until the envelope passes 1e-6, where the module stops it.
    pub fn render(&self, rate: u32) -> Vec<f32> {
        let r = rate as f32;
        let decay = self.decay.clamp(0.0, 1.0);
        let sizzle = self.sizzle.clamp(0.0, 1.0);
        let blend = self.blend.clamp(0.0, 1.0);
        let decay_ms = if self.open {
            100.0 + decay * 700.0
        } else {
            10.0 + decay * 70.0
        };
        let decay_samples = decay_ms / 1000.0 * r;
        let fall = (-4.5 / decay_samples).exp();
        let n = (decay_samples * (1e6f32.ln() / 4.5)).ceil() as usize;
        let mult = 0.5 + sizzle * 1.5;
        let bp_freq = (4000.0 + sizzle * 8000.0).min(r * 0.45);
        let q = 2.0 + sizzle * 4.0;
        let w0 = std::f32::consts::TAU * bp_freq / r;
        let alpha = w0.sin() / (2.0 * q);
        let (b0, a1, a2, norm) = (alpha, -2.0 * w0.cos(), 1.0 - alpha, 1.0 + alpha);
        // the squares run free in the module; a seeded start stands in for wherever they were
        let mut rng = Rng::new(self.seed);
        let mut phases: [f32; 6] = std::array::from_fn(|_| rng.unit());
        // the module's LCG (Numerical Recipes' constants) in u32, as its `>>> 16` reads it
        let mut noise_state: u32 = 12_345u32.wrapping_add(self.seed as u32);
        let (mut bp1, mut bp2) = (0.0f32, 0.0f32);
        let mut env = 1.0f32;
        let mut out = vec![0.0f32; n];
        for o in out.iter_mut() {
            let mut metallic = 0.0;
            for (p, f) in phases.iter_mut().zip(HAT_FREQS) {
                *p += f * mult / r;
                if *p > 1.0 {
                    *p -= 1.0;
                }
                metallic += if *p < 0.5 { 1.0 } else { -1.0 };
            }
            metallic /= 6.0;
            noise_state = noise_state
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            let noise = (noise_state >> 16) as f32 / 32_768.0 - 1.0;
            let input = metallic * (1.0 - blend * 0.5) + noise * blend;
            // upstream's two-pole resonator: no x[n-2] term, so no zero at DC (see the type's doc)
            let filtered = (b0 * input - a1 * bp1 - a2 * bp2) / norm;
            bp2 = bp1;
            bp1 = filtered;
            *o = (filtered * env * 2.0).tanh();
            env *= fall;
            if env < 1e-6 {
                env = 0.0;
            }
        }
        out
    }
}

/// The TR-909 bass drum (bassdrum.ts), with a sine for its sampled cycle and a synthesised click for its attack.
#[derive(Clone, Debug, PartialEq)]
pub struct Kick909 {
    /// The pitch glide's time constant: 7 ms at the preset's tune 0 (BassdrumTuneMapping 0.007-0.0294).
    pub tune_s: f32,
    /// The gain's time constant after 60 ms: 34.6 ms at the preset's decay 0.5 (BassdrumDecayMapping 0.012-0.1).
    pub decay_s: f32,
    /// The click's level against the body.
    pub click_level: f32,
    pub seed: u64,
}

impl Default for Kick909 {
    fn default() -> Self {
        Self {
            tune_s: 0.007,
            decay_s: (0.012f32 * 0.1).sqrt(),
            click_level: 0.5,
            seed: 909,
        }
    }
}

impl Kick909 {
    pub fn render(&self, rate: u32) -> Vec<f32> {
        const RELEASE_START_S: f64 = 0.060;
        const FREQ_START: f64 = 274.0;
        const FREQ_END: f64 = 53.0;
        let r = rate as f64;
        // until the gain is 100 dB down
        let n = ((RELEASE_START_S + self.decay_s as f64 * 11.5) * r).ceil() as usize;
        let gain_coeff = (-1.0 / (r * self.decay_s.max(1e-4) as f64)).exp();
        let freq_coeff = (-1.0 / (r * self.tune_s.max(1e-4) as f64)).exp();
        let (mut gain, mut freq, mut phase) = (1.0f64, FREQ_START, 0.0f64);
        let mut rng = Rng::new(self.seed);
        let mut click_hp = crate::filter::Biquad::highpass(2_000.0, 0.7, rate as f32);
        let mut out = vec![0.0f32; n];
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f64 / r;
            if t > RELEASE_START_S {
                gain *= gain_coeff;
            }
            let body = (TAU * phase).sin() * gain;
            // the attack: 4 ms of high-passed noise and a 1.6 kHz blip, both falling with a 1.2 ms constant
            let click_env = (-t / 0.0012).exp();
            let click = (click_hp.tick(rng.bipolar()) as f64 * 0.6
                + (TAU * 1_600.0 * t).sin() * 0.4)
                * click_env;
            *o = (body + click * self.click_level as f64) as f32;
            phase += freq / r;
            phase -= phase.floor();
            freq = FREQ_END + freq_coeff * (freq - FREQ_END);
        }
        normalise(&mut out);
        out
    }
}

//! Filters.
//!
//! - [`Ladder`]: the four-pole transistor ladder of eurorack-js's VCF module (src/js/modules/vcf/index.js:49-95,
//!   MIT, Copyright (c) 2026 Sean Cooper; the notice is LICENSE-eurorack-js beside this crate), ported line for line:
//!   the 20 Hz × 1000^knob cutoff, the 2 ms cutoff slew, the resonance gain compensation, the tanh on the feedback and
//!   the self-oscillation seed. Volts are scaled to ±1 (±5 V there).
//! - [`Biquad`]: two-pole filters from Robert Bristow-Johnson's Audio EQ Cookbook formulas (published, no code
//!   copied). [`Biquad::rlpf`] is the resonant low-pass the vibelang patches call `rlpf_ar(freq, rq)`: Q = 1/rq.
//! - [`KsFilter`]: k-synth's `f` verb (ksynth.c:774-788, MIT, Copyright (c) 2026 octetta / Joseph Stewart;
//!   LICENSE-k-synth): two one-poles in series with an optional feedback.
//! - [`Resonator`]: a two-pole resonator ringing for a 60 dB decay time (the Ringz idea, written from the pole radius).

use std::f32::consts::PI;

/// eurorack-js's cutoff knob: 20 Hz × 1000^knob (vcf/index.js:49-50).
pub fn ladder_knob_hz(knob: f32) -> f32 {
    20.0 * 1000f32.powf(knob.clamp(0.0, 1.0))
}

/// eurorack-js's `softLimitVoltage(x, 5)` (utils/voltage.js) at ±1: transparent to 0.96, then an exponential knee.
pub fn soft_limit(x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    const KNEE: f32 = 0.96;
    let a = x.abs();
    if a <= KNEE {
        return x;
    }
    let width = 1.0 - KNEE;
    let limited = KNEE + width * (1.0 - (-(a - KNEE) / width).exp());
    x.signum() * limited.min(1.0)
}

/// The ladder's three taps for one sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LadderOut {
    pub lp: f32,
    pub bp: f32,
    pub hp: f32,
}

/// The eurorack-js transistor ladder: 24 dB an octave, resonance 0..1.1, self-oscillating near 1.
#[derive(Clone, Debug)]
pub struct Ladder {
    rate: f32,
    stage: [f32; 4],
    delay: [f32; 4],
    slew: f32,
    slew_coeff: f32,
    primed: bool,
    seeded: bool,
}

impl Ladder {
    pub fn new(rate: u32) -> Self {
        let rate = rate as f32;
        Self {
            rate,
            stage: [0.0; 4],
            delay: [0.0; 4],
            slew: 0.0,
            // utils/slew.js: 1 - exp(-1000 / (rate × ms)), 2 ms (vcf/index.js:29)
            slew_coeff: 1.0 - (-1000.0 / (rate * 2.0)).exp(),
            primed: false,
            seeded: false,
        }
    }

    pub fn reset(&mut self) {
        self.stage = [0.0; 4];
        self.delay = [0.0; 4];
        self.primed = false;
        self.seeded = false;
    }

    /// The low-pass tap.
    pub fn tick(&mut self, x: f32, cutoff_hz: f32, res: f32) -> f32 {
        self.tick_all(x, cutoff_hz, res).lp
    }

    /// One sample through the ladder. The slew starts at the first cutoff it is given (upstream starts it at 0 Hz,
    /// which opens every note from silence over the first milliseconds).
    pub fn tick_all(&mut self, x: f32, cutoff_hz: f32, res: f32) -> LadderOut {
        let res = res.clamp(0.0, 1.1);
        let k = res * 4.0;
        if !self.primed {
            self.slew = cutoff_hz;
            self.primed = true;
        }
        self.slew += self.slew_coeff * (cutoff_hz - self.slew);
        let fc = (self.slew / self.rate).clamp(0.0001, 0.45);
        let g = (PI * fc).tan();
        let big_g = g / (1.0 + g);
        let compensation = 1.0 + k * 0.5;
        let mut input = x * compensation;
        if res >= 0.98 && !self.seeded {
            input += 1e-9;
            self.seeded = true;
        } else if res < 0.9 {
            self.seeded = false;
        }
        let u = input - (self.delay[3] * k).tanh();
        for p in 0..4 {
            let prev = if p == 0 { u } else { self.stage[p - 1] };
            let v = big_g * (prev - self.delay[p]);
            self.stage[p] = v + self.delay[p];
            self.delay[p] = self.stage[p] + v;
        }
        LadderOut {
            lp: soft_limit(self.stage[3]),
            bp: soft_limit(self.stage[1] - self.stage[3]),
            hp: soft_limit(u - self.stage[1]),
        }
    }
}

/// A two-pole filter in direct form I, its coefficients from the Audio EQ Cookbook.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Default for Biquad {
    /// A wire: passes the input.
    fn default() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Low,
    High,
    Band,
}

impl Biquad {
    pub fn lowpass(freq: f32, q: f32, rate: f32) -> Self {
        let mut b = Self::default();
        b.set_lowpass(freq, q, rate);
        b
    }

    pub fn highpass(freq: f32, q: f32, rate: f32) -> Self {
        let mut b = Self::default();
        b.set_highpass(freq, q, rate);
        b
    }

    /// The band-pass with a 0 dB peak.
    pub fn bandpass(freq: f32, q: f32, rate: f32) -> Self {
        let mut b = Self::default();
        b.set_bandpass(freq, q, rate);
        b
    }

    /// The resonant low-pass: `rq` is the reciprocal of Q (SuperCollider's RLPF argument), so 0.1 rings at 20 dB.
    pub fn rlpf(freq: f32, rq: f32, rate: f32) -> Self {
        let mut b = Self::default();
        b.set_rlpf(freq, rq, rate);
        b
    }

    pub fn set_lowpass(&mut self, freq: f32, q: f32, rate: f32) {
        self.set(Kind::Low, freq, q, rate);
    }

    pub fn set_highpass(&mut self, freq: f32, q: f32, rate: f32) {
        self.set(Kind::High, freq, q, rate);
    }

    pub fn set_bandpass(&mut self, freq: f32, q: f32, rate: f32) {
        self.set(Kind::Band, freq, q, rate);
    }

    pub fn set_rlpf(&mut self, freq: f32, rq: f32, rate: f32) {
        self.set(Kind::Low, freq, 1.0 / rq.max(0.001), rate);
    }

    fn set(&mut self, kind: Kind, freq: f32, q: f32, rate: f32) {
        let rate = rate as f64;
        let f = (freq as f64).clamp(1.0, (0.49 * rate).max(1.0));
        let w0 = std::f64::consts::TAU * f / rate;
        let (cos, sin) = (w0.cos(), w0.sin());
        let alpha = sin / (2.0 * (q as f64).max(1e-3));
        let a0 = 1.0 + alpha;
        let (b0, b1, b2) = match kind {
            Kind::Low => ((1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0),
            Kind::High => ((1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0),
            Kind::Band => (alpha, 0.0, -alpha),
        };
        self.b0 = (b0 / a0) as f32;
        self.b1 = (b1 / a0) as f32;
        self.b2 = (b2 / a0) as f32;
        self.a1 = (-2.0 * cos / a0) as f32;
        self.a2 = ((1.0 - alpha) / a0) as f32;
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = if y.abs() < 1e-30 { 0.0 } else { y };
        self.y1
    }
}

/// k-synth's per-sample coefficient `ct` (written for 44.1 kHz) at another rate, keeping its time constant.
pub fn ks_coeff(ct: f32, rate: f32) -> f32 {
    let ct = ct.clamp(0.0, 0.95) as f64;
    (1.0 - (1.0 - ct).powf(44_100.0 / rate as f64)) as f32
}

/// k-synth's `f` verb: two one-poles in series, the second fed back by `rs` (ksynth.c:774-788).
#[derive(Clone, Copy, Debug, Default)]
pub struct KsFilter {
    b0: f32,
    b1: f32,
}

impl KsFilter {
    pub fn tick(&mut self, x: f32, ct: f32, rs: f32) -> f32 {
        let ct = ct.min(0.95);
        let rs = rs.min(3.98);
        let input = x - rs * self.b1;
        self.b0 += ct * (input - self.b0);
        self.b1 += ct * (self.b0 - self.b1);
        self.b1
    }
}

/// A two-pole resonator at `freq` whose ring falls 60 dB in `decay_s`, scaled to about unity at its peak.
#[derive(Clone, Copy, Debug)]
pub struct Resonator {
    c1: f32,
    c2: f32,
    gain: f32,
    y1: f32,
    y2: f32,
}

impl Resonator {
    pub fn new(freq: f32, decay_s: f32, rate: f32) -> Self {
        let rate = rate as f64;
        let w = std::f64::consts::TAU * (freq as f64).clamp(1.0, (0.49 * rate).max(1.0)) / rate;
        let r = 0.001f64.powf(1.0 / ((decay_s as f64).max(1e-4) * rate));
        Self {
            c1: (2.0 * r * w.cos()) as f32,
            c2: (-r * r) as f32,
            gain: ((1.0 - r) * 2.0 * w.sin()) as f32,
            y1: 0.0,
            y2: 0.0,
        }
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.gain * x + self.c1 * self.y1 + self.c2 * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

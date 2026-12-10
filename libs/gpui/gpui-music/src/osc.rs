//! Oscillators: a PolyBLEP saw and pulse (Välimäki and Huovilainen's two-sample polynomial residual), a sine, the
//! Szabo supersaw (written from Adam Szabo's 2010 analysis of the JP-8000 super saw: the detune curve, the seven
//! offsets and the mix gains are his measured fits), the LFO shapes and pink and brown noise.

use std::f32::consts::TAU;

use crate::filter::Biquad;
use crate::rng::Rng;

/// The PolyBLEP residual at phase `t` (0..1) for a phase step `dt`: subtracted at a falling edge, it rounds the jump
/// over one sample either side.
pub fn poly_blep(t: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        0.0
    } else if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

/// A band-limited rising saw in -1..1.
#[derive(Clone, Debug, Default)]
pub struct Saw {
    phase: f32,
}

impl Saw {
    pub fn new(phase: f32) -> Self {
        Self {
            phase: phase.rem_euclid(1.0),
        }
    }

    pub fn tick(&mut self, freq: f32, rate: f32) -> f32 {
        let dt = (freq / rate).clamp(0.0, 0.5);
        let y = 2.0 * self.phase - 1.0 - poly_blep(self.phase, dt);
        self.phase += dt;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        y
    }
}

/// A band-limited pulse of duty `duty` (0..1, the share of a cycle at +1).
#[derive(Clone, Debug, Default)]
pub struct Pulse {
    phase: f32,
}

impl Pulse {
    pub fn new(phase: f32) -> Self {
        Self {
            phase: phase.rem_euclid(1.0),
        }
    }

    pub fn tick(&mut self, freq: f32, duty: f32, rate: f32) -> f32 {
        let dt = (freq / rate).clamp(0.0, 0.5);
        let d = duty.clamp(0.01, 0.99);
        let mut y = if self.phase < d { 1.0 } else { -1.0 };
        y += poly_blep(self.phase, dt);
        y -= poly_blep((self.phase + 1.0 - d).rem_euclid(1.0), dt);
        self.phase += dt;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        y
    }
}

/// A sine from a phase in cycles.
#[derive(Clone, Debug, Default)]
pub struct Sine {
    phase: f64,
}

impl Sine {
    pub fn new(phase: f32) -> Self {
        Self {
            phase: phase.rem_euclid(1.0) as f64,
        }
    }

    pub fn tick(&mut self, freq: f32, rate: f32) -> f32 {
        let y = (std::f64::consts::TAU * self.phase).sin() as f32;
        self.phase = (self.phase + freq as f64 / rate as f64).fract();
        y
    }
}

/// Szabo's seven voice offsets, as a share of the detune amount (voice 3 is the centre).
pub const SZABO_OFFSETS: [f32; 7] = [
    -0.110_023_13,
    -0.062_884_39,
    -0.019_523_56,
    0.0,
    0.019_912_21,
    0.062_165_38,
    0.107_452_42,
];

/// Szabo's detune curve: the knob (0..1) to the detune amount, his eleventh-order fit.
pub fn szabo_detune(x: f32) -> f32 {
    const C: [f64; 12] = [
        10_028.731_289_163_4,
        -50_818.865_204_592_4,
        111_363.480_872_936_8,
        -138_150.676_108_054_8,
        106_649.667_915_829_2,
        -53_046.964_275_187_5,
        17_019.951_858_008_0,
        -3_425.083_659_131_8,
        404.270_393_838_8,
        -24.187_882_439_1,
        0.671_741_763_4,
        0.003_011_559_6,
    ];
    let x = x.clamp(0.0, 1.0) as f64;
    C.iter().fold(0.0, |acc, c| acc * x + c) as f32
}

/// Szabo's mix gains for the knob (0..1): (the centre voice, each side voice).
pub fn szabo_mix(mix: f32) -> (f32, f32) {
    let m = mix.clamp(0.0, 1.0);
    (
        -0.553_66 * m + 0.997_85,
        -0.737_64 * m * m + 1.284_1 * m + 0.044_372,
    )
}

/// Seven saws at Szabo's offsets with seeded free-running phases, high-passed at the note so the stack keeps no mud.
#[derive(Clone, Debug)]
pub struct Supersaw {
    saws: [Saw; 7],
    hp: Biquad,
    hp_freq: f32,
}

impl Supersaw {
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        Self {
            saws: std::array::from_fn(|_| Saw::new(rng.unit())),
            hp: Biquad::default(),
            hp_freq: 0.0,
        }
    }

    /// One sample at `freq`, detune and mix knobs in 0..1.
    pub fn tick(&mut self, freq: f32, detune: f32, mix: f32, rate: f32) -> f32 {
        if (freq - self.hp_freq).abs() > 1e-3 {
            self.hp
                .set_highpass(freq, std::f32::consts::FRAC_1_SQRT_2, rate);
            self.hp_freq = freq;
        }
        let d = szabo_detune(detune);
        let (centre, side) = szabo_mix(mix);
        let mut acc = 0.0;
        for (i, saw) in self.saws.iter_mut().enumerate() {
            let v = saw.tick(freq * (1.0 + SZABO_OFFSETS[i] * d), rate);
            acc += if i == 3 { v * centre } else { v * side };
        }
        self.hp.tick(acc) * 0.5
    }
}

/// An LFO's shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wave {
    /// Falls from 1 to -1 over the cycle (the classic wub's shape).
    #[default]
    Saw,
    /// +1 for the first half, -1 for the second.
    Square,
    /// -1 at 0, 1 at the half.
    Tri,
    Sine,
}

/// The shape at a phase in cycles, in -1..1.
pub fn wave_at(wave: Wave, phase: f32) -> f32 {
    let p = phase.rem_euclid(1.0);
    match wave {
        Wave::Saw => 1.0 - 2.0 * p,
        Wave::Square => {
            if p < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        Wave::Tri => {
            if p < 0.5 {
                4.0 * p - 1.0
            } else {
                3.0 - 4.0 * p
            }
        }
        Wave::Sine => (TAU * p).sin(),
    }
}

/// Pink noise by Paul Kellet's refined filter (public domain): seven one-poles over white noise, about -3 dB an octave.
#[derive(Clone, Debug)]
pub struct Pink {
    rng: Rng,
    b: [f32; 7],
}

impl Pink {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
            b: [0.0; 7],
        }
    }

    pub fn tick(&mut self) -> f32 {
        let w = self.rng.bipolar();
        let b = &mut self.b;
        b[0] = 0.998_86 * b[0] + w * 0.055_517_9;
        b[1] = 0.993_32 * b[1] + w * 0.075_075_9;
        b[2] = 0.969_00 * b[2] + w * 0.153_852;
        b[3] = 0.866_50 * b[3] + w * 0.310_485_6;
        b[4] = 0.550_00 * b[4] + w * 0.532_952_2;
        b[5] = -0.761_6 * b[5] - w * 0.016_898_0;
        let y = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.536_2;
        b[6] = w * 0.115_926;
        y * 0.11
    }
}

/// Brown noise: white noise through a leaky integrator, about -6 dB an octave.
#[derive(Clone, Debug)]
pub struct Brown {
    rng: Rng,
    y: f32,
}

impl Brown {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
            y: 0.0,
        }
    }

    pub fn tick(&mut self) -> f32 {
        self.y = (self.y + 0.02 * self.rng.bipolar()) / 1.02;
        self.y * 3.5
    }
}

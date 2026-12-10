//! A five-band vowel filter: five band-passes in parallel at a vowel's formants, each at its level, so a pad or a
//! noise sings a, e, i, o or u, and a move between two vowels opens and closes the mouth.
//!
//! The bands are this crate's cookbook band-pass ([`Biquad::bandpass`], 0 dB at its centre) at Q = centre /
//! bandwidth. The formants are the tenor set of the formant table published in the Csound manual (its appendix of
//! formant values: centre, level and bandwidth of F1..F5 for each vowel): measurements, not code. strudel's vowel
//! filter (AGPL) was read for the technique only.

use crate::filter::Biquad;

/// The five vowels of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Vowel {
    A,
    E,
    I,
    O,
    U,
}

/// A vowel's five formants: centres in Hz, levels in dB against F1, bandwidths in Hz.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Formants {
    pub hz: [f32; 5],
    pub db: [f32; 5],
    pub bw: [f32; 5],
}

impl Vowel {
    pub const ALL: [Vowel; 5] = [Vowel::A, Vowel::E, Vowel::I, Vowel::O, Vowel::U];

    /// The table's tenor formants.
    pub fn formants(self) -> Formants {
        let (hz, db, bw) = match self {
            Vowel::A => (
                [650.0, 1080.0, 2650.0, 2900.0, 3250.0],
                [0.0, -6.0, -7.0, -8.0, -22.0],
                [80.0, 90.0, 120.0, 130.0, 140.0],
            ),
            Vowel::E => (
                [400.0, 1700.0, 2600.0, 3200.0, 3580.0],
                [0.0, -14.0, -12.0, -14.0, -20.0],
                [70.0, 80.0, 100.0, 120.0, 120.0],
            ),
            Vowel::I => (
                [290.0, 1870.0, 2800.0, 3250.0, 3540.0],
                [0.0, -15.0, -18.0, -20.0, -30.0],
                [40.0, 90.0, 100.0, 120.0, 120.0],
            ),
            Vowel::O => (
                [400.0, 800.0, 2600.0, 2800.0, 3000.0],
                [0.0, -10.0, -12.0, -12.0, -26.0],
                [40.0, 80.0, 100.0, 120.0, 120.0],
            ),
            Vowel::U => (
                [350.0, 600.0, 2700.0, 2900.0, 3300.0],
                [0.0, -20.0, -17.0, -14.0, -26.0],
                [40.0, 60.0, 100.0, 120.0, 120.0],
            ),
        };
        Formants { hz, db, bw }
    }
}

impl Formants {
    /// The way from `self` (`t` = 0) to `to` (`t` = 1): centres and bandwidths on a log scale, levels in dB.
    pub fn lerp(&self, to: &Formants, t: f32) -> Formants {
        let t = t.clamp(0.0, 1.0);
        // held at 1 Hz or more, so a zero (or a not-a-number) end cannot make the log-scale move NaN
        let geo = |a: f32, b: f32| {
            let (a, b) = (a.max(1.0), b.max(1.0));
            a * (b / a).powf(t)
        };
        let mut out = *self;
        for i in 0..5 {
            out.hz[i] = geo(self.hz[i], to.hz[i]);
            out.bw[i] = geo(self.bw[i], to.bw[i]);
            out.db[i] = self.db[i] + (to.db[i] - self.db[i]) * t;
        }
        out
    }
}

/// Five band-passes in parallel, one a formant.
#[derive(Clone, Debug)]
pub struct VowelFilter {
    bands: [Biquad; 5],
    gains: [f32; 5],
    rate: f32,
}

impl VowelFilter {
    pub fn new(formants: &Formants, rate: u32) -> Self {
        let mut f = Self {
            bands: [Biquad::default(); 5],
            gains: [0.0; 5],
            rate: rate as f32,
        };
        f.set(formants);
        f
    }

    /// Moves the bands to `formants`, keeping their state (so a sweep has no click).
    pub fn set(&mut self, formants: &Formants) {
        for (i, band) in self.bands.iter_mut().enumerate() {
            let q = formants.hz[i] / formants.bw[i].max(1.0);
            band.set_bandpass(formants.hz[i], q, self.rate);
            self.gains[i] = 10f32.powf(formants.db[i] / 20.0);
        }
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        self.bands
            .iter_mut()
            .zip(self.gains)
            .map(|(band, g)| band.tick(x) * g)
            .sum()
    }

    /// Filters `x` in place.
    pub fn process(&mut self, x: &mut [f32]) {
        for v in x {
            *v = self.tick(*v);
        }
    }
}

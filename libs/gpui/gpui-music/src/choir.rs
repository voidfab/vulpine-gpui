//! A sustained voice for a scored swell. One throat, two moving resonances.
//! Unlike a sample transposed up the keyboard, the resonances need not move
//! with the fundamental. A cluster can share a vowel while its pitches split.

use crate::{filter::Biquad, osc::Pink};
use std::f32::consts::TAU;

const PARTIALS: usize = 20;
const BLOCK: usize = 48;

/// A phase-continuous harmonic source. No allocations in the sample loop.
pub struct Throat {
    rate: f32,
    phase: f32,
    amplitudes: [f32; PARTIALS],
    deltas: [f32; PARTIALS],
    left: usize,
    turbulence: Pink,
    breath: Biquad,
}

impl Throat {
    pub fn new(rate: u32, seed: u64) -> Self {
        Self {
            rate: rate as f32,
            phase: 0.,
            amplitudes: [0.; PARTIALS],
            deltas: [0.; PARTIALS],
            left: 0,
            turbulence: Pink::new(seed),
            breath: Biquad::bandpass(1700., 1.4, rate as f32),
        }
    }

    /// Frequency and resonance centers in Hz. Pressure (0..1) opens the
    /// upper register and adds breath noise. The player's envelope sets the level.
    pub fn tick(&mut self, hz: f32, centres: [f32; 2], pressure: f32) -> f32 {
        let pressure = pressure.clamp(0., 1.);
        let hz = hz.clamp(1., (self.rate * 0.45).max(1.));
        if self.left == 0 {
            for (i, delta) in self.deltas.iter_mut().enumerate() {
                let n = (i + 1) as f32;
                let f = hz * n;
                let peak = |centre: f32, width: f32| 1. / (1. + ((f - centre) / width).powi(2));
                let low = peak(centres[0], 54. + 0.27 * hz);
                let high = peak(centres[1], 96. + 0.38 * hz);
                let roll = (5. - 11. * f / self.rate).clamp(0., 1.);
                let target =
                    roll * (0.26 / n + (0.18 + 0.37 * pressure) * low + 0.28 * pressure * high);
                *delta = (target - self.amplitudes[i]) / BLOCK as f32;
            }
            self.left = BLOCK;
        }
        self.left -= 1;
        let noise = self.turbulence.tick();
        self.phase = (self.phase + hz * (1. + 0.006 * noise) / self.rate).fract();
        // sin((n+1)x) = 2cos(x)sin(nx) - sin((n-1)x). One trig pair
        // for the whole register; restart the recurrence on each sample.
        let (mut current, cos) = (TAU * self.phase).sin_cos();
        let mut last = 0.;
        let mut sum = 0.;
        for (amp, delta) in self.amplitudes.iter_mut().zip(&self.deltas) {
            *amp += delta;
            sum += *amp * current;
            (last, current) = (current, 2. * cos * current - last);
        }
        sum + self.breath.tick(noise) * pressure * (0.14 + 0.24 * sum.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abyss_throat_tracks_a_formant_across_the_same_note() {
        let strongest = |centre| {
            let mut t = Throat::new(48_000, 41);
            let mut energy = [0.; 2];
            for i in 0..4800 {
                let sample = t.tick(100., [centre, 1400.], 1.);
                for (bin, harmonic) in energy.iter_mut().zip([4., 8.]) {
                    *bin += sample * (TAU * harmonic * (i + 1) as f32 / 480.).sin();
                }
            }
            energy
        };
        let [low, high] = strongest(400.);
        assert!(low > 3. * high.abs());
        let [low, high] = strongest(800.);
        assert!(high > 3. * low.abs());
    }

    #[test]
    fn a_rate_of_nothing_is_no_panic() {
        for rate in [0, 1, 2] {
            let mut t = Throat::new(rate, 41);
            t.tick(100., [400., 1400.], 0.5);
        }
    }
}

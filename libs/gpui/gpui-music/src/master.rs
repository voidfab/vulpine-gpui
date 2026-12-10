//! The master stage: wavenerd's lookahead limiter (src/audio/LookaheadLimiterProcessor.js:46-108, MIT,
//! Copyright (c) 2020-2026 0b5vr; LICENSE-wavenerd beside this crate), itself musicdsp.org #274. Blocks of 128: the
//! peak of both channels held over a 256-sample window, the gain reduction 1 - min(1/peak, 1) smoothed by two
//! cascaded 128-tap moving averages, an exponential release, applied to the input two blocks late.
//!
//! [`limit`] runs it over a whole render, takes the two blocks of latency back out and holds a ceiling below 1; its
//! last step clamps to the ceiling, a catch for the part in ten thousand the moving average can leave over it.

/// The block the limiter works in.
pub const BLOCK: usize = 128;
/// The delay between a sample going in and coming out.
pub const LATENCY: usize = 2 * BLOCK;

/// The limiter's state (one instance a stereo stream).
#[derive(Clone, Debug)]
pub struct Limiter {
    release_coeff: f32,
    head: usize,
    factor: f32,
    input: [[f32; 2 * BLOCK]; 2],
    abs: [f32; 2 * BLOCK],
    ma1: [f32; BLOCK],
    sum1: f32,
    ma2: [f32; BLOCK],
    sum2: f32,
    peak: f32,
    i_peak: usize,
}

impl Limiter {
    /// `release_s` is the gain's recovery time constant (upstream's `release`, 0.1 s).
    pub fn new(rate: u32, release_s: f32) -> Self {
        Self {
            release_coeff: (-1.0 / (rate as f32 * release_s.max(1e-4))).exp(),
            head: 0,
            factor: 0.0,
            input: [[0.0; 2 * BLOCK]; 2],
            abs: [0.0; 2 * BLOCK],
            ma1: [0.0; BLOCK],
            sum1: 0.0,
            ma2: [0.0; BLOCK],
            sum2: 0.0,
            peak: 0.0,
            i_peak: 0,
        }
    }

    /// One block: each slice is [`BLOCK`] long. The output is the input of two blocks ago at the limited gain.
    pub fn process_block(
        &mut self,
        in_l: &[f32],
        in_r: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        assert!(
            in_l.len() == BLOCK
                && in_r.len() == BLOCK
                && out_l.len() == BLOCK
                && out_r.len() == BLOCK
        );
        for i in 0..BLOCK {
            let at = self.head + i;
            self.abs[at] = in_l[i].abs().max(in_r[i].abs());
            // peak hold: when the held peak leaves the window, find the next one (upstream's "naive" rescan)
            if self.i_peak == at {
                self.peak = 0.0;
                for j in 0..2 * BLOCK {
                    if self.abs[j] > self.peak {
                        self.peak = self.abs[j];
                        self.i_peak = j;
                    }
                }
            }
            if self.abs[at] > self.peak {
                self.peak = self.abs[at];
                self.i_peak = at;
            }
            // 1 - gain, for precision on small reductions
            let mut factor = 1.0 - (1.0 / self.peak).min(1.0);
            self.sum1 += factor - self.ma1[i];
            self.ma1[i] = factor;
            factor = self.sum1 / BLOCK as f32;
            self.sum2 += factor - self.ma2[i];
            self.ma2[i] = factor;
            factor = self.sum2 / BLOCK as f32;
            self.factor = factor.max(self.factor * self.release_coeff);
            let gain = 1.0 - self.factor;
            out_l[i] = self.input[0][at] * gain;
            out_r[i] = self.input[1][at] * gain;
            self.input[0][at] = in_l[i];
            self.input[1][at] = in_r[i];
        }
        self.head = (self.head + BLOCK) % (2 * BLOCK);
    }
}

/// Limits a stereo render in place to `ceiling` (1.0 is 0 dBFS), with the latency taken out so the output lines up
/// with the input; `release_s` as in [`Limiter::new`].
pub fn limit(left: &mut [f32], right: &mut [f32], rate: u32, release_s: f32, ceiling: f32) {
    assert_eq!(left.len(), right.len());
    let ceiling = ceiling.clamp(1e-3, 1.0);
    let n = left.len();
    let blocks = (n + LATENCY).div_ceil(BLOCK);
    let mut lim = Limiter::new(rate, release_s);
    let (mut il, mut ir) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
    let (mut ol, mut or) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
    for b in 0..blocks {
        for i in 0..BLOCK {
            let k = b * BLOCK + i;
            il[i] = if k < n { left[k] / ceiling } else { 0.0 };
            ir[i] = if k < n { right[k] / ceiling } else { 0.0 };
        }
        lim.process_block(&il, &ir, &mut ol, &mut or);
        for i in 0..BLOCK {
            let k = b * BLOCK + i;
            if k >= LATENCY && k - LATENCY < n {
                left[k - LATENCY] = (ol[i] * ceiling).clamp(-ceiling, ceiling);
                right[k - LATENCY] = (or[i] * ceiling).clamp(-ceiling, ceiling);
            }
        }
    }
}

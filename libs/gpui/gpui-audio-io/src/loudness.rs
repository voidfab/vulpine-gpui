//! How loud a render is, as ITU-R BS.1770 hears it: the K-weighting (a high shelf for the head, then a high-pass for
//! how little the ear hears low), the gated integrated loudness of BS.1770-4 for a whole render, the loudest window
//! for a short sound (how cuelume level-matches its cues) and the sample peak.
//!
//! The K-weighting is designed from BS.1770's analogue prototype as libebur128 designs it (the published shelf and
//! high-pass parameters), so any rate gets it; at 48 kHz it lands on the standard's table. Filtering and sums run in
//! f64.

use std::f64::consts::PI;

/// One biquad normalised by a0: `[b0, b1, b2, a1, a2]`.
pub type KWeightStage = [f64; 5];

/// BS.1770's two K-weighting stages at one sample rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KWeighting {
    /// The head's high shelf (+4 dB above about 1.7 kHz).
    pub shelf: KWeightStage,
    /// The high-pass at about 38 Hz.
    pub highpass: KWeightStage,
}

impl KWeighting {
    /// The K-weighting at `sample_rate`.
    pub fn at(sample_rate: u32) -> Self {
        let fs = f64::from(sample_rate);
        let (f0, gain_db, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
        let k = (PI * f0 / fs).tan();
        let vh = 10f64.powf(gain_db / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        let shelf = [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
            2.0 * (k * k - 1.0) / a0,
            (1.0 - k / q + k * k) / a0,
        ];
        let (f0, q) = (38.13547087602444, 0.5003270373238773);
        let k = (PI * f0 / fs).tan();
        let a0 = 1.0 + k / q + k * k;
        let highpass = [
            1.0,
            -2.0,
            1.0,
            2.0 * (k * k - 1.0) / a0,
            (1.0 - k / q + k * k) / a0,
        ];
        KWeighting { shelf, highpass }
    }

    /// `samples` through both stages, in f64.
    pub fn apply(&self, samples: &[f32]) -> Vec<f64> {
        let x: Vec<f64> = samples.iter().copied().map(f64::from).collect();
        filter(&filter(&x, &self.shelf), &self.highpass)
    }
}

fn filter(x: &[f64], k: &KWeightStage) -> Vec<f64> {
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|&v| {
            let y = k[0] * v + k[1] * x1 + k[2] * x2 - k[3] * y1 - k[4] * y2;
            (x2, x1, y2, y1) = (x1, v, y1, y);
            y
        })
        .collect()
}

/// A mean square of K-weighted samples as LUFS.
fn lufs(mean_square: f64) -> f64 {
    -0.691 + 10.0 * mean_square.log10()
}

/// Integrated loudness in LUFS over `channels` (each weighted 1, as BS.1770 weighs left, right and centre; the
/// shortest channel sets the length): K-weighting, 400 ms blocks every 100 ms, the -70 LUFS absolute gate and the
/// -10 LU relative gate (BS.1770-4). Silence, no channel, or a render shorter than one block reads -inf. Every
/// channel weighs 1: the 1.41 weight BS.1770 gives the surround channels is not applied, so pass a 5.1 mix's surrounds
/// pre-scaled if it matters.
pub fn integrated(channels: &[&[f32]], sample_rate: u32) -> f64 {
    let k = KWeighting::at(sample_rate);
    let weighted: Vec<Vec<f64>> = channels.iter().map(|c| k.apply(c)).collect();
    let n = weighted.iter().map(Vec::len).min().unwrap_or(0);
    let rate = f64::from(sample_rate);
    let block = (0.4 * rate).round() as usize;
    let hop = (0.1 * rate).round() as usize;
    if n < block || block == 0 || hop == 0 {
        return f64::NEG_INFINITY;
    }
    // running sums of squares so each block is one subtraction
    let mut cum = vec![0.0f64; n + 1];
    for i in 0..n {
        let mut sum = cum[i];
        for channel in &weighted {
            sum += channel[i] * channel[i];
        }
        cum[i + 1] = sum;
    }
    let blocks: Vec<f64> = (0..=(n - block) / hop)
        .map(|j| (cum[j * hop + block] - cum[j * hop]) / block as f64)
        .collect();
    let above: Vec<f64> = blocks
        .into_iter()
        .filter(|m| *m > 0.0 && lufs(*m) > -70.0)
        .collect();
    if above.is_empty() {
        return f64::NEG_INFINITY;
    }
    let relative = lufs(above.iter().sum::<f64>() / above.len() as f64) - 10.0;
    let gated: Vec<f64> = above.into_iter().filter(|m| lufs(*m) > relative).collect();
    lufs(gated.iter().sum::<f64>() / gated.len() as f64)
}

/// The loudest `window_seconds` of `samples`, K-weighted, in LUFS: how loud a short sound is heard (cuelume sums a
/// cue over its loudest 100 ms). A full-scale 997 Hz sine reads -3.01 at any rate; silence reads about -200.
pub fn loudest(samples: &[f32], sample_rate: u32, window_seconds: f64) -> f64 {
    let weighted = KWeighting::at(sample_rate).apply(samples);
    let window = ((window_seconds * f64::from(sample_rate)).round() as usize).max(1);
    let (mut sum, mut best) = (0.0f64, 0.0f64);
    for (i, value) in weighted.iter().enumerate() {
        sum += value * value;
        if i >= window {
            sum -= weighted[i - window] * weighted[i - window];
        }
        best = best.max(sum);
    }
    -0.691 + 10.0 * (best / window as f64 + 1e-20).log10()
}

/// The largest absolute sample.
pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |peak, v| peak.max(v.abs()))
}

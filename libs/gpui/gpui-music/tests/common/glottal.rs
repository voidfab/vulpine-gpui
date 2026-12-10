//! Synthetic voiced and unvoiced signals for the pitch and tune tests (no voice audio): a band-limited glottal source
//! whose pitch follows a given curve exactly, through two-pole formant resonators, and seeded white noise.
#![allow(dead_code)]

use std::f64::consts::{PI, TAU};

use vulpine_gpui_music::rng::Rng;

/// The rate the tests make and tune voices at: the TTS's own.
pub const RATE: u32 = 24_000;
/// /ɑ/: F1..F4 and their bandwidths in Hz.
pub const FORMANTS: [f64; 4] = [730.0, 1090.0, 2440.0, 3400.0];
pub const BANDWIDTHS: [f64; 4] = [80.0, 90.0, 120.0, 150.0];

/// A voiced signal `secs` long whose f0 at time t is `f0(t)` exactly: the harmonics of a phase accumulator, each
/// at 1/k (a glottal source's -6 dB per octave), every harmonic below 0.45 × the rate, through one resonator per
/// formant; scaled to `peak`.
pub fn voiced(f0: impl Fn(f64) -> f64, secs: f64, formants: &[f64], peak: f32) -> Vec<f32> {
    let fs = RATE as f64;
    let n = (secs * fs) as usize;
    let mut phase = 0.0f64;
    let mut x: Vec<f64> = (0..n)
        .map(|i| {
            let f = f0(i as f64 / fs);
            phase = (phase + TAU * f / fs) % TAU;
            let top = ((0.45 * fs / f) as usize).max(1);
            (1..=top).map(|k| (k as f64 * phase).sin() / k as f64).sum()
        })
        .collect();
    for (f, bw) in formants.iter().zip(BANDWIDTHS) {
        let r = (-PI * bw / fs).exp();
        let c1 = 2.0 * r * (TAU * f / fs).cos();
        let c2 = -r * r;
        let (mut y1, mut y2) = (0.0, 0.0);
        for v in &mut x {
            let y = (1.0 - r) * *v + c1 * y1 + c2 * y2;
            y2 = y1;
            y1 = y;
            *v = y;
        }
    }
    let p = x.iter().fold(0.0f64, |m, v| m.max(v.abs())).max(1e-12);
    x.iter().map(|v| (v * peak as f64 / p) as f32).collect()
}

/// White noise `secs` long at RMS `rms`, from `seed`.
pub fn noise(secs: f64, rms: f32, seed: u64) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let n = (secs * RATE as f64) as usize;
    // a uniform [-1, 1) sample has RMS 1/sqrt(3)
    (0..n).map(|_| rng.bipolar() * rms * 3f32.sqrt()).collect()
}

/// A piecewise curve: holds at each of `holds` (Hz) for `hold_s`, gliding between neighbours over `glide_s` in
/// equal cents. Returns the curve and its length in seconds.
pub fn steps(holds: &[f64], hold_s: f64, glide_s: f64) -> (impl Fn(f64) -> f64 + Clone, f64) {
    let holds = holds.to_vec();
    let seg = hold_s + glide_s;
    let total = holds.len() as f64 * hold_s + (holds.len() - 1) as f64 * glide_s;
    let curve = move |t: f64| {
        let k = ((t / seg) as usize).min(holds.len() - 1);
        let into = t - k as f64 * seg;
        if into <= hold_s || k + 1 >= holds.len() {
            holds[k]
        } else {
            let u = (into - hold_s) / glide_s;
            holds[k] * (holds[k + 1] / holds[k]).powf(u)
        }
    };
    (curve, total)
}

/// The RMS of `x[from..to]`.
pub fn rms(x: &[f32]) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|v| (*v as f64) * (*v as f64)).sum::<f64>() / x.len() as f64).sqrt() as f32
}

/// The largest step between neighbouring samples.
pub fn max_step(x: &[f32]) -> f32 {
    x.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
}

/// `x` played `ratio` times faster by linear interpolation (pitch and formants both move): the control a
/// formant-preserving shift is judged against.
pub fn resample_by(x: &[f32], ratio: f64) -> Vec<f32> {
    let n = (x.len() as f64 / ratio) as usize;
    (0..n)
        .map(|i| {
            let p = i as f64 * ratio;
            let j = p as usize;
            let a = x.get(j).copied().unwrap_or(0.0);
            let b = x.get(j + 1).copied().unwrap_or(0.0);
            a + (b - a) * (p - j as f64) as f32
        })
        .collect()
}

/// The first three peaks of the LPC envelope (order 14, 40 ms windows every 10 ms, pre-emphasised: sws's fit)
/// averaged in dB over `x[from..to]`, between 200 Hz and 4 kHz, in Hz.
pub fn formant_peaks(x: &[f32], from: usize, to: usize) -> Vec<f32> {
    use vulpine_gpui_music::sws::fit_lpc;
    let hop = (RATE / 100) as usize;
    let lpc = fit_lpc(&x[from..to], RATE, 14, hop, Some(4 * hop));
    let bins = 1024usize;
    let nyq = RATE as f64 / 2.0;
    let mut env = vec![0.0f64; bins];
    let mut used = 0usize;
    for f in 2..lpc.frames().saturating_sub(2) {
        let a = lpc.row(f);
        if a.iter().all(|v| *v == 0.0) {
            continue;
        }
        used += 1;
        for (b, e) in env.iter_mut().enumerate() {
            let w = PI * b as f64 / bins as f64;
            let (mut re, mut im) = (0.0, 0.0);
            for (k, c) in a.iter().enumerate() {
                re += c * (w * k as f64).cos();
                im -= c * (w * k as f64).sin();
            }
            *e += -10.0 * (re * re + im * im).log10();
        }
    }
    assert!(used > 0, "no frame was fitted");
    let hz = |b: usize| (b as f64 * nyq / bins as f64) as f32;
    let mut peaks = Vec::new();
    for b in 1..bins - 1 {
        let f = hz(b);
        if (200.0..4000.0).contains(&f) && env[b] > env[b - 1] && env[b] >= env[b + 1] {
            // parabolic refinement
            let (l, c, r) = (env[b - 1], env[b], env[b + 1]);
            let d = 0.5 * (l - r) / (l - 2.0 * c + r);
            peaks.push(((b as f64 + d) * nyq / bins as f64) as f32);
        }
    }
    peaks.truncate(3);
    peaks
}

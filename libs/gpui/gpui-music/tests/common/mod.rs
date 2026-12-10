//! Helpers the DSP tests share: signals and the measurements the asserts read.
#![allow(dead_code)]

use std::f32::consts::TAU;

pub const RATE: u32 = 48_000;
pub const RATE_F: f32 = 48_000.0;

/// A unit impulse `n` samples long.
pub fn impulse(n: usize) -> Vec<f32> {
    let mut v = vec![0.0; n];
    if n > 0 {
        v[0] = 1.0;
    }
    v
}

/// `amp` × sin(2π f t), `secs` long at RATE.
pub fn sine(freq: f32, amp: f32, secs: f32) -> Vec<f32> {
    let n = (secs * RATE_F) as usize;
    (0..n)
        .map(|i| amp * (TAU * freq * i as f32 / RATE_F).sin())
        .collect()
}

/// Upward zero crossings per second over [from_s, to_s): the frequency of a clean tone.
pub fn crossing_hz(x: &[f32], rate: f32, from_s: f32, to_s: f32) -> f32 {
    let a = (from_s * rate) as usize;
    let b = ((to_s * rate) as usize).min(x.len());
    let mut first = None;
    let mut last = 0usize;
    let mut count = 0usize;
    for i in a.max(1)..b {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            if first.is_none() {
                first = Some(i);
            } else {
                count += 1;
            }
            last = i;
        }
    }
    match first {
        Some(f) if count > 0 => count as f32 * rate / (last - f) as f32,
        _ => 0.0,
    }
}

/// The mean frequency of a tone's first cycle: the rate over the index of its first upward zero crossing.
pub fn first_cycle_hz(x: &[f32], rate: f32) -> f32 {
    match (1..x.len()).find(|i| x[i - 1] < 0.0 && x[*i] >= 0.0) {
        Some(i) => rate / i as f32,
        None => 0.0,
    }
}

/// The largest |x| over a range of samples.
pub fn peak_in(x: &[f32], from: usize, to: usize) -> f32 {
    x[from.min(x.len())..to.min(x.len())]
        .iter()
        .fold(0.0f32, |m, v| m.max(v.abs()))
}

/// Root mean square over a range of samples.
pub fn rms_in(x: &[f32], from: usize, to: usize) -> f32 {
    let s = &x[from.min(x.len())..to.min(x.len())];
    if s.is_empty() {
        return 0.0;
    }
    (s.iter().map(|v| (*v as f64) * (*v as f64)).sum::<f64>() / s.len() as f64).sqrt() as f32
}

pub fn all_finite(x: &[f32]) -> bool {
    x.iter().all(|v| v.is_finite())
}

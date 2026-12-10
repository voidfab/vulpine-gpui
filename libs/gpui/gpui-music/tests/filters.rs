//! filter: the eurorack-js ladder, the Audio EQ Cookbook biquads (rlpf) and the k-synth one-pole pair.
mod common;

use common::*;
use vulpine_gpui_music::analysis::fnv1a;
use vulpine_gpui_music::filter::{ks_coeff, ladder_knob_hz, soft_limit, Biquad, KsFilter, Ladder};

// Goldens: FNV-1a over the f32 bits, pinned on macOS/aarch64 (see the gate on each golden test).
/// The ladder's first 64 impulse samples at knob 0.5 (632 Hz), resonance 0.3, 48 kHz (pinned from the port).
const LADDER_IR_GOLDEN: u64 = 0x7184_b580_21f1_2b8a;
/// An rlpf impulse at 1 kHz, rq 0.2, 256 samples.
const RLPF_IR_GOLDEN: u64 = 0xab90_39e8_481f_9e7b;

#[test]
fn rlpf_first_samples_follow_the_cookbook_formula() {
    let (f, q, fs) = (1000.0f64, 2.0f64, 48_000.0f64);
    let w0 = std::f64::consts::TAU * f / fs;
    let (cos, alpha) = (w0.cos(), w0.sin() / (2.0 * q));
    let a0 = 1.0 + alpha;
    let b0 = (1.0 - cos) / 2.0 / a0;
    let b1 = (1.0 - cos) / a0;
    let a1 = -2.0 * cos / a0;
    let mut bq = Biquad::rlpf(1000.0, 0.5, RATE_F);
    let y0 = bq.tick(1.0) as f64;
    let y1 = bq.tick(0.0) as f64;
    assert!((y0 - b0).abs() < 1e-7, "y0 {y0} vs b0 {b0}");
    assert!((y1 - (b1 - a1 * b0)).abs() < 1e-6, "y1 {y1}");
}

#[test]
fn rlpf_rings_at_its_cutoff_by_one_over_rq() {
    let mut bq = Biquad::rlpf(1000.0, 0.25, RATE_F);
    let x = sine(1000.0, 1.0, 1.0);
    let y: Vec<f32> = x.iter().map(|v| bq.tick(*v)).collect();
    let p = peak_in(&y, 43_200, 48_000);
    assert!(
        (p - 4.0).abs() < 0.08,
        "gain at the cutoff {p}, want 1/rq = 4"
    );
}

#[test]
// The goldens hash exact f32 bits, and sin, exp, tanh and powf come from the platform's libm: they are pinned on
// macOS/aarch64 (the build hosts) and only judged there; other targets run the behaviour tests alone.
#[cfg_attr(
    not(all(target_os = "macos", target_arch = "aarch64")),
    ignore = "golden hashes are pinned to macOS/aarch64 libm"
)]
fn rlpf_impulse_is_golden() {
    let mut bq = Biquad::rlpf(1000.0, 0.2, RATE_F);
    let y: Vec<f32> = impulse(256).iter().map(|v| bq.tick(*v)).collect();
    assert_eq!(fnv1a(&y), RLPF_IR_GOLDEN, "rlpf impulse hash");
}

#[test]
fn ladder_knob_spans_20_hz_to_20_khz() {
    assert!((ladder_knob_hz(0.0) - 20.0).abs() < 1e-3);
    assert!((ladder_knob_hz(1.0) - 20_000.0).abs() < 0.5);
    assert!((ladder_knob_hz(0.5) - 632.455_5).abs() < 0.01);
}

#[test]
fn ladder_passes_dc_at_unity_without_resonance() {
    let mut l = Ladder::new(RATE);
    let mut y = 0.0;
    for _ in 0..48_000 {
        y = l.tick(0.5, 1000.0, 0.0);
    }
    assert!((y - 0.5).abs() < 0.005, "dc out {y}");
}

#[test]
fn ladder_falls_at_least_40_db_three_octaves_up() {
    let mut l = Ladder::new(RATE);
    let x = sine(2400.0, 0.5, 1.0);
    let y: Vec<f32> = x.iter().map(|v| l.tick(*v, 300.0, 0.0)).collect();
    let g = rms_in(&y, 24_000, 48_000) / rms_in(&x, 24_000, 48_000);
    assert!(g < 0.01, "gain three octaves above the cutoff {g}");
}

#[test]
fn ladder_self_oscillates_at_full_resonance() {
    let mut l = Ladder::new(RATE);
    let y: Vec<f32> = (0..48_000).map(|_| l.tick(0.0, 1000.0, 1.1)).collect();
    assert!(all_finite(&y));
    let p = peak_in(&y, 43_200, 48_000);
    assert!(p > 0.05 && p <= 1.0, "self-oscillation peak {p}");
    let hz = crossing_hz(&y, RATE_F, 0.9, 1.0);
    assert!(
        (hz - 1000.0).abs() < 250.0,
        "self-oscillation near the cutoff: {hz} Hz"
    );
}

#[test]
// The goldens hash exact f32 bits, and sin, exp, tanh and powf come from the platform's libm: they are pinned on
// macOS/aarch64 (the build hosts) and only judged there; other targets run the behaviour tests alone.
#[cfg_attr(
    not(all(target_os = "macos", target_arch = "aarch64")),
    ignore = "golden hashes are pinned to macOS/aarch64 libm"
)]
fn ladder_impulse_is_golden() {
    let mut l = Ladder::new(RATE);
    let y: Vec<f32> = impulse(64)
        .iter()
        .map(|v| l.tick(*v, ladder_knob_hz(0.5), 0.3))
        .collect();
    assert!(y.iter().any(|v| *v != 0.0));
    assert_eq!(fnv1a(&y), LADDER_IR_GOLDEN, "ladder impulse hash");
}

#[test]
fn soft_limit_is_transparent_below_the_knee_and_bounded() {
    assert_eq!(soft_limit(0.5), 0.5);
    assert_eq!(soft_limit(-0.95), -0.95);
    assert!(soft_limit(10.0) <= 1.0 && soft_limit(10.0) > 0.99);
    assert!(soft_limit(-10.0) >= -1.0);
    assert_eq!(soft_limit(f32::NAN), 0.0);
}

#[test]
fn ks_filter_settles_to_dc_and_keeps_its_cutoff_across_rates() {
    let mut f = KsFilter::default();
    let mut y = 0.0;
    for _ in 0..10_000 {
        y = f.tick(1.0, 0.06, 0.0);
    }
    assert!((y - 1.0).abs() < 1e-4);
    assert!((ks_coeff(0.06, 44_100.0) - 0.06).abs() < 1e-6);
    // the same time constant in seconds: rate × ln(1 - c) is the log decay a second ((1 - c)^rate itself underflows)
    let a = 44_100.0 * (1.0f64 - ks_coeff(0.06, 44_100.0) as f64).ln();
    let b = 48_000.0 * (1.0f64 - ks_coeff(0.06, 48_000.0) as f64).ln();
    assert!((a - b).abs() / a.abs() < 1e-3, "{a} against {b}");
}

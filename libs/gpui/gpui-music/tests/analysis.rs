//! analysis: the Schroeder RT60 fit, the FFT and the golden hash (loudness is vulpine-gpui-audio-io's, tested there).
mod common;

use common::*;
use vulpine_gpui_music::analysis::{fft, fnv1a, rt60_schroeder};
use vulpine_gpui_music::rng::Rng;

#[test]
fn rt60_schroeder_recovers_a_known_decay() {
    let mut rng = Rng::new(3);
    let rt = 1.5f32;
    let x: Vec<f32> = (0..4 * RATE as usize)
        .map(|i| rng.bipolar() * 10f32.powf(-3.0 * i as f32 / RATE_F / rt))
        .collect();
    let got = rt60_schroeder(&x, RATE).unwrap();
    assert!((got - rt).abs() / rt < 0.05, "RT60 {got} s, want {rt} s");
}

#[test]
fn rt60_needs_a_decay() {
    assert_eq!(rt60_schroeder(&[0.0; 1000], RATE), None);
}

#[test]
fn fft_finds_a_bin() {
    let n = 1024;
    let mut re: Vec<f64> = (0..n)
        .map(|i| (std::f64::consts::TAU * 32.0 * i as f64 / n as f64).sin())
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    let mag: Vec<f64> = (0..n / 2)
        .map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt())
        .collect();
    let best = (0..n / 2)
        .max_by(|a, b| mag[*a].total_cmp(&mag[*b]))
        .unwrap();
    assert_eq!(best, 32);
    assert!((mag[32] - n as f64 / 2.0).abs() < 1e-6);
}

#[test]
fn fnv1a_hashes_sample_bits() {
    assert_eq!(fnv1a(&[]), 0xcbf2_9ce4_8422_2325);
    assert_ne!(fnv1a(&[0.0]), fnv1a(&[-0.0]));
}

#[test]
fn rng_is_seeded() {
    let (mut a, mut b) = (Rng::new(1), Rng::new(1));
    for _ in 0..100 {
        assert_eq!(a.next_u64(), b.next_u64());
    }
    let u = Rng::new(5).unit();
    assert!((0.0..1.0).contains(&u));
}

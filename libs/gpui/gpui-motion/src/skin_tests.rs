//! The skin's sphere mean is taken out exactly, so a bulge never changes a figure's size.

use super::*;

/// Stable directions on the unit sphere (a Fibonacci lattice, upstream's `fibDir`).
#[allow(clippy::cast_precision_loss)]
fn fib(i: usize, n: usize) -> [f32; 3] {
    let golden = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    let y = 1.0 - 2.0 * (i as f64 + 0.5) / n as f64;
    let r = (1.0 - y * y).sqrt();
    let a = i as f64 * golden;
    [(r * a.cos()) as f32, y as f32, (r * a.sin()) as f32]
}

#[allow(clippy::cast_precision_loss)]
fn mean_over_sphere(f: impl Fn([f32; 3]) -> f32, n: usize) -> f64 {
    (0..n).map(|i| f64::from(f(fib(i, n)))).sum::<f64>() / n as f64
}

#[test]
fn the_skins_mean_over_a_4096_point_sphere_is_zero_at_every_clock_and_bulge_size() {
    for radius in [0.5, 1.0, 1.75, 3.0] {
        for t in [0.0, 1.7, 5.3, 11.0, 40.0] {
            let f = field(0.3, 0.155, t, radius);
            let mean = mean_over_sphere(f, 4096);
            assert!(mean.abs() < 1e-3, "radius {radius} t {t}: mean {mean}");
        }
    }
}

/// The control: without the subtraction the same field averages far from 0, so the test above measures the correction.
#[test]
fn without_the_correction_the_mean_drifts() {
    let mut worst = 0.0f64;
    for t in [0.0, 1.7, 5.3, 11.0] {
        let f = field(0.3, 0.155, t, 1.75);
        let raw = move |p: [f32; 3]| f(p) + sphere_mean(0.3, 0.155, t, 1.75);
        worst = worst.max(mean_over_sphere(raw, 4096).abs());
    }
    assert!(
        worst > 0.02,
        "the uncorrected mean stays near 0 ({worst}): the test would not see a missing correction"
    );
}

#[test]
fn the_field_bends_and_its_strength_scales_it() {
    let f = field(0.3, 0.155, 2.0, 1.75);
    let g = field(0.6, 0.31, 2.0, 1.75);
    let (lo, hi) = (0..512)
        .map(|i| f(fib(i, 512)))
        .fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
    assert!(hi - lo > 0.2, "the skin is flat: {lo}..{hi}");
    for i in 0..64 {
        let p = fib(i, 64);
        assert!(
            (g(p) - 2.0 * f(p)).abs() < 1e-5,
            "the field is linear in its strengths"
        );
    }
}

//! osc: the PolyBLEP saw and pulse, the Szabo supersaw, the LFO shapes and the noise colours.
mod common;

use common::*;
use vulpine_gpui_music::analysis::fft;
use vulpine_gpui_music::osc::{szabo_detune, szabo_mix, wave_at, Pulse, Saw, Supersaw, Wave};

#[test]
fn polyblep_saw_has_no_dc_and_the_right_period() {
    let mut s = Saw::new(0.0);
    let y: Vec<f32> = (0..48_000).map(|_| s.tick(110.0, RATE_F)).collect();
    let mean = y.iter().map(|v| *v as f64).sum::<f64>() / y.len() as f64;
    assert!(mean.abs() < 2e-3, "dc {mean}");
    assert!(peak_in(&y, 0, y.len()) <= 1.05);
    // the saw only crosses zero downward at its edge: one a cycle
    let edges = y.windows(2).filter(|w| w[0] >= 0.0 && w[1] < 0.0).count();
    assert!(
        (109..=111).contains(&edges),
        "{edges} edges in a second of 110 Hz"
    );
}

fn alias_share(y: &[f32], freq: f32) -> f64 {
    let n = y.len();
    let mut re: Vec<f64> = y.iter().map(|v| *v as f64).collect();
    let mut im = vec![0.0; n];
    // a Hann window so the harmonics stay in their bins
    for (i, v) in re.iter_mut().enumerate() {
        *v *= 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
    }
    fft(&mut re, &mut im);
    let bin_hz = RATE_F as f64 / n as f64;
    let (mut harm, mut alias) = (0.0, 0.0);
    for k in 1..n / 2 {
        let p = re[k] * re[k] + im[k] * im[k];
        let h = k as f64 * bin_hz / freq as f64;
        if (h - h.round()).abs() * freq as f64 <= 4.0 * bin_hz {
            harm += p;
        } else {
            alias += p;
        }
    }
    alias / (harm + alias)
}

#[test]
fn polyblep_saw_aliases_far_less_than_a_naive_saw() {
    let freq = 3_520.0;
    let mut s = Saw::new(0.0);
    let blep: Vec<f32> = (0..16_384).map(|_| s.tick(freq, RATE_F)).collect();
    let mut phase = 0.0f32;
    let naive: Vec<f32> = (0..16_384)
        .map(|_| {
            let v = 2.0 * phase - 1.0;
            phase = (phase + freq / RATE_F).fract();
            v
        })
        .collect();
    let (a, b) = (alias_share(&blep, freq), alias_share(&naive, freq));
    assert!(a < 0.3 * b, "aliased energy: PolyBLEP {a}, naive {b}");
}

#[test]
fn pulse_duty_sets_its_mean() {
    let mut p = Pulse::new(0.0);
    let y: Vec<f32> = (0..48_000).map(|_| p.tick(100.0, 0.25, RATE_F)).collect();
    let mean = y.iter().map(|v| *v as f64).sum::<f64>() / y.len() as f64;
    assert!(
        (mean + 0.5).abs() < 0.01,
        "duty 0.25 has a mean of 2d - 1 = -0.5, got {mean}"
    );
}

#[test]
fn szabo_curves_hold_the_paper_endpoints() {
    assert!((szabo_detune(0.0) - 0.003_011_56).abs() < 1e-7);
    assert!((szabo_detune(1.0) - 1.0).abs() < 2e-3);
    let (c, s) = szabo_mix(0.0);
    assert!((c - 0.997_85).abs() < 1e-5 && (s - 0.044_372).abs() < 1e-6);
    let (c, s) = szabo_mix(1.0);
    assert!((c - (0.997_85 - 0.553_66)).abs() < 1e-5);
    assert!((s - (-0.737_64 + 1.284_1 + 0.044_372)).abs() < 1e-5);
}

#[test]
fn supersaw_is_seeded_and_bounded() {
    let run = |seed| {
        let mut s = Supersaw::new(seed);
        (0..9_600)
            .map(|_| s.tick(220.0, 0.5, 0.5, RATE_F))
            .collect::<Vec<f32>>()
    };
    let (a, b, c) = (run(7), run(7), run(8));
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert!(all_finite(&a));
    let p = peak_in(&a, 0, a.len());
    assert!(p > 0.1 && p < 2.0, "supersaw peak {p}");
}

#[test]
fn lfo_shapes_cover_minus_one_to_one() {
    assert_eq!(wave_at(Wave::Sine, 0.25), 1.0);
    assert_eq!(wave_at(Wave::Saw, 0.0), 1.0);
    assert!((wave_at(Wave::Saw, 0.5)).abs() < 1e-6);
    assert_eq!(wave_at(Wave::Tri, 0.0), -1.0);
    assert_eq!(wave_at(Wave::Tri, 0.5), 1.0);
    assert_eq!(wave_at(Wave::Square, 0.1), 1.0);
    assert_eq!(wave_at(Wave::Square, 0.6), -1.0);
}

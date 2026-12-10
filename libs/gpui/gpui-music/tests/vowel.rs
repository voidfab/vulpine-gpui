//! vowel: the five-band vowel filter's peaks land on the table's formants.
mod common;

use common::*;
use vulpine_gpui_music::analysis::{fft, fnv1a};
use vulpine_gpui_music::osc::Saw;
use vulpine_gpui_music::vowel::{Vowel, VowelFilter};

const N: usize = 65_536;

/// The magnitude response of `f`, from its impulse response (long enough to ring out) through the FFT.
fn response(f: &mut VowelFilter) -> Vec<f64> {
    let mut re: Vec<f64> = impulse(N).iter().map(|v| f.tick(*v) as f64).collect();
    let mut im = vec![0.0; N];
    fft(&mut re, &mut im);
    (0..N / 2).map(|k| re[k].hypot(im[k])).collect()
}

#[test]
fn every_formant_is_a_peak_within_3_percent() {
    let bin = RATE_F as f64 / N as f64;
    for vowel in Vowel::ALL {
        let formants = vowel.formants();
        let h = response(&mut VowelFilter::new(&formants, RATE));
        for (i, hz) in formants.hz.iter().enumerate() {
            let (lo, hi) = (
                (*hz as f64 * 0.97 / bin) as usize,
                (*hz as f64 * 1.03 / bin) as usize,
            );
            let local_peak = (lo.max(1)..=hi).find(|&k| h[k] > h[k - 1] && h[k] >= h[k + 1]);
            assert!(
                local_peak.is_some(),
                "{vowel:?} F{}: no peak within 3% of {hz} Hz",
                i + 1
            );
        }
        // F1 (0 dB in the table) is the loudest
        let top = (1..N / 2).max_by(|a, b| h[*a].total_cmp(&h[*b])).unwrap();
        let f1 = formants.hz[0] as f64;
        assert!(
            ((top as f64 * bin) - f1).abs() < 0.03 * f1,
            "{vowel:?}: the loudest peak at {} Hz",
            top as f64 * bin
        );
        assert!(h[0] < 1e-3, "{vowel:?} passes DC: {}", h[0]);
    }
}

#[test]
fn lerp_runs_from_one_vowel_to_the_other() {
    let (a, u) = (Vowel::A.formants(), Vowel::U.formants());
    assert_eq!(a.lerp(&u, 0.0), a);
    let end = a.lerp(&u, 1.0);
    for i in 0..5 {
        assert!((end.hz[i] - u.hz[i]).abs() < 1e-2);
        assert!((end.db[i] - u.db[i]).abs() < 1e-4);
    }
    let mid = a.lerp(&u, 0.5);
    assert!((mid.hz[0] - (650.0f32 * 350.0).sqrt()).abs() < 1e-2);
}

#[test]
fn a_sweep_from_a_to_u_stays_finite_and_bounded() {
    let (a, u) = (Vowel::A.formants(), Vowel::U.formants());
    let mut f = VowelFilter::new(&a, RATE);
    let mut saw = Saw::new(0.0);
    let n = 2 * RATE as usize;
    let y: Vec<f32> = (0..n)
        .map(|i| {
            if i % 64 == 0 {
                f.set(&a.lerp(&u, i as f32 / n as f32));
            }
            f.tick(0.5 * saw.tick(110.0, RATE_F))
        })
        .collect();
    assert!(all_finite(&y));
    let p = peak_in(&y, 0, n);
    assert!(p > 0.01 && p < 2.0, "peak {p}");
}

/// The o filter's first 4096 impulse samples at 48 kHz (pinned from the first passing run).
const VOWEL_O_IR_GOLDEN: u64 = 0xb769_d089_e4e4_d3f9;

#[test]
// The goldens hash exact f32 bits, and sin, exp, atan and powf come from the platform's libm: they are pinned on
// macOS/aarch64 (the build hosts) and only judged there; other targets run the behaviour tests alone.
#[cfg_attr(
    not(all(target_os = "macos", target_arch = "aarch64")),
    ignore = "golden hashes are pinned to macOS/aarch64 libm"
)]
fn vowel_impulse_is_golden() {
    let mut f = VowelFilter::new(&Vowel::O.formants(), RATE);
    let y: Vec<f32> = impulse(4096).iter().map(|v| f.tick(*v)).collect();
    assert_eq!(fnv1a(&y), VOWEL_O_IR_GOLDEN, "vowel o impulse hash");
}

/// A move from a formant set with a zero centre stays finite (the log-scale lerp holds its ends at 1 Hz or more).
#[test]
fn lerp_from_zero_stays_finite() {
    let mut from = Vowel::A.formants();
    from.hz[0] = 0.0;
    from.bw[1] = 0.0;
    let mid = from.lerp(&Vowel::O.formants(), 0.5);
    assert!(
        mid.hz
            .iter()
            .chain(&mid.bw)
            .all(|v| v.is_finite() && *v >= 1.0),
        "{mid:?}"
    );
}

#[test]
fn vowel_filter_is_deterministic() {
    let mut a = VowelFilter::new(&Vowel::O.formants(), RATE);
    let mut b = VowelFilter::new(&Vowel::O.formants(), RATE);
    let ya: Vec<f32> = impulse(4096).iter().map(|v| a.tick(*v)).collect();
    let yb: Vec<f32> = impulse(4096).iter().map(|v| b.tick(*v)).collect();
    assert_eq!(fnv1a(&ya), fnv1a(&yb));
}

//! The f0 estimate on synthetic reply audio (no recording): a gliding tone, a voiced vowel whose first harmonic is weak
//! (the octave trap), silence and noise.

use crate::f0::estimate;

pub(crate) const RATE: f32 = 24_000.0;

/// A tone gliding `from`..`to` Hz over `seconds` (phase integrated, so the instantaneous pitch is exact).
pub(crate) fn glide(from: f64, to: f64, seconds: f64) -> Vec<f32> {
    let n = (seconds * f64::from(RATE)) as usize;
    let mut phase = 0.0f64;
    (0..n)
        .map(|i| {
            let hz = from + (to - from) * i as f64 / n as f64;
            phase += std::f64::consts::TAU * hz / f64::from(RATE);
            (0.4 * phase.sin()) as f32
        })
        .collect()
}

/// A voiced vowel at `f0`: harmonics under two formants (the second harmonic and third dominate, the fundamental sits
/// well down), a little breath noise.
pub(crate) fn vowel(f0: f64, seconds: f64) -> Vec<f32> {
    let n = (seconds * f64::from(RATE)) as usize;
    let mut seed = 7u32;
    (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(RATE);
            let mut s = 0.0;
            for h in 1..=20 {
                let f = f0 * f64::from(h);
                let gain = (-((f - 700.0) / 400.0).powi(2)).exp()
                    + 0.6 * (-((f - 1200.0) / 500.0).powi(2)).exp();
                let g = if h == 1 { gain.max(0.05) * 0.2 } else { gain };
                s += g * (std::f64::consts::TAU * f * t).sin() / f64::from(h).sqrt();
            }
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f64::from(seed >> 8) / f64::from(1u32 << 24) - 0.5;
            (0.15 * s + 0.004 * noise) as f32
        })
        .collect()
}

fn close(hz: f64, want: f64, tol: f64) -> bool {
    (hz - want).abs() / want <= tol
}

#[test]
fn a_gliding_tone_is_followed_within_four_percent() {
    let clip = glide(100.0, 800.0, 3.0);
    for k in 2..=20 {
        let end = clip.len() * k / 22;
        // the estimate is the pitch around the middle of the ~30 ms it read, ending at the clip's end
        let want = 100.0 + 700.0 * (end as f64 - 0.03 * f64::from(RATE)) / clip.len() as f64;
        let got = estimate(&clip[..end], RATE).expect("a clean tone is voiced");
        assert!(
            close(got, want, 0.04),
            "at sample {end}: {got} Hz, want about {want}"
        );
    }
}

#[test]
fn a_voiced_vowel_reads_its_fundamental_not_a_harmonic() {
    for f0 in [110.0, 140.0, 190.0, 260.0] {
        let got = estimate(&vowel(f0, 0.2), RATE).expect("a vowel is voiced");
        assert!(close(got, f0, 0.02), "vowel at {f0} Hz read {got}");
    }
}

#[test]
fn silence_and_noise_have_no_pitch() {
    assert_eq!(estimate(&vec![0.0; 2048], RATE), None);
    assert_eq!(estimate(&vec![0.0005; 2048], RATE), None);
    let mut seed = 1u32;
    let noise: Vec<f32> = (0..4096)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (f64::from(seed >> 8) / f64::from(1u32 << 24) - 0.5) as f32 * 0.6
        })
        .collect();
    assert_eq!(estimate(&noise, RATE), None);
    assert_eq!(estimate(&[0.3; 10], RATE), None, "too few samples to tell");
}

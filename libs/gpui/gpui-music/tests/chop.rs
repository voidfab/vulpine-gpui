//! chop: best-splice joins and their crossfades, on synthetic tones (no voice audio).
mod common;

use common::*;
use vulpine_gpui_music::analysis::fnv1a;
use vulpine_gpui_music::chop::{best_splice, Chopper, CROSSFADE, SPLICE_WINDOW};
use vulpine_gpui_music::rng::Rng;

/// A voiced stand-in: a tone gliding 180 to 220 Hz with its 2nd and 3rd harmonics under a slow swell, `secs` long.
fn voiced(secs: f32) -> Vec<f32> {
    let n = (secs * RATE_F) as usize;
    let mut phase = 0.0f64;
    (0..n)
        .map(|i| {
            let t = i as f64 / RATE_F as f64;
            let f = 180.0 + 40.0 * t / secs as f64;
            phase += std::f64::consts::TAU * f / RATE_F as f64;
            let tone = phase.sin() + 0.5 * (2.0 * phase).sin() + 0.25 * (3.0 * phase).sin();
            let swell = 0.3 + 0.7 * (std::f64::consts::PI * t / secs as f64).sin().powi(2);
            (0.45 * tone * swell) as f32
        })
        .collect()
}

/// The largest jump between neighbouring samples.
fn max_step(x: &[f32]) -> f32 {
    x.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
}

/// A 16th note at 70 BPM.
const STEP: usize = 10_286;

#[test]
fn constants_are_upstreams() {
    assert_eq!(SPLICE_WINDOW, 512);
    assert_eq!(CROSSFADE, 1024);
}

#[test]
fn best_splice_lands_in_phase_on_a_periodic_tone() {
    let x = sine(200.0, 0.8, 1.0); // a 240-sample period
    let (from, to) = (1_000, 20_017);
    let at = best_splice(&x, from, to, SPLICE_WINDOW);
    assert!((to..to + SPLICE_WINDOW).contains(&at), "{at}");
    assert_eq!((at - from) % 240, 0, "{at} is out of phase with {from}");
    // no candidate fits past the end: the target itself
    assert_eq!(
        best_splice(&x, from, x.len() - 100, SPLICE_WINDOW),
        x.len() - 100
    );
}

#[test]
fn chop_joins_are_no_steeper_than_the_source() {
    let source = voiced(1.5);
    let mut rng = Rng::new(7);
    let steps: Vec<Option<usize>> = (0..16)
        .map(|k| {
            (k % 7 != 6)
                .then(|| (rng.unit() * (source.len() - STEP - SPLICE_WINDOW) as f32) as usize)
        })
        .collect();
    let y = Chopper::default().render(&source, &steps, STEP);
    assert_eq!(y.len(), 16 * STEP);
    assert!(all_finite(&y));
    // the bound: the source's own steepest step, plus what a 1024-sample linear fade can add between two signals
    let bound = max_step(&source) + 0.005;
    let got = max_step(&y);
    assert!(got <= bound, "a join steps {got}, over {bound}");
    // and the chops carry the source: as steep as it somewhere, as loud as it within 6 dB
    assert!(
        got > 0.5 * max_step(&source),
        "the chops lost the source: {got}"
    );
    let (ry, rs) = (rms_in(&y, 0, y.len()), rms_in(&source, 0, source.len()));
    assert!(
        (ry / rs).log10().abs() * 20.0 < 6.0,
        "chops at {ry}, source at {rs}"
    );
    // the same cuts butt-spliced click far past it: the bound is a real test
    let naive: Vec<f32> = steps
        .iter()
        .flat_map(|s| match s {
            Some(at) => source[*at..*at + STEP].to_vec(),
            None => vec![0.0; STEP],
        })
        .collect();
    assert!(max_step(&naive) > 4.0 * bound, "naive {}", max_step(&naive));
}

#[test]
fn chop_that_runs_on_is_the_source() {
    let source = voiced(1.0);
    let steps = [Some(0), Some(STEP), Some(2 * STEP)];
    let y = Chopper::default().render(&source, &steps, STEP);
    // past the fade in and before the fade out every sample is the source's: each join found the head itself
    for i in CROSSFADE..3 * STEP - CROSSFADE {
        assert!(
            (y[i] - source[i]).abs() < 1e-6,
            "sample {i}: {} against {}",
            y[i],
            source[i]
        );
    }
}

#[test]
fn chop_starts_and_ends_in_silence() {
    let source = voiced(1.0);
    let y = Chopper::default().render(&source, &[Some(9_000), None, Some(20_000)], STEP);
    assert_eq!(y[0], 0.0);
    assert_eq!(*y.last().unwrap(), 0.0);
    // the rest is silent once its fade is over
    assert_eq!(peak_in(&y, STEP + CROSSFADE, 2 * STEP), 0.0);
}

/// Five steps of the swelling tone, one a rest (pinned from the first passing run).
const CHOP_GOLDEN: u64 = 0x70d8_2a0c_1b00_a78e;

#[test]
// The goldens hash exact f32 bits, and sin, exp, atan and powf come from the platform's libm: they are pinned on
// macOS/aarch64 (the build hosts) and only judged there; other targets run the behaviour tests alone.
#[cfg_attr(
    not(all(target_os = "macos", target_arch = "aarch64")),
    ignore = "golden hashes are pinned to macOS/aarch64 libm"
)]
fn chop_is_golden() {
    let source = voiced(1.0);
    let steps = [Some(100), Some(30_000), Some(5_000), None, Some(12_345)];
    let y = Chopper::default().render(&source, &steps, STEP);
    assert_eq!(fnv1a(&y), CHOP_GOLDEN, "chop hash");
}

/// Tiny inputs: a zero-length step, an empty source and a splice asked past the end do not panic.
#[test]
fn tiny_inputs_do_not_panic() {
    let source = voiced(0.1);
    assert!(Chopper::default()
        .render(&source, &[Some(0), None], 0)
        .is_empty());
    let y = Chopper::default().render(&[], &[Some(0), Some(10)], 64);
    assert_eq!(y.len(), 128);
    assert!(y.iter().all(|v| *v == 0.0));
    let past = source.len() + 10;
    assert_eq!(best_splice(&source, past, past, SPLICE_WINDOW), past);
    assert_eq!(best_splice(&source, usize::MAX - 4, 0, 16), 0);
    let y = Chopper::default().render(&source, &[Some(usize::MAX - 8), Some(0)], 64);
    assert!(y.iter().all(|v| v.is_finite()));
}

#[test]
fn chop_is_deterministic() {
    let source = voiced(1.0);
    let steps = [Some(100), Some(30_000), Some(5_000), None, Some(12_345)];
    let a = Chopper::default().render(&source, &steps, STEP);
    let b = Chopper::default().render(&source, &steps, STEP);
    assert_eq!(fnv1a(&a), fnv1a(&b));
}

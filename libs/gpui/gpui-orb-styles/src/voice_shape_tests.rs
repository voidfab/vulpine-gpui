//! The voice's shape follows a voice up and comes home to exact rest, folds a tap the way the three voice bands split,
//! gives a plain level upstream's life, and holds every value at 0 under Reduce Motion.

use super::*;

const DT: f64 = 1.0 / 60.0;

fn run(shape: &mut VoiceShape, heard: Option<Heard>, seconds: f64, rests: bool, t0: f64) -> f64 {
    let mut t = t0;
    for _ in 0..(seconds / DT) as usize {
        t += DT;
        shape.step(DT, heard, t, rests, false);
    }
    t
}

fn value(shape: &VoiceShape, key: &str) -> f32 {
    shape.pins().find(|(k, _)| *k == key).unwrap().1
}

#[test]
fn a_voice_brings_every_envelope_up_and_silence_brings_it_home_exactly() {
    let mut shape = VoiceShape::default();
    let t = run(
        &mut shape,
        Some(Heard {
            level: 0.8,
            tap: None,
        }),
        2.0,
        false,
        0.0,
    );
    for key in [
        "voice_lo",
        "voice_mid",
        "voice_hi",
        "voice_soft",
        "voice_soft_lo",
        "voice_soft_mid",
        "voice_s1",
    ] {
        assert!(
            value(&shape, key) > 0.05,
            "{key} rose: {}",
            value(&shape, key)
        );
    }
    assert!(!shape.at_rest(), "a voice keeps it moving");
    // the fast level follows a syllable, the soft one only drifts toward it
    let mut fast = VoiceShape::default();
    fast.step(
        0.1,
        Some(Heard {
            level: 1.0,
            tap: None,
        }),
        0.1,
        false,
        false,
    );
    assert!(
        value(&fast, "voice_lo") > 3.0 * value(&fast, "voice_soft"),
        "fast against soft"
    );
    // the state rests: home in about two seconds, every value exactly 0
    run(&mut shape, None, 2.5, true, t);
    assert!(
        shape.pins().all(|(_, v)| v == 0.0),
        "{:?}",
        shape.pins().collect::<Vec<_>>()
    );
    shape.step(DT, None, t + 3.0, true, false);
    assert!(shape.at_rest());
}

#[test]
fn a_tap_folds_into_the_voice_bands_and_the_paired_spectrum() {
    let mut tap = [0.0f32; BANDS];
    tap[13] = 1.0;
    let (bands, spectrum) = fold_tap(&tap);
    assert_eq!(bands[0], 0.0);
    assert_eq!(bands[1], 0.0);
    assert!((bands[2] - 0.25).abs() < 1e-6, "the highs: {bands:?}");
    assert_eq!(spectrum[6], 0.5);
    assert_eq!(spectrum.iter().filter(|v| **v > 0.0).count(), 1);
    // the folds meet the band edges the module names
    assert!((crate::bands::edge_hz(5) - 300.0).abs() < 40.0);
    assert!((crate::bands::edge_hz(12) - 2000.0).abs() < 400.0);
}

#[test]
fn a_plain_level_moves_like_a_voice_and_silence_reads_nothing() {
    let (b0, s0) = plain_level(0.7, 0.0);
    let (b1, s1) = plain_level(0.7, 0.9);
    assert_eq!(b0[0], 0.7f32);
    assert_ne!(b0[1], b1[1], "the mids drift");
    assert_ne!(s0, s1, "the humps wander");
    assert!(s0.iter().all(|v| (0.0..=1.0).contains(v)));
    assert_eq!(plain_level(0.0, 3.0), ([0.0; 3], [0.0; SPECTRUM_SLOTS]));
}

#[test]
fn reduce_motion_holds_every_value_at_0() {
    let mut shape = VoiceShape::default();
    run(
        &mut shape,
        Some(Heard {
            level: 0.9,
            tap: None,
        }),
        1.0,
        false,
        0.0,
    );
    shape.step(
        DT,
        Some(Heard {
            level: 0.9,
            tap: None,
        }),
        1.1,
        false,
        true,
    );
    assert!(shape.pins().all(|(_, v)| v == 0.0));
    assert!(shape.at_rest());
}

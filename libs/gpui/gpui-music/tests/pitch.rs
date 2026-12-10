//! pitch: the YIN / pYIN tracker on synthetic voices (glottal harmonics through formant resonators, built in
//! tests/common/glottal.rs; no voice audio) whose true f0 is known at every sample.
#[path = "common/glottal.rs"]
mod glottal;

use glottal::{noise, steps, voiced, FORMANTS, RATE};
use vulpine_gpui_music::pitch::{cents, track, PitchParams};

/// Every voiced frame of a gliding vowel is within this many cents of the true f0 at the frame's centre.
const MAX_CENTS: f32 = 20.0;
/// And the median frame within this many.
const MEDIAN_CENTS: f32 = 5.0;

fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

/// The tracker's cents error per frame against `truth`, over frames at least `edge_s` from both ends; and the
/// share of those frames called voiced.
fn errors(x: &[f32], truth: impl Fn(f64) -> f64, secs: f64, edge_s: f64) -> (Vec<f32>, f32) {
    let t = track(x, RATE, &PitchParams::voice(RATE));
    let mut errs = Vec::new();
    let mut inside = 0usize;
    for (i, f) in t.frames.iter().enumerate() {
        let time = t.time_s(i);
        if time < edge_s || time > secs - edge_s {
            continue;
        }
        inside += 1;
        if f.voiced {
            errs.push(cents(f.hz, truth(time) as f32).abs());
        }
    }
    let share = errs.len() as f32 / inside.max(1) as f32;
    (errs, share)
}

#[test]
fn a_gliding_vowel_is_tracked_within_cents() {
    // G3, a glide up a minor third to Bb3, down to F3, up to C4: the notes and glides of a spoken phrase
    let (f0, secs) = steps(&[196.0, 233.08, 174.61, 261.63], 0.3, 0.15);
    let x = voiced(f0.clone(), secs, &FORMANTS, 0.5);
    let (errs, share) = errors(&x, f0, secs, 0.05);
    assert!(share >= 0.98, "voiced share {share}");
    let worst = errs.iter().fold(0.0f32, |m, e| m.max(*e));
    let med = median(errs);
    assert!(worst <= MAX_CENTS, "worst {worst} cents");
    assert!(med <= MEDIAN_CENTS, "median {med} cents");
}

#[test]
fn low_and_high_voices_have_no_octave_errors() {
    for hz in [98.0, 330.0, 520.0] {
        let x = voiced(|_| hz, 0.6, &FORMANTS, 0.5);
        let (errs, share) = errors(&x, |_| hz, 0.6, 0.05);
        assert!(share >= 0.98, "{hz} Hz: voiced share {share}");
        let worst = errs.iter().fold(0.0f32, |m, e| m.max(*e));
        assert!(worst <= MAX_CENTS, "{hz} Hz: worst {worst} cents");
    }
}

#[test]
fn noise_and_silence_are_unvoiced() {
    let params = PitchParams::voice(RATE);
    let n = noise(1.0, 0.1, 7);
    let t = track(&n, RATE, &params);
    let voiced = t.frames.iter().filter(|f| f.voiced).count();
    assert!(
        voiced * 20 <= t.frames.len(),
        "{voiced} of {} noise frames voiced",
        t.frames.len()
    );
    let mean_conf: f32 = t.frames.iter().map(|f| f.confidence).sum::<f32>() / t.frames.len() as f32;
    assert!(mean_conf < 0.2, "noise confidence {mean_conf}");
    let s = track(&vec![0.0; RATE as usize / 2], RATE, &params);
    assert!(!s.frames.is_empty());
    assert!(s.frames.iter().all(|f| !f.voiced && f.hz == 0.0));
}

#[test]
fn voicing_follows_a_gap_and_confidence_is_high_when_voiced() {
    let a = voiced(|_| 200.0, 0.4, &FORMANTS, 0.5);
    let mut x = a.clone();
    x.extend(vec![0.0; (0.2 * RATE as f64) as usize]);
    x.extend(noise(0.2, 0.05, 3));
    x.extend(&a);
    let t = track(&x, RATE, &PitchParams::voice(RATE));
    let at = |s: f64| (s * RATE as f64) as usize / t.hop;
    for i in at(0.05)..at(0.35) {
        assert!(t.frames[i].voiced, "frame {i} in the first vowel");
        assert!(t.frames[i].confidence > 0.6, "frame {i} confidence");
    }
    for i in at(0.45)..at(0.75) {
        assert!(!t.frames[i].voiced, "frame {i} in the gap");
    }
    for i in at(0.85)..at(1.15) {
        assert!(t.frames[i].voiced, "frame {i} in the second vowel");
    }
}

#[test]
fn frames_cover_the_signal_at_the_hop() {
    let p = PitchParams::voice(RATE);
    assert_eq!(p.hop, 120, "5 ms at 24 kHz");
    assert!(
        p.window as f32 >= RATE as f32 / p.fmin,
        "a window holds the longest period"
    );
    let x = voiced(|_| 150.0, 0.5, &FORMANTS, 0.5);
    let t = track(&x, RATE, &p);
    assert_eq!(t.frames.len(), x.len().div_ceil(p.hop));
    assert_eq!(t.hop, p.hop);
}

#[test]
fn tracking_is_deterministic() {
    let x = voiced(|t| 180.0 + 40.0 * t, 0.5, &FORMANTS, 0.5);
    let p = PitchParams::voice(RATE);
    assert_eq!(track(&x, RATE, &p), track(&x, RATE, &p));
}

#[test]
fn a_window_shorter_than_two_shortest_periods_does_not_panic() {
    // 300 to 400 Hz with an 80-sample window: twice the shortest period is 120 samples
    let x = voiced(|_| 350.0, 0.3, &FORMANTS, 0.5);
    let params = PitchParams {
        fmin: 300.0,
        fmax: 400.0,
        hop: 120,
        window: 80,
    };
    let t = track(&x, RATE, &params);
    assert_eq!(t.frames.len(), x.len().div_ceil(120));
    let voiced_frames: Vec<f32> = t.frames.iter().filter(|f| f.voiced).map(|f| f.hz).collect();
    assert!(
        voiced_frames.len() > 20,
        "{} voiced frames",
        voiced_frames.len()
    );
    for hz in voiced_frames {
        assert!((hz - 350.0).abs() < 10.0, "{hz} Hz");
    }
}

#[test]
fn settings_out_of_range_are_made_safe() {
    let x = voiced(|_| 200.0, 0.2, &FORMANTS, 0.5);
    // a floor of 0 Hz, a ceiling under the floor, no hop, no window: none panics or allocates without bound
    for params in [
        PitchParams {
            fmin: 0.0,
            ..PitchParams::voice(RATE)
        },
        PitchParams {
            fmin: 200.0,
            fmax: 100.0,
            ..PitchParams::voice(RATE)
        },
        PitchParams {
            hop: 0,
            window: 0,
            ..PitchParams::voice(RATE)
        },
        PitchParams {
            fmin: f32::NAN,
            fmax: f32::INFINITY,
            ..PitchParams::voice(RATE)
        },
    ] {
        let t = track(&x, RATE, &params);
        assert!(t.hop >= 1);
        assert_eq!(t.frames.len(), x.len().div_ceil(t.hop));
        assert!(t.frames.iter().all(|f| f.hz.is_finite()));
    }
    assert!(track(&x, 0, &PitchParams::voice(RATE)).frames.is_empty());
}

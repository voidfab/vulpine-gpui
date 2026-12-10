//! tune: auto-tune by TD-PSOLA on synthetic voices (tests/common/glottal.rs; no voice audio): after a hard tune
//! every voiced frame sits on its scale note, the formants stay where they were, grain joins do not click and
//! unvoiced noise passes untouched.
#[path = "common/glottal.rs"]
mod glottal;

use glottal::{formant_peaks, max_step, noise, resample_by, rms, steps, voiced, FORMANTS, RATE};
use vulpine_gpui_music::analysis::fnv1a;
use vulpine_gpui_music::pitch::{cents, track, PitchParams};
use vulpine_gpui_music::sws::{quantize_hz, Scale};
use vulpine_gpui_music::tune::{
    harmony, notes_per_syllable, tune, MelodyNote, TuneParams, TuneTarget,
};

/// After a hard tune, every judged voiced frame is within this many cents of its target note.
const ON_NOTE_CENTS: f32 = 15.0;
/// F1..F3 of the tuned voice move by less than this share of the dry voice's.
const FORMANT_SHARE: f32 = 0.07;
/// A resampled control moves each of F1..F3 by more than this share (the shift a formant-blind pitch change makes).
const CONTROL_SHARE: f32 = 0.14;
/// The tuned signal's largest sample step is at most this many times the dry signal's.
const STEP_RATIO: f32 = 1.25;
/// Unvoiced noise keeps its level within this many dB.
const NOISE_DB: f32 = 0.1;

/// Holds 30 to 60 cents off C major's notes (G3 + 61, A3 - 48, B3 - 49, F3 + 40), gliding between.
fn off_key() -> (Vec<f32>, f64) {
    let (f0, secs) = steps(&[203.0, 214.0, 240.0, 178.6], 0.3, 0.12);
    (voiced(f0, secs, &FORMANTS, 0.5), secs)
}

/// The frames of `x`'s own track that are voiced, at least 40 ms from a voicing edge and whose analysis span holds
/// one target note only; with their tracked Hz and the target.
fn judged_frames(out: &[f32], targets: &[f32]) -> Vec<(usize, f32, f32)> {
    let p = PitchParams::voice(RATE);
    let t = track(out, RATE, &p);
    let edge = (0.04 * RATE as f64) as usize / p.hop;
    let span = (p.window * 2).div_ceil(p.hop) / 2 + 1;
    let mut judged = Vec::new();
    for i in 0..t.frames.len().min(targets.len()) {
        let lo = i.saturating_sub(edge.max(span));
        let hi = (i + edge.max(span))
            .min(t.frames.len() - 1)
            .min(targets.len() - 1);
        let steady = (lo..=hi).all(|k| t.frames[k].voiced && targets[k] > 0.0);
        let one_note = (i.saturating_sub(span)..=(i + span).min(targets.len() - 1))
            .all(|k| targets[k] == targets[i]);
        if steady && one_note {
            judged.push((i, t.frames[i].hz, targets[i]));
        }
    }
    judged
}

#[test]
fn a_hard_tune_puts_every_voiced_frame_on_its_note() {
    let (x, _) = off_key();
    let tuned = tune(&x, RATE, &TuneParams::hard(Scale::Diatonic));
    assert_eq!(tuned.audio.len(), x.len());
    let notes = Scale::Diatonic.notes_hz();
    // the targets are C major notes: the nearest to the input, or the note still held while the voice is less
    // than 60 % of the way to the next (a whole tone at most, so within 121 cents)
    for (i, f) in tuned.track.frames.iter().enumerate() {
        if f.voiced {
            let target = tuned.target_hz[i];
            assert!(notes.contains(&target), "frame {i} target {target}");
            let held = cents(f.hz, target).abs();
            assert!(
                target == quantize_hz(f.hz, &notes) || held <= 121.0,
                "frame {i}: {} Hz held on {target}, {held} cents away",
                f.hz
            );
        }
    }
    let judged = judged_frames(&tuned.audio, &tuned.target_hz);
    assert!(judged.len() > 100, "only {} frames judged", judged.len());
    for (i, hz, target) in judged {
        let off = cents(hz, target).abs();
        assert!(
            off <= ON_NOTE_CENTS,
            "frame {i}: {hz} Hz is {off} cents off {target}"
        );
    }
}

#[test]
fn a_gentle_retune_glides_onto_the_note() {
    // one hold 50 cents above A3: the plan starts on the voice and reaches the note
    let x = voiced(|_| 226.45, 0.8, &FORMANTS, 0.5);
    let params = TuneParams {
        retune_ms: 120.0,
        ..TuneParams::hard(Scale::Diatonic)
    };
    let tuned = tune(&x, RATE, &params);
    let first = tuned.track.frames.iter().position(|f| f.voiced).unwrap();
    let hop_s = tuned.track.hop as f32 / RATE as f32;
    let at = |s: f32| first + (s / hop_s) as usize;
    let early = cents(tuned.output_hz[at(0.02)], 220.0);
    assert!(early > 25.0, "20 ms in, still {early} cents above the note");
    let late = cents(tuned.output_hz[at(0.6)], 220.0).abs();
    assert!(late < 2.0, "600 ms in, {late} cents off the note");
    // and the audio follows the plan at the end of the hold
    let judged = judged_frames(&tuned.audio, &vec![220.0; tuned.output_hz.len()]);
    let tail: Vec<_> = judged.iter().filter(|(i, _, _)| *i >= at(0.5)).collect();
    assert!(!tail.is_empty());
    for (i, hz, _) in tail {
        assert!(
            cents(*hz, 220.0).abs() <= ON_NOTE_CENTS,
            "frame {i}: {hz} Hz"
        );
    }
}

#[test]
fn the_formants_stay_where_they_were() {
    // a low voice (dense harmonics, so the LPC envelope is the vocal tract's) sung up three semitones
    let x = voiced(|_| 120.0, 1.0, &FORMANTS, 0.5);
    let up = 120.0 * 2f32.powf(3.0 / 12.0);
    let params = TuneParams {
        target: TuneTarget::Melody(vec![MelodyNote {
            start_s: 0.0,
            secs: 1.0,
            hz: up,
        }]),
        ..TuneParams::hard(Scale::Chromatic)
    };
    let tuned = tune(&x, RATE, &params);
    let (from, to) = (RATE as usize / 5, RATE as usize * 4 / 5);
    let dry = formant_peaks(&x, from, to);
    let wet = formant_peaks(&tuned.audio, from, to);
    assert_eq!(dry.len(), 3, "dry peaks {dry:?}");
    assert_eq!(wet.len(), 3, "tuned peaks {wet:?}");
    for (d, w) in dry.iter().zip(&wet) {
        assert!(
            (w / d - 1.0).abs() < FORMANT_SHARE,
            "formant {d} Hz moved to {w} Hz"
        );
    }
    // the control: resampling to the same pitch drags every formant with it
    let control = resample_by(&x, (up / 120.0) as f64);
    let moved = formant_peaks(&control, from * 4 / 5, to * 4 / 5);
    for (d, c) in dry.iter().zip(&moved) {
        assert!(
            c / d - 1.0 > CONTROL_SHARE,
            "control formant {d} Hz only moved to {c} Hz"
        );
    }
    // and the pitch went where the melody said
    let judged = judged_frames(&tuned.audio, &vec![up; tuned.output_hz.len()]);
    assert!(judged.len() > 100);
    for (i, hz, _) in judged {
        assert!(cents(hz, up).abs() <= ON_NOTE_CENTS, "frame {i}: {hz} Hz");
    }
}

#[test]
fn grain_joins_do_not_click() {
    let (x, _) = off_key();
    for params in [
        TuneParams::hard(Scale::Diatonic),
        TuneParams::hard(Scale::Pentatonic),
    ] {
        let tuned = tune(&x, RATE, &params);
        let (dry, wet) = (max_step(&x), max_step(&tuned.audio));
        assert!(
            wet <= STEP_RATIO * dry,
            "largest step {wet} against the dry {dry}"
        );
        assert!(tuned.audio.iter().all(|v| v.is_finite()));
    }
}

#[test]
fn unvoiced_noise_passes_untouched() {
    let a = voiced(|_| 214.0, 0.4, &FORMANTS, 0.5);
    let n = noise(0.4, 0.05, 11);
    let mut x = a.clone();
    x.extend(&n);
    x.extend(&a);
    let tuned = tune(&x, RATE, &TuneParams::hard(Scale::Diatonic));
    // the middle of the noise, 50 ms clear of each join
    let from = a.len() + RATE as usize / 20;
    let to = a.len() + n.len() - RATE as usize / 20;
    let (dry, wet) = (rms(&x[from..to]), rms(&tuned.audio[from..to]));
    let db = 20.0 * (wet / dry).log10();
    assert!(db.abs() <= NOISE_DB, "noise level moved {db} dB");
    let same = (from..to).filter(|i| x[*i] == tuned.audio[*i]).count();
    assert!(
        same * 10 >= (to - from) * 9,
        "only {same} of {} noise samples untouched",
        to - from
    );
    // and the vowels around it were tuned (A3 - 48 cents pulled to A3)
    let mid = a.len() / 2 / tuned.track.hop;
    assert!((tuned.output_hz[mid] - 220.0).abs() < 0.5);
}

#[test]
fn a_voice_already_on_its_note_comes_back_unchanged() {
    let x = voiced(|_| 220.0, 0.6, &FORMANTS, 0.5);
    let tuned = tune(&x, RATE, &TuneParams::hard(Scale::Chromatic));
    let (from, to) = (RATE as usize / 10, RATE as usize / 2);
    let err: Vec<f32> = (from..to).map(|i| tuned.audio[i] - x[i]).collect();
    let snr = 20.0 * (rms(&x[from..to]) / rms(&err)).log10();
    assert!(snr >= 25.0, "transparent tune SNR {snr} dB");
}

#[test]
fn a_melody_line_is_sung_syllable_by_syllable() {
    // three "syllables" with gaps; each gets the next note of an A minor hook
    let syl = voiced(|t| 190.0 + 30.0 * t, 0.3, &FORMANTS, 0.5);
    let gap = vec![0.0; RATE as usize / 10];
    let mut x = Vec::new();
    for _ in 0..3 {
        x.extend(&syl);
        x.extend(&gap);
    }
    let hook = [220.0, 261.63, 246.94];
    let t = track(&x, RATE, &PitchParams::voice(RATE));
    let notes = notes_per_syllable(&t, &hook, 0.08);
    assert_eq!(notes.len(), 3, "{notes:?}");
    for (k, n) in notes.iter().enumerate() {
        assert_eq!(n.hz, hook[k]);
        let start = k as f32 * 0.4;
        assert!(
            (n.start_s - start).abs() < 0.03,
            "note {k} starts at {}",
            n.start_s
        );
    }
    let params = TuneParams {
        target: TuneTarget::Melody(notes),
        ..TuneParams::hard(Scale::Diatonic)
    };
    let tuned = tune(&x, RATE, &params);
    let judged = judged_frames(&tuned.audio, &tuned.target_hz);
    assert!(judged.len() > 60);
    for (i, hz, target) in judged {
        assert!(hook.contains(&target), "frame {i} target {target}");
        assert!(
            cents(hz, target).abs() <= ON_NOTE_CENTS,
            "frame {i}: {hz} Hz against {target}"
        );
    }
}

#[test]
fn a_harmony_sits_a_third_above_with_the_formants_kept() {
    // A3 - 30 cents, so the tuned note is A3 and two C major steps up is C4
    let x = voiced(|_| 216.0, 0.8, &FORMANTS, 0.5);
    let h = harmony(
        &x,
        RATE,
        &TuneParams::hard(Scale::Diatonic),
        Scale::Diatonic,
        2,
    );
    let c4 = 261.6256;
    let judged = judged_frames(&h.audio, &vec![c4; h.output_hz.len()]);
    assert!(judged.len() > 80);
    for (i, hz, _) in judged {
        assert!(cents(hz, c4).abs() <= ON_NOTE_CENTS, "frame {i}: {hz} Hz");
    }
}

#[test]
fn humanize_and_vibrato_are_seeded() {
    let (x, _) = off_key();
    let p = |seed| TuneParams {
        humanize_cents: 15.0,
        vibrato_hz: 5.5,
        vibrato_cents: 30.0,
        seed,
        ..TuneParams::hard(Scale::Diatonic)
    };
    let a = tune(&x, RATE, &p(1));
    let b = tune(&x, RATE, &p(1));
    let c = tune(&x, RATE, &p(2));
    assert_eq!(fnv1a(&a.audio), fnv1a(&b.audio));
    assert_ne!(fnv1a(&a.audio), fnv1a(&c.audio));
    // the vibrato swings the plan around the note by its depth, no further than depth + humanize
    let swing: Vec<f32> = a
        .output_hz
        .iter()
        .zip(&a.target_hz)
        .filter(|(_, t)| **t > 0.0)
        .map(|(o, t)| cents(*o, *t))
        .collect();
    let (lo, hi) = swing
        .iter()
        .fold((0.0f32, 0.0f32), |(l, h), v| (l.min(*v), h.max(*v)));
    assert!(hi > 20.0 && lo < -20.0, "vibrato swing {lo}..{hi}");
    assert!(
        hi <= 45.0 + 0.5 && lo >= -45.5,
        "swing past depth + humanize: {lo}..{hi}"
    );
}

/// The hard tune of the off-key glide, pinned from a passing run and re-pinned when the engine's output is meant to
/// change: 0x4fbb_4da1_fe62_2cf8 was the first tune; 0x4058_6876_82e7_a6eb came with the run edges (a run hands back to
/// the dry signal under its last grains, unvoiced sound is never placed); this one with the pitch marks set by cycle
/// match in place of the largest sample. Taking a grain only where its last sample is certain to have been pushed
/// leaves it as it is.
const TUNE_GOLDEN: u64 = 0xd346_4397_be9a_5177;

#[test]
// The goldens hash exact f32 bits, and sin, exp and powf come from the platform's libm: pinned on macOS/aarch64 (the
// build hosts) and only judged there; other targets run the behaviour tests alone.
#[cfg_attr(
    not(all(target_os = "macos", target_arch = "aarch64")),
    ignore = "golden hashes are pinned to macOS/aarch64 libm"
)]
fn tune_is_golden() {
    let (x, _) = off_key();
    let y = tune(&x, RATE, &TuneParams::hard(Scale::Diatonic)).audio;
    assert_eq!(fnv1a(&y), TUNE_GOLDEN, "tune hash {:#x}", fnv1a(&y));
}

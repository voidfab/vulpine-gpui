//! stream: the tune on a stream. Its fixed delay is 30 ms or less, every pushed sample comes back out, the output does
//! not depend on how the input is cut into pushes, and against the whole-signal tune it lands on the same notes at the
//! same level: for a high voice and for low ones down to just over the stream's 90 Hz floor, whose grains are the
//! longest the machine reads (under about 170 Hz a grain's tail must not be read before it is pushed, as
//! zeros). Synthetic voices only (tests/common/glottal.rs).
#[path = "common/glottal.rs"]
mod glottal;

use glottal::{noise, rms, steps, voiced, FORMANTS, RATE};
use vulpine_gpui_music::pitch::{cents, track, PitchParams};
use vulpine_gpui_music::stream::TuneStream;
use vulpine_gpui_music::sws::Scale;
use vulpine_gpui_music::tune::{tune, Polish, TuneParams};

/// The stream's delay at every rate a TTS model speaks at.
const LATENCY_MS: f32 = 30.0;
/// Stream against whole-signal: a judged frame's pitch is within this many cents of its note on both.
const ON_NOTE_CENTS: f32 = 15.0;
/// Stream against whole-signal: the 20 ms level, 60 ms clear of a voicing edge, agrees within this many dB.
const LEVEL_DB: f32 = 1.0;
/// A stream asked for no change returns its input at least this far above its own error.
const UNITY_SNR_DB: f32 = 40.0;

/// Four held pitches each, none on a note: a high voice, then three low ones (a period of 253, 185 and 160
/// samples on the first hold).
const VOICES: [[f64; 4]; 4] = [
    [203.0, 214.0, 240.0, 178.6],
    [95.0, 101.0, 113.0, 97.5],
    [130.0, 137.0, 154.0, 122.0],
    [150.0, 158.0, 177.0, 141.0],
];

fn off_key_at(holds: &[f64; 4]) -> Vec<f32> {
    let (f0, secs) = steps(holds, 0.3, 0.12);
    voiced(f0, secs, &FORMANTS, 0.5)
}

fn off_key() -> Vec<f32> {
    off_key_at(&VOICES[0])
}

/// A creaky 130 Hz voice: every other cycle 1.4 times as long, under light noise. Its cycles change length faster
/// than a mark's search window allows for, so a mark can land past the window it was looked for in (such a mark's
/// grain must not be read before it is pushed).
fn creaky() -> Vec<f32> {
    let base = 130.0f64;
    let f0 = move |t: f64| {
        if ((t * base) as u64).is_multiple_of(2) {
            base
        } else {
            base / 1.4
        }
    };
    let mut x = voiced(f0, 1.2, &FORMANTS, 0.5);
    for (a, b) in x.iter_mut().zip(noise(1.2, 0.01, 3)) {
        *a += b;
    }
    x
}

/// A 120 Hz voice whose every cycle is up to a tenth longer or shorter than the last, by a hash of its number,
/// under light noise.
fn jittery() -> Vec<f32> {
    let base = 120.0f64;
    let f0 = move |t: f64| {
        let mut z = ((t * base) as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z ^= z >> 31;
        base * (1.0 + 0.1 * ((z >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0))
    };
    let mut x = voiced(f0, 1.2, &FORMANTS, 0.5);
    for (a, b) in x.iter_mut().zip(noise(1.2, 0.01, 5)) {
        *a += b;
    }
    x
}

/// x through a stream in pushes of chunk samples, pulling all that is ready after each; (output, the largest
/// count of samples pushed and not yet pulled).
fn run(x: &[f32], params: &TuneParams, chunk: usize) -> (Vec<f32>, usize) {
    let mut s = TuneStream::new(RATE, params);
    let mut out = vec![0.0f32; x.len()];
    let (mut fed, mut got, mut behind) = (0usize, 0usize, 0usize);
    while fed < x.len() {
        let n = chunk.min(x.len() - fed);
        let took = s.push(&x[fed..fed + n]);
        fed += took;
        got += s.pull(&mut out[got..]);
        behind = behind.max(fed - got);
    }
    s.finish();
    got += s.pull(&mut out[got..]);
    assert_eq!(got, x.len(), "every pushed sample comes back");
    (out, behind)
}

#[test]
fn the_delay_is_30_ms_or_less_at_every_rate() {
    for rate in [16_000u32, 22_050, 24_000, 44_100, 48_000] {
        let s = TuneStream::new(rate, &TuneParams::speech(Polish::clean()));
        assert!(
            s.latency_ms() <= LATENCY_MS,
            "{} ms at {rate} Hz",
            s.latency_ms()
        );
        assert!(s.latency_ms() > 15.0, "{} ms at {rate} Hz", s.latency_ms());
    }
}

#[test]
fn output_is_never_further_behind_than_the_delay() {
    let params = TuneParams::hard(Scale::Diatonic);
    let latency = TuneStream::new(RATE, &params).latency();
    for (voice, x) in [
        ("off-key", off_key()),
        ("low", off_key_at(&VOICES[1])),
        ("creaky", creaky()),
        ("jittery", jittery()),
    ] {
        for chunk in [1usize, 120, 480] {
            let (_, behind) = run(&x, &params, chunk);
            assert!(
                behind <= latency,
                "{voice} voice, pushes of {chunk}: {behind} samples behind, the delay is {latency}"
            );
        }
    }
}

/// Run this one with debug assertions on as well (the dev profile): the machine asserts there that no grain is
/// placed before its last sample is pushed.
#[test]
fn a_rough_voice_does_not_depend_on_the_push_size_either() {
    let mut report = Vec::new();
    for (voice, x) in [("creaky", creaky()), ("jittery", jittery())] {
        for (name, params) in [
            ("chromatic", TuneParams::hard(Scale::Chromatic)),
            ("gentle", TuneParams::gentle(Scale::Diatonic)),
        ] {
            let (whole, _) = run(&x, &params, 4000);
            for chunk in [1usize, 2, 5, 77] {
                let (cut, _) = run(&x, &params, chunk);
                let differ = whole.iter().zip(&cut).filter(|(a, b)| a != b).count();
                if differ > 0 {
                    report.push(format!(
                        "{voice} voice, {name}, pushes of {chunk}: {differ} samples differ"
                    ));
                }
            }
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

#[test]
fn the_output_does_not_depend_on_the_push_size() {
    let mut report = Vec::new();
    for holds in &VOICES {
        let x = off_key_at(holds);
        for (name, params) in [
            ("hard", TuneParams::hard(Scale::Diatonic)),
            ("chromatic", TuneParams::hard(Scale::Chromatic)),
            ("gentle", TuneParams::gentle(Scale::Diatonic)),
            ("lively", TuneParams::speech(Polish::lively())),
        ] {
            let (whole, _) = run(&x, &params, 4000);
            for chunk in [1usize, 77, 256, 480] {
                let (cut, _) = run(&x, &params, chunk);
                let differ = whole.iter().zip(&cut).filter(|(a, b)| a != b).count();
                if differ > 0 {
                    report.push(format!(
                        "{} Hz {name}, pushes of {chunk}: {differ} samples differ",
                        holds[0]
                    ));
                }
            }
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}

/// (frame, Hz) of out's frames that are voiced and 60 ms from a voicing edge.
fn steady(out: &[f32]) -> Vec<(usize, f32)> {
    let p = PitchParams::voice(RATE);
    let t = track(out, RATE, &p);
    let edge = (0.06 * RATE as f64) as usize / p.hop;
    (edge..t.frames.len().saturating_sub(edge))
        .filter(|i| (i - edge..=i + edge).all(|k| t.frames[k].voiced))
        .map(|i| (i, t.frames[i].hz))
        .collect()
}

#[test]
fn the_stream_matches_the_whole_signal_tune() {
    for holds in &VOICES {
        stream_matches(holds);
    }
}

fn stream_matches(holds: &[f64; 4]) {
    let x = off_key_at(holds);
    let voice = holds[0];
    let params = TuneParams::hard(Scale::Diatonic);
    let offline = tune(&x, RATE, &params);
    let (streamed, _) = run(&x, &params, 480);
    // the same notes: where the whole-signal tune holds one note for 100 ms around a frame, both sit on it
    let hop = offline.track.hop;
    let span = (0.05 * RATE as f64) as usize / hop;
    let mut judged = 0;
    for (i, hz) in steady(&streamed) {
        let lo = i.saturating_sub(span);
        let hi = (i + span).min(offline.target_hz.len() - 1);
        let note = offline.target_hz[i];
        if note <= 0.0 || (lo..=hi).any(|k| offline.target_hz[k] != note) {
            continue;
        }
        judged += 1;
        assert!(
            cents(hz, note).abs() <= ON_NOTE_CENTS,
            "{voice} Hz voice, frame {i}: the stream is at {hz} Hz, the note is {note}"
        );
    }
    assert!(
        judged > 100,
        "{voice} Hz voice: only {judged} frames judged"
    );
    // the same level
    let win = RATE as usize / 50;
    for (i, _) in steady(&streamed).iter().step_by(4) {
        let c = i * hop;
        if c < win || c + win > x.len() {
            continue;
        }
        let (a, b) = (
            rms(&offline.audio[c - win / 2..c + win / 2]),
            rms(&streamed[c - win / 2..c + win / 2]),
        );
        let db = 20.0 * (b / a).log10();
        assert!(
            db.abs() <= LEVEL_DB,
            "{voice} Hz voice, frame {i}: the stream's level is {db} dB off"
        );
    }
}

#[test]
fn a_stream_asked_for_no_change_returns_its_input() {
    let x = voiced(
        |t| {
            200.0
                * (1.0
                    + 0.02
                        * (std::f64::consts::TAU * 61.0 * t).sin()
                        * (std::f64::consts::TAU * 17.3 * t).cos())
        },
        0.8,
        &FORMANTS,
        0.5,
    );
    let unity = TuneParams {
        retune_ms: 1e12,
        ..TuneParams::hard(Scale::Diatonic)
    };
    let (out, _) = run(&x, &unity, 256);
    let err: Vec<f32> = x.iter().zip(&out).map(|(a, b)| a - b).collect();
    let snr = 20.0 * (rms(&x) / rms(&err).max(1e-12)).log10();
    assert!(snr >= UNITY_SNR_DB, "no-change stream SNR {snr} dB");
}

//! tune at the edges of voiced runs: the level around every run edge stays the dry line's, a decaying vowel tail keeps
//! its decay, a voice hovering between two notes is not flipped from one to the other frame by frame, and a tune that
//! asks for no change returns a jittery voice as it was. Synthetic voices only (tests/common/glottal.rs).
#[path = "common/glottal.rs"]
mod glottal;

use glottal::{noise, voiced, FORMANTS, RATE};
use vulpine_gpui_music::sws::Scale;
use vulpine_gpui_music::tune::{tune, TuneParams};

/// The envelope near a run edge stays within this many dB of the dry line's.
const EDGE_DB: f32 = 3.0;
/// A voice hovering on a note boundary changes note at most this often per second.
const FLIPS_PER_S: f32 = 2.5;
/// A tune that asks for no change returns the voice at least this far above its own error.
const UNITY_SNR_DB: f32 = 40.0;

/// The RMS of the 10 ms centred on sample c (two periods of the voices here, so the level is not read off one pulse).
fn env(x: &[f32], c: usize) -> f32 {
    let half = RATE as usize / 200;
    glottal::rms(&x[c.saturating_sub(half)..(c + half).min(x.len())])
}

/// PSOLA places whole periods: a moved sound lands up to half a period early or late (an epoch takes the grain of
/// the nearer mark). So the 10 ms after a voice's hard stop and the 10 ms up to its hard start are judged against
/// the voice's own level there, not the quiet beside it.
const RING_S: f32 = 0.010;

/// The largest envelope loss or gain in dB of out against dry, every 2 ms from a to b, where dry is above floor.
fn worst_db(dry: &[f32], out: &[f32], a: usize, b: usize, floor: f32) -> (f32, f32) {
    let step = RATE as usize / 500;
    let (mut lo, mut hi) = (0.0f32, 0.0f32);
    let mut c = a;
    while c < b.min(dry.len()) {
        let d = env(dry, c);
        if d > floor {
            let db = 20.0 * (env(out, c).max(1e-9) / d).log10();
            lo = lo.min(db);
            hi = hi.max(db);
        }
        c += step;
    }
    (lo, hi)
}

/// Ok when out's level stays within EDGE_DB of dry's for windows centred from a to b.
fn level(dry: &[f32], out: &[f32], a: usize, b: usize, what: &str) -> Result<(), String> {
    let (lo, hi) = worst_db(dry, out, a, b, 0.01);
    if lo >= -EDGE_DB && hi <= EDGE_DB {
        Ok(())
    } else {
        Err(format!(
            "{what}: from sample {a} to {b} the level moved {lo}..{hi} dB"
        ))
    }
}

/// Ok when out's level for windows centred from a to b is at most EDGE_DB over voice.
fn under(out: &[f32], a: usize, b: usize, voice: f32, what: &str) -> Result<(), String> {
    let mut c = a;
    while c < b {
        let over = 20.0 * (env(out, c).max(1e-9) / voice).log10();
        if over > EDGE_DB {
            return Err(format!(
                "{what}: at sample {c} the level is {over} dB over the voice's"
            ));
        }
        c += RATE as usize / 500;
    }
    Ok(())
}

/// The level within 20 ms of a voice's hard stop and of its hard start. Where the window is mostly voice, and from
/// RING_S into the quiet, it stays within EDGE_DB of the dry line's. In between (the quiet side of the edge,
/// where a window holds a sliver of voice that half a period decides) it is held to the voice's own level.
fn held(x: &[f32], out: &[f32], [stop, start]: [usize; 2], what: &str) -> Result<(), String> {
    let near = RATE as usize / 50;
    let ring = (RING_S * RATE as f32) as usize;
    let sliver = RATE as usize / 500;
    level(x, out, stop - near, stop - sliver + 1, what)?;
    under(
        out,
        stop - sliver + 1,
        stop + ring,
        env(x, stop - ring),
        what,
    )?;
    level(x, out, stop + ring, stop + near, what)?;
    level(x, out, start - near, start - ring + 1, what)?;
    under(
        out,
        start - ring + 1,
        start + sliver,
        env(x, start + ring),
        what,
    )?;
    level(x, out, start + sliver, start + near, what)
}

/// A3 - 40 cents, 60 ms of noise, the same again; and where the first vowel stops and the second starts.
fn two_vowels() -> (Vec<f32>, [usize; 2]) {
    let a = voiced(|_| 214.97, 0.4, &FORMANTS, 0.5);
    let gap = noise(0.06, 0.02, 7);
    let mut x = a.clone();
    x.extend(&gap);
    x.extend(&a);
    (x, [a.len(), a.len() + gap.len()])
}

/// Two semitones under the vowels of two_vowels.
const DOWN_HZ: f32 = 191.516_5;

#[test]
fn the_level_holds_at_every_run_edge() {
    // the hard tune moves each vowel 40 cents up
    let (x, edges) = two_vowels();
    let tuned = tune(&x, RATE, &TuneParams::hard(Scale::Diatonic));
    held(&x, &tuned.audio, edges, "hard tune").unwrap();
    // and down two semitones by a melody, where the grains sit furthest apart
    let down = TuneParams {
        target: vulpine_gpui_music::tune::TuneTarget::Melody(vec![
            vulpine_gpui_music::tune::MelodyNote {
                start_s: 0.0,
                secs: 2.0,
                hz: DOWN_HZ,
            },
        ]),
        ..TuneParams::hard(Scale::Chromatic)
    };
    let tuned = tune(&x, RATE, &down);
    held(&x, &tuned.audio, edges, "two semitones down").unwrap();
}

#[test]
fn a_decaying_tail_keeps_its_decay() {
    // a vowel that dies away over its last 200 ms (to -40 dB), then silence
    let mut x = voiced(|_| 214.97, 0.6, &FORMANTS, 0.5);
    let n = x.len();
    let fall = RATE as usize / 5;
    for k in 0..fall {
        x[n - fall + k] *= 10f32.powf(-2.0 * k as f32 / fall as f32);
    }
    x.extend(vec![0.0; RATE as usize / 5]);
    let tuned = tune(&x, RATE, &TuneParams::hard(Scale::Diatonic));
    let (lo, hi) = worst_db(&x, &tuned.audio, n - fall, n, 0.004);
    assert!(
        lo >= -EDGE_DB && hi <= EDGE_DB,
        "the decaying tail's level moved {lo}..{hi} dB"
    );
}

#[test]
fn a_voice_between_two_notes_is_not_flipped_frame_by_frame() {
    // hovering 12 cents either side of the G3 / A3 boundary, seven times a second
    let boundary = (196.0f64 * 220.0).sqrt();
    let x = voiced(
        |t| boundary * 2f64.powf(12.0 / 1200.0 * (std::f64::consts::TAU * 7.0 * t).sin()),
        1.0,
        &FORMANTS,
        0.5,
    );
    let tuned = tune(&x, RATE, &TuneParams::hard(Scale::Diatonic));
    let voiced: Vec<f32> = tuned
        .target_hz
        .iter()
        .copied()
        .filter(|t| *t > 0.0)
        .collect();
    let flips = voiced.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(
        flips as f32 <= FLIPS_PER_S,
        "the target changed note {flips} times in a second"
    );
}

#[test]
fn a_jittery_voice_asked_for_no_change_comes_back_as_it_was() {
    // 2 % of period wobble at rates no pitch frame follows: a real voice's jitter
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
    let tuned = tune(&x, RATE, &unity);
    let err: Vec<f32> = x.iter().zip(&tuned.audio).map(|(a, b)| a - b).collect();
    let snr = 20.0 * (glottal::rms(&x) / glottal::rms(&err).max(1e-12)).log10();
    assert!(snr >= UNITY_SNR_DB, "no-change tune SNR {snr} dB");
}

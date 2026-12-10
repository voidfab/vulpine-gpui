//! A moved voice keeps its cycles even. TD-PSOLA is only as even as its pitch marks: a mark set a few samples off its
//! neighbour's place in the cycle puts that error into the spacing of the output's cycles, which is heard as a rough,
//! broken voice. A breathy synthetic voice (tests/common/glottal.rs plus noise, so the largest sample of a cycle is not
//! always the same one) is moved a constant interval and its cycle lengths are read by best match.
#[path = "common/glottal.rs"]
mod glottal;

use glottal::{noise, voiced, FORMANTS, RATE};
use vulpine_gpui_music::stream::TuneStream;
use vulpine_gpui_music::sws::Scale;
use vulpine_gpui_music::tune::{tune_by, TuneParams};

/// A moved voice's cycle-to-cycle spacing change is at most this many times the dry voice's, plus FLOOR_PCT.
const TIMES_DRY: f64 = 1.5;
const FLOOR_PCT: f64 = 0.15;

fn match_at(x: &[f32], a: usize, len: usize, lag: usize) -> f64 {
    let (mut ab, mut aa, mut bb) = (0.0f64, 1e-12f64, 1e-12f64);
    for i in 0..len {
        let (p, q) = (x[a + i] as f64, x[a + lag + i] as f64);
        ab += p * q;
        aa += p * p;
        bb += q * q;
    }
    ab / (aa * bb).sqrt()
}

/// The mean change of the cycle length between neighbours, in percent of the cycle, from a to b: each cycle's
/// length is the lag within a fifth of period at which it best matches the next (to a fraction of a sample).
fn uneven_pct(x: &[f32], period: f64, a: usize, b: usize) -> f64 {
    let len = period.round() as usize;
    let (lo, hi) = ((0.8 * period) as usize, (1.2 * period).ceil() as usize);
    let mut lags = Vec::new();
    let mut p = a;
    while p + hi + len + 1 < b {
        let mut best = lo;
        let mut top = f64::MIN;
        for lag in lo..=hi {
            let c = match_at(x, p, len, lag);
            if c > top {
                top = c;
                best = lag;
            }
        }
        let mut lag = best as f64;
        if best > lo && best < hi {
            let (l, r) = (match_at(x, p, len, best - 1), match_at(x, p, len, best + 1));
            let den = l - 2.0 * top + r;
            if den.abs() > 1e-12 {
                lag += (0.5 * (l - r) / den).clamp(-0.5, 0.5);
            }
        }
        lags.push(lag);
        p += best;
    }
    let d: Vec<f64> = lags
        .windows(3)
        .map(|w| (w[1] - 0.5 * (w[0] + w[2])).abs() / w[1])
        .collect();
    100.0 * d.iter().sum::<f64>() / d.len().max(1) as f64
}

/// A breathy voice at hz: the glottal voice plus noise 15 dB under it.
fn breathy(hz: f64, seed: u64) -> Vec<f32> {
    let mut x = voiced(|_| hz, 1.2, &FORMANTS, 0.5);
    let level = glottal::rms(&x) * 10f32.powf(-15.0 / 20.0);
    for (v, n) in x.iter_mut().zip(noise(1.2, level, seed)) {
        *v += n;
    }
    x
}

fn check(hz: f64, semitones: f64, exact: bool, seed: u64) {
    let x = breathy(hz, seed);
    let ratio = 2f64.powf(semitones / 12.0);
    let y = tune_by(&x, RATE, exact, |_, f| f.hz * ratio as f32).audio;
    let (a, b) = (RATE as usize / 5, RATE as usize);
    let dry = uneven_pct(&x, RATE as f64 / hz, a, b);
    let moved = uneven_pct(&y, RATE as f64 / (hz * ratio), a, b);
    assert!(
        moved <= TIMES_DRY * dry + FLOOR_PCT,
        "{hz} Hz moved {semitones} semitones (exact: {exact}): cycles uneven by {moved:.2} %, the dry voice's by {dry:.2} %"
    );
}

#[test]
fn a_voice_moved_a_few_cents_keeps_its_cycles_even() {
    check(150.0, 0.06, false, 1);
    check(210.0, 0.06, false, 2);
}

#[test]
fn a_voice_moved_a_semitone_up_keeps_its_cycles_even() {
    check(150.0, 1.0, false, 3);
    check(210.0, 1.0, true, 4);
}

#[test]
fn a_voice_moved_two_semitones_down_keeps_its_cycles_even() {
    check(150.0, -2.0, false, 5);
    check(210.0, -2.0, true, 6);
}

/// The note of the chromatic scale nearest hz.
fn note(hz: f64) -> f64 {
    440.0 * 2f64.powf((12.0 * (hz / 440.0).log2()).round() / 12.0)
}

/// A low voice a third of a semitone off its note, hard-tuned on a stream fed in an audio callback's pushes: its
/// grains are the longest the stream reads, and each must be whole when it is placed.
#[test]
fn a_low_voice_moved_on_a_stream_keeps_its_cycles_even() {
    for (hz, seed) in [(96.0, 7u64), (126.0, 8), (152.0, 9)] {
        let x = breathy(hz, seed);
        let mut s = TuneStream::new(RATE, &TuneParams::hard(Scale::Chromatic));
        let mut y = vec![0.0f32; x.len()];
        let (mut fed, mut got) = (0usize, 0usize);
        while fed < x.len() {
            let n = 64.min(x.len() - fed);
            fed += s.push(&x[fed..fed + n]);
            got += s.pull(&mut y[got..]);
        }
        s.finish();
        got += s.pull(&mut y[got..]);
        assert_eq!(got, x.len());
        let (a, b) = (RATE as usize / 5, RATE as usize);
        let dry = uneven_pct(&x, RATE as f64 / hz, a, b);
        let moved = uneven_pct(&y, RATE as f64 / note(hz), a, b);
        assert!(
            moved <= TIMES_DRY * dry + FLOOR_PCT,
            "{hz} Hz hard-tuned to {:.1} Hz on a stream: cycles uneven by {moved:.2} %, the dry voice's by {dry:.2} %",
            note(hz)
        );
    }
}

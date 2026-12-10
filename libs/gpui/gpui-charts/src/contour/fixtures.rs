//! Synthetic contours, generated in code (no recording, no person's voice): the shapes a pitch tracker at 100 Hz
//! reports for a rising question, a flat statement, a long lively sentence and silence, and a strobe (a level and a
//! pitch switched on and off at a set rate) that only a flash test feeds. Each is a pure function of its arguments
//! (the jitter is a seeded xorshift), so a golden frame is the same on every run.

use super::trace::Sample;

/// The tracker's hop: 100 samples a second.
pub const HOP: f64 = 0.01;

/// A named fixture, for a picker and a capture's name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Fixture {
    /// Low and level, then up a fifth at the end.
    #[default]
    Question,
    /// A level line that drifts down.
    Statement,
    /// Wide swings, loud, with two short breaths and one long pause.
    Lively,
    /// A quiet room: nothing over the floor.
    Silence,
}

impl Fixture {
    pub const ALL: [Fixture; 4] = [
        Fixture::Question,
        Fixture::Statement,
        Fixture::Lively,
        Fixture::Silence,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Fixture::Question => "question",
            Fixture::Statement => "statement",
            Fixture::Lively => "lively",
            Fixture::Silence => "silence",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Fixture::Question => "Rising question",
            Fixture::Statement => "Flat statement",
            Fixture::Lively => "Long lively sentence",
            Fixture::Silence => "Silence",
        }
    }

    /// The fixture's samples, from t = 0.
    pub fn samples(self) -> Vec<Sample> {
        match self {
            Fixture::Question => question(),
            Fixture::Statement => statement(),
            Fixture::Lively => lively(),
            Fixture::Silence => silence(2.0),
        }
    }
}

/// A seeded xorshift32: the fixtures' jitter, the same on every run.
#[derive(Clone, Copy, Debug)]
pub struct XorShift(u32);

impl XorShift {
    pub fn new(seed: u32) -> XorShift {
        XorShift(seed.wrapping_mul(2_654_435_761).max(1))
    }

    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    /// Uniform in 0..1.
    pub fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Uniform in -1..1.
    pub fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

/// Syllables as level bumps: `rate` a second, each a raised-cosine bump with a short unvoiced onset (a consonant) on
/// every third. `pitch(t)` gives the voiced pitch; `loud` scales the level; `seed` jitters both.
fn speech(
    seconds: f64,
    rate: f64,
    loud: f32,
    seed: u32,
    pitch: impl Fn(f64) -> f32,
    pauses: &[(f64, f64)],
) -> Vec<Sample> {
    let mut rng = XorShift::new(seed);
    let n = (seconds / HOP).round() as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 * HOP;
        if pauses.iter().any(|(a, b)| (*a..*b).contains(&t)) {
            out.push(Sample::new(t, None, 0.01 * rng.unit()));
            continue;
        }
        let phase = (t * rate).fract();
        let syllable = (t * rate).floor() as u32;
        let bump = (std::f64::consts::PI * phase).sin().powf(0.7) as f32;
        let level = (loud * (0.35 + 0.65 * bump) * (0.92 + 0.08 * rng.signed())).clamp(0.0, 1.0);
        // A consonant at the start of every third syllable: unvoiced, a little noise level.
        let consonant = syllable % 3 == 1 && phase < 0.18;
        // The gap between syllables dips under the voicing threshold now and then.
        let dip = phase > 0.9 && syllable.is_multiple_of(2);
        if consonant {
            out.push(Sample::new(t, None, 0.18 * loud * (0.8 + 0.2 * rng.unit())));
        } else if dip {
            out.push(Sample::new(t, None, 0.02));
        } else {
            let jitter = 1.0 + 0.006 * rng.signed();
            out.push(Sample::new(t, Some(pitch(t) * jitter), level));
        }
    }
    out
}

/// A rising question: 1.8 s, about 125 Hz and level, then up to about 215 Hz over the last half second.
pub fn question() -> Vec<Sample> {
    speech(
        1.8,
        4.6,
        0.62,
        11,
        |t| {
            let rise = ((t - 1.25) / 0.55).clamp(0.0, 1.0);
            let ease = rise * rise * (3.0 - 2.0 * rise);
            (125.0 + 6.0 * (t * 3.1).sin() + 90.0 * ease) as f32
        },
        &[],
    )
}

/// A flat statement: 2.4 s from about 135 Hz drifting down to 112 Hz, a small accent on the second word.
pub fn statement() -> Vec<Sample> {
    speech(
        2.4,
        4.2,
        0.55,
        23,
        |t| {
            let accent = 14.0 * (-((t - 0.55) / 0.12).powi(2)).exp();
            (135.0 - 9.5 * t + accent) as f32
        },
        &[],
    )
}

/// A long lively sentence: 4.6 s, 170 to 320 Hz in wide accents, loud, two 0.15 s breaths and a 1.1 s pause
/// (which the strip folds to its settle).
pub fn lively() -> Vec<Sample> {
    speech(
        4.6,
        5.4,
        0.86,
        37,
        |t| {
            let accents = 55.0 * (t * 2.3).sin() + 30.0 * (t * 5.9 + 0.7).sin();
            (225.0 + accents + 25.0 * (-((t - 3.9) / 0.2).powi(2)).exp()) as f32
        },
        &[(1.05, 1.2), (2.0, 3.1), (3.6, 3.75)],
    )
}

/// `seconds` of a quiet room: levels under the floor, nothing voiced.
pub fn silence(seconds: f64) -> Vec<Sample> {
    let mut rng = XorShift::new(5);
    let n = (seconds / HOP).round() as usize;
    (0..n)
        .map(|i| Sample::new(i as f64 * HOP, None, 0.02 * rng.unit()))
        .collect()
}

/// A strobe for the flash tests: `seconds` of the level switched between 0 and 1 at `hz` (whole cycles), the pitch
/// jumping between the scale's ends with it. Not speech: the worst a tracker could report.
pub fn strobe(hz: f64, seconds: f64) -> Vec<Sample> {
    let n = (seconds / HOP).round() as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 * HOP;
            let on = ((t * hz * 2.0).floor() as i64) % 2 == 0;
            if on {
                Sample::new(t, Some(400.0), 1.0)
            } else {
                Sample::new(t, Some(75.0), 0.05)
            }
        })
        .collect()
}

/// A random stream for the property tests: utterances of random length, pitch and loudness with random pauses
/// between them, all from `seed`.
pub fn random(seed: u32) -> Vec<Sample> {
    let mut rng = XorShift::new(seed);
    let mut out = Vec::new();
    let mut t = 0.0;
    let utterances = 1 + rng.next_u32() % 4;
    for _ in 0..utterances {
        let len = 0.2 + 2.5 * rng.unit() as f64;
        let base = 80.0 + 260.0 * rng.unit();
        let swing = 80.0 * rng.unit();
        let rate = 2.0 + 6.0 * rng.unit() as f64;
        let loud = 0.1 + 0.9 * rng.unit();
        let n = (len / HOP) as usize;
        for i in 0..n {
            let tt = i as f64 * HOP;
            let voiced = rng.unit() > 0.15;
            let level = (loud * (0.3 + 0.7 * (tt * rate * 6.3).sin().abs() as f32)).clamp(0.0, 1.0);
            let pitch = (base + swing * (tt * rate).sin() as f32).max(40.0);
            out.push(Sample::new(t + tt, voiced.then_some(pitch), level));
        }
        t += len + 3.0 * rng.unit() as f64;
    }
    out
}

// ------------------------------------------------------------------------------------------------: a meter's readings

/// A level meter's pace: the readings a page frame takes (30 a second, as the Glyph's sampler polls).
pub const METER_HOP: f64 = 1.0 / 30.0;
/// A quiet room's meter reading (a mic analyser's mean spectrum byte).
const ROOM: f32 = 0.02;
/// The analyser's own smoothing, as a time constant (Web Audio's 0.8 per frame is about 80 ms).
const METER_TAU: f64 = 0.08;

/// One syllable for [`meter`]: its start (s), its length (s) and its nucleus's reading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Syllable {
    pub at: f64,
    pub len: f64,
    pub peak: f32,
}

/// `n` syllables from `at`, each `len` s with `gap` s between, their nuclei from `peaks` in turn; and the time after
/// the last.
pub fn syllables(at: f64, n: usize, len: f64, gap: f64, peaks: &[f32]) -> (Vec<Syllable>, f64) {
    let mut out = Vec::with_capacity(n);
    let mut t = at;
    for i in 0..n {
        let peak = peaks.get(i % peaks.len().max(1)).copied().unwrap_or(ROOM);
        out.push(Syllable { at: t, len, peak });
        t += len + gap;
    }
    (out, t)
}

/// A meter's readings over `seconds` of `syllables` (synthetic speech: each syllable a rounded swell over a quiet
/// room), smoothed as the analyser smooths, at [`METER_HOP`]: (time, reading) pairs, readings 0..1.
pub fn meter(syllables: &[Syllable], seconds: f64) -> Vec<(f64, f32)> {
    let n = (seconds / METER_HOP).round() as usize;
    let k = 1.0 - (-METER_HOP / METER_TAU).exp();
    let mut v = ROOM as f64;
    (0..n)
        .map(|i| {
            let t = i as f64 * METER_HOP;
            let target = syllables
                .iter()
                .filter(|s| (s.at..=s.at + s.len).contains(&t))
                .map(|s| {
                    let swell = (std::f64::consts::PI * (t - s.at) / s.len)
                        .sin()
                        .max(0.0)
                        .powf(0.7);
                    ROOM as f64 + (s.peak - ROOM) as f64 * swell
                })
                .fold(ROOM as f64, f64::max);
            v += (target - v) * k;
            (t, v as f32)
        })
        .collect()
}

/// What the strip is shown in the gate and the contact sheet: a quiet room, one word, a sentence and a shout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spoken {
    Quiet,
    Word,
    Sentence,
    Shout,
}

impl Spoken {
    pub const ALL: [Spoken; 4] = [Spoken::Quiet, Spoken::Word, Spoken::Sentence, Spoken::Shout];

    pub fn key(self) -> &'static str {
        match self {
            Spoken::Quiet => "quiet",
            Spoken::Word => "word",
            Spoken::Sentence => "sentence",
            Spoken::Shout => "shout",
        }
    }

    /// The meter's readings, from t = 0.
    pub fn readings(self) -> Vec<(f64, f32)> {
        match self {
            Spoken::Quiet => meter(&[], 2.0),
            Spoken::Word => meter(&syllables(0.3, 2, 0.17, 0.06, &[0.22, 0.17]).0, 1.2),
            Spoken::Sentence => sentence(),
            Spoken::Shout => meter(&syllables(0.3, 3, 0.22, 0.06, &[0.46, 0.5, 0.42]).0, 1.4),
        }
    }
}

/// The speech-shape test's sentence: three syllables, a 0.45 s pause, two syllables, a short gap and four more.
pub fn sentence() -> Vec<(f64, f32)> {
    let (mut all, t) = syllables(0.3, 3, 0.17, 0.06, &[0.24, 0.3, 0.18]);
    let (two, t) = syllables(t + 0.45, 2, 0.17, 0.06, &[0.26, 0.15]);
    let (four, end) = syllables(t + 0.12, 4, 0.17, 0.06, &[0.2, 0.28, 0.12, 0.22]);
    all.extend(two);
    all.extend(four);
    meter(&all, end + 0.1)
}

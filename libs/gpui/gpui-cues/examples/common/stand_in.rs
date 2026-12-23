//! The score example's voice stand-in and its small-speaker filter. The stand-in is speech-shaped sound made of
//! tones and noise (no voice, recording or speech model): syllables of a harmonic stack through four formants, and
//! consonants of shaped noise (an `s` up to about 9 kHz, an `sh` near 4 kHz, a soft `f`), in words and phrases. It
//! reports where each syllable's energy sits, so a score can place a cue on a loud syllable or on a hiss.

/// The stand-in's samples and where its syllables are.
pub struct StandIn {
    pub samples: Vec<f32>,
    pub syllables: Vec<Syllable>,
}

/// One syllable: the time (seconds from the stand-in's start) its vowel's energy centers on and that energy, and the
/// same for its loudest consonant, when it has one.
pub struct Syllable {
    pub centre: f64,
    pub energy: f64,
    pub hiss: Option<(f64, f64)>,
}

#[derive(Clone, Copy)]
enum Consonant {
    S,
    Sh,
    F,
}

impl Consonant {
    /// The consonant's level against its vowel's (RMS ratio): a sibilant is about 10 dB under the vowel.
    fn level(self) -> f64 {
        match self {
            Consonant::S => 0.32,
            Consonant::Sh => 0.28,
            Consonant::F => 0.12,
        }
    }

    /// Its noise coloring: resonators (Hz, Q, weight).
    fn shape(self) -> &'static [(f64, f64, f64)] {
        match self {
            Consonant::S => &[(6800.0, 1.4, 1.0), (8600.0, 2.0, 0.6)],
            Consonant::Sh => &[(3600.0, 1.6, 1.0), (5200.0, 1.4, 0.5)],
            Consonant::F => &[(5000.0, 0.6, 1.0)],
        }
    }
}

/// A part laid on the timeline: when, how long and what.
struct Part {
    start: f64,
    length: f64,
    kind: PartKind,
}

enum PartKind {
    Vowel { f0: f64, formants: [f64; 4] },
    Consonant(Consonant),
}

/// `seconds` of the stand-in from `seed`, at `rate`.
pub fn stand_in(seconds: f64, seed: u32, rate: u32) -> StandIn {
    let mut random = Xorshift::new(seed);
    let mut parts: Vec<Vec<Part>> = Vec::new();
    let mut t = 0.05;
    let mut phrase_start = t;
    while t < seconds - 0.15 {
        let syllables = 2 + (random.next() * 4.0) as usize;
        for _ in 0..syllables {
            let onset = (random.next() < 0.4).then(|| pick(random.next()));
            let onset_length = 0.05 + random.next() * 0.06;
            let vowel_length = 0.11 + random.next() * 0.12;
            let coda = (random.next() < 0.15).then_some(Consonant::S);
            let coda_length = 0.04 + random.next() * 0.04;
            let total = vowel_length
                + onset.map_or(0.0, |_| onset_length)
                + coda.map_or(0.0, |_| coda_length);
            if t + total > seconds - 0.05 {
                break;
            }
            let into_phrase = t - phrase_start;
            let f0 = (205.0 - into_phrase * 12.0 + (random.next() - 0.5) * 30.0).max(150.0);
            let formants = [
                350.0 + random.next() * 450.0,
                900.0 + random.next() * 1500.0,
                2500.0 + random.next() * 500.0,
                3300.0 + random.next() * 500.0,
            ];
            let mut syllable = Vec::new();
            let mut at = t;
            if let Some(kind) = onset {
                syllable.push(Part {
                    start: at,
                    length: onset_length,
                    kind: PartKind::Consonant(kind),
                });
                at += onset_length;
            }
            syllable.push(Part {
                start: at,
                length: vowel_length,
                kind: PartKind::Vowel { f0, formants },
            });
            at += vowel_length;
            if let Some(kind) = coda {
                syllable.push(Part {
                    start: at,
                    length: coda_length,
                    kind: PartKind::Consonant(kind),
                });
            }
            parts.push(syllable);
            t += total + 0.01;
        }
        t += 0.08 + random.next() * 0.2;
        if t - phrase_start > 2.2 {
            t += 0.35;
            phrase_start = t;
        }
    }

    let mut out = vec![0f64; (seconds * f64::from(rate)) as usize];
    for syllable in &parts {
        for part in syllable {
            add_part(&mut out, part, rate, &mut random);
        }
    }
    let peak = out.iter().fold(0f64, |m, v| m.max(v.abs())).max(1e-9);
    let samples: Vec<f32> = out.iter().map(|v| (v / peak * 0.5) as f32).collect();

    let energy = |start: f64, length: f64| -> f64 {
        let from = ((start * f64::from(rate)) as usize).min(samples.len());
        let to = (((start + length) * f64::from(rate)) as usize).min(samples.len());
        samples[from..to]
            .iter()
            .map(|v| f64::from(*v).powi(2))
            .sum()
    };
    let syllables = parts
        .iter()
        .filter_map(|syllable| {
            let vowel = syllable
                .iter()
                .find(|part| matches!(part.kind, PartKind::Vowel { .. }))?;
            let hiss = syllable
                .iter()
                .filter(|part| matches!(part.kind, PartKind::Consonant(_)))
                .map(|part| {
                    (
                        part.start + part.length / 2.0,
                        energy(part.start, part.length),
                    )
                })
                .max_by(|a, b| a.1.total_cmp(&b.1));
            Some(Syllable {
                centre: vowel.start + vowel.length / 2.0,
                energy: energy(vowel.start, vowel.length),
                hiss,
            })
        })
        .collect();
    StandIn { samples, syllables }
}

fn pick(value: f64) -> Consonant {
    if value < 0.5 {
        Consonant::S
    } else if value < 0.75 {
        Consonant::Sh
    } else {
        Consonant::F
    }
}

/// One part, made alone, set to its RMS (a vowel at 1, a consonant at its level), shaped and added in.
fn add_part(out: &mut [f64], part: &Part, rate: u32, random: &mut Xorshift) {
    let r = f64::from(rate);
    let from = (part.start * r) as usize;
    let count = ((part.length * r) as usize).min(out.len().saturating_sub(from));
    if count == 0 {
        return;
    }
    let (raw, level, sharpness) = match part.kind {
        PartKind::Vowel { f0, formants } => (vowel(f0, formants, count, rate), 1.0, 0.7),
        PartKind::Consonant(kind) => (consonant(kind, count, rate, random), kind.level(), 0.5),
    };
    let rms = (raw.iter().map(|v| v * v).sum::<f64>() / count as f64)
        .sqrt()
        .max(1e-12);
    for (i, value) in raw.iter().enumerate() {
        let x = i as f64 / count as f64;
        let envelope = (std::f64::consts::PI * x).sin().powf(sharpness);
        out[from + i] += value / rms * level * envelope;
    }
}

/// A vowel: a harmonic stack up to 8 kHz (falling 6 dB an octave), its pitch sliding down a little, through four
/// formants, with a trace of the stack itself so a voice's faint top end is there too.
fn vowel(f0: f64, formants: [f64; 4], count: usize, rate: u32) -> Vec<f64> {
    let r = f64::from(rate);
    let mut resonators = [
        Biquad::bandpass(formants[0], 6.0, rate),
        Biquad::bandpass(formants[1], 9.0, rate),
        Biquad::bandpass(formants[2], 10.0, rate),
        Biquad::bandpass(formants[3], 12.0, rate),
    ];
    let weights = [1.0, 0.6, 0.25, 0.12];
    let harmonics = ((8000.0 / f0) as usize).max(1);
    let mut phase = 0.0;
    (0..count)
        .map(|i| {
            let x = i as f64 / count as f64;
            phase += 2.0 * std::f64::consts::PI * f0 * (1.0 + 0.04 * (1.0 - x)) / r;
            let stack: f64 = (1..=harmonics)
                .map(|k| (phase * k as f64).sin() / k as f64)
                .sum();
            let shaped: f64 = resonators
                .iter_mut()
                .zip(weights)
                .map(|(resonator, weight)| weight * resonator.run(stack))
                .sum();
            shaped + 0.02 * stack
        })
        .collect()
}

fn consonant(kind: Consonant, count: usize, rate: u32, random: &mut Xorshift) -> Vec<f64> {
    let mut resonators: Vec<(Biquad, f64)> = kind
        .shape()
        .iter()
        .map(|&(hz, q, weight)| (Biquad::bandpass(hz, q, rate), weight))
        .collect();
    (0..count)
        .map(|_| {
            let noise = random.next() * 2.0 - 1.0;
            resonators
                .iter_mut()
                .map(|(resonator, weight)| *weight * resonator.run(noise))
                .sum()
        })
        .collect()
}

/// `samples` as a small speaker plays them: a fourth-order 200 Hz high-pass (two Butterworth sections).
pub fn small_speaker(samples: &[f32], rate: u32) -> Vec<f32> {
    let mut sections = [
        Biquad::highpass(200.0, 0.5412, rate),
        Biquad::highpass(200.0, 1.3066, rate),
    ];
    samples
        .iter()
        .map(|sample| {
            let mut value = f64::from(*sample);
            for section in &mut sections {
                value = section.run(value);
            }
            value as f32
        })
        .collect()
}

/// An RBJ biquad, run sample by sample.
struct Biquad {
    k: [f64; 5],
    state: [f64; 4],
}

impl Biquad {
    /// A constant-peak (0 dB) bandpass.
    fn bandpass(hz: f64, q: f64, rate: u32) -> Self {
        let w = 2.0 * std::f64::consts::PI * hz / f64::from(rate);
        let a = w.sin() / (2.0 * q);
        Self::from([a, 0.0, -a], [1.0 + a, -2.0 * w.cos(), 1.0 - a])
    }

    fn highpass(hz: f64, q: f64, rate: u32) -> Self {
        let w = 2.0 * std::f64::consts::PI * hz / f64::from(rate);
        let a = w.sin() / (2.0 * q);
        let c = w.cos();
        Self::from(
            [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0],
            [1.0 + a, -2.0 * c, 1.0 - a],
        )
    }

    fn from(b: [f64; 3], a: [f64; 3]) -> Self {
        Biquad {
            k: [
                b[0] / a[0],
                b[1] / a[0],
                b[2] / a[0],
                a[1] / a[0],
                a[2] / a[0],
            ],
            state: [0.0; 4],
        }
    }

    fn run(&mut self, x: f64) -> f64 {
        let [x1, x2, y1, y2] = self.state;
        let y = self.k[0] * x + self.k[1] * x1 + self.k[2] * x2 - self.k[3] * y1 - self.k[4] * y2;
        self.state = [x, x1, y, y1];
        y
    }
}

struct Xorshift(u32);

impl Xorshift {
    fn new(seed: u32) -> Self {
        Xorshift(seed.wrapping_mul(2_654_435_761).max(1))
    }

    /// The next value in [0, 1).
    fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        f64::from(x) / 4_294_967_296.0
    }
}

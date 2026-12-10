//! The demo's music: an original piece written here as patterns and rendered by a small synth (no samples, no
//! module file). 84 bars at 125 BPM in A minor, one chord a bar (Am, F, C, G); the arrangement follows the parts.
//! [`pattern`] is the score a bar plays, and the timeline reads the same score for its kick and snare cues, so the
//! picture and the sound cannot drift. [`render`] is deterministic: the same samples every time.

use super::timeline::BARS;

pub const RATE: u32 = 44_100;
/// A sixteenth at 125 BPM: 0.12 s.
pub const STEP_SAMPLES: usize = 5292;
const STEPS: usize = 16;
const BAR_SAMPLES: usize = STEP_SAMPLES * STEPS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Bass {
    #[default]
    Off,
    Drive,
    Syncop,
    Acid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Arp {
    #[default]
    Off,
    Up,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Lead {
    #[default]
    Off,
    /// The theme.
    Theme,
    /// The breakdown's slow line.
    Slow,
    /// The second drop's answer.
    Answer,
    /// The greetings' square-wave theme, an octave up.
    Chip,
}

/// What one bar plays. A drum mask's bit `i` is sixteenth `i`.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct BarPattern {
    pub kick: u16,
    pub snare: u16,
    pub hat: u16,
    pub open_hat: u16,
    pub bass: Bass,
    pub arp: Arp,
    pub lead: Lead,
    /// The pad's level, 0..1.
    pub pad: f32,
    /// A noise riser's level at the bar's end, 0..1 (it climbs through the bar).
    pub riser: f32,
    /// The intro's beat blips.
    pub blip: bool,
    /// The chord's root, a MIDI note in the bass octave.
    pub root: i32,
    pub minor: bool,
}

const FOUR: u16 = 0x1111;
const BACKBEAT: u16 = 0x1010;
const OFFBEATS: u16 = 0x4444;
const EIGHTHS: u16 = 0x5555;
/// A1, F1, C2, G1.
const CHORDS: [(i32, bool); 4] = [(33, true), (29, false), (36, false), (31, false)];

/// The score.
pub fn pattern(bar: u32) -> BarPattern {
    let (root, minor) = CHORDS[(bar % 4) as usize];
    let mut p = BarPattern {
        root,
        minor,
        ..BarPattern::default()
    };
    match bar {
        0..=3 => {
            p.pad = 0.35 + 0.15 * bar as f32;
            p.blip = true;
            p.riser = if bar == 3 { 0.8 } else { 0.0 };
        }
        4..=7 => {
            p.kick = FOUR;
            p.pad = 0.8;
            p.blip = true;
        }
        8..=11 => {
            p.kick = FOUR;
            p.hat = OFFBEATS;
            p.bass = Bass::Drive;
            p.pad = 0.8;
            p.riser = if bar == 11 { 1.0 } else { 0.0 };
        }
        12..=19 => {
            p.kick = FOUR;
            p.snare = BACKBEAT;
            p.hat = EIGHTHS;
            p.open_hat = OFFBEATS;
            p.bass = Bass::Drive;
            p.arp = Arp::Up;
            p.pad = 0.5;
            p.riser = if bar == 19 { 0.7 } else { 0.0 };
        }
        20..=27 => {
            p.kick = FOUR;
            p.snare = BACKBEAT;
            p.hat = EIGHTHS;
            p.open_hat = OFFBEATS;
            p.bass = Bass::Drive;
            p.arp = Arp::Up;
            p.lead = Lead::Theme;
            p.pad = 0.5;
        }
        28..=35 => {
            p.kick = 0x0441;
            p.snare = BACKBEAT | if bar % 2 == 1 { 0x8000 } else { 0 };
            p.hat = 0xffff;
            p.bass = Bass::Syncop;
            p.arp = Arp::High;
            p.pad = 0.4;
            p.riser = if bar == 35 { 0.8 } else { 0.0 };
        }
        36..=43 => {
            p.kick = FOUR;
            p.snare = BACKBEAT;
            p.hat = EIGHTHS;
            p.open_hat = OFFBEATS;
            p.bass = Bass::Acid;
            p.pad = 0.3;
        }
        44..=51 => {
            p.pad = 1.0;
            p.lead = Lead::Slow;
            p.hat = if bar >= 48 { OFFBEATS } else { 0 };
        }
        52..=55 => {
            p.kick = FOUR;
            p.snare = [BACKBEAT, 0x5050, EIGHTHS, 0xffff][(bar - 52) as usize];
            p.pad = 0.9;
            p.lead = Lead::Slow;
            p.riser = [0.0, 0.3, 0.6, 1.0][(bar - 52) as usize];
        }
        56..=63 => {
            p.kick = FOUR;
            p.snare = BACKBEAT;
            p.hat = EIGHTHS;
            p.open_hat = OFFBEATS;
            p.bass = Bass::Drive;
            p.arp = Arp::Up;
            p.lead = Lead::Theme;
            p.pad = 0.5;
        }
        64..=71 => {
            p.kick = FOUR;
            p.snare = BACKBEAT;
            p.hat = 0xffff;
            p.open_hat = OFFBEATS;
            p.bass = Bass::Syncop;
            p.arp = Arp::High;
            p.lead = Lead::Answer;
            p.pad = 0.5;
        }
        72..=79 => {
            p.kick = FOUR;
            p.snare = BACKBEAT;
            p.hat = OFFBEATS;
            p.bass = Bass::Drive;
            p.lead = Lead::Chip;
            p.pad = 0.4;
        }
        80 => {
            p.kick = 0x0001;
            p.pad = 1.0;
            p.root = CHORDS[0].0;
            p.minor = true;
        }
        _ => {
            p.pad = 0.9;
            p.root = CHORDS[0].0;
            p.minor = true;
        }
    }
    p
}

/// Rest.
const R: i8 = i8::MIN;
const DRIVE: [i8; 16] = [0, R, 0, 12, R, 0, R, 12, 0, R, 0, 12, R, 7, R, 12];
const SYNCOP: [i8; 16] = [0, R, R, 0, R, R, 12, R, 0, R, 10, R, 12, R, 7, R];
const ACID: [i8; 16] = [0, 0, 12, 0, 3, 0, 12, 7, 0, 12, 0, 3, 0, 7, 12, 10];
/// Four bars of eighths; 0 holds the note before it.
const THEME: [u8; 32] = [
    76, 0, 0, 74, 72, 0, 69, 0, 72, 0, 0, 69, 67, 0, 69, 0, 76, 0, 79, 0, 76, 0, 74, 72, 74, 0, 0,
    0, 71, 0, 67, 0,
];
const SLOW: [u8; 32] = [
    81, 0, 0, 0, 0, 0, 79, 0, 76, 0, 0, 0, 0, 0, 0, 0, 72, 0, 0, 0, 74, 0, 76, 0, 74, 0, 0, 0, 0,
    0, 71, 0,
];
const ANSWER: [u8; 32] = [
    81, 0, 81, 79, 0, 76, 0, 79, 81, 0, 84, 0, 81, 0, 79, 0, 76, 0, 76, 79, 0, 81, 0, 76, 74, 0,
    76, 0, 79, 0, 83, 0,
];

/// A stereo track, interleaved left and right.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub rate: u32,
    pub samples: Vec<f32>,
}

impl Track {
    pub fn seconds(&self) -> f64 {
        (self.samples.len() / 2) as f64 / f64::from(self.rate)
    }

    /// A 16-bit PCM WAV file.
    pub fn wav(&self) -> Vec<u8> {
        let data = (self.samples.len() * 2) as u32;
        let mut out = Vec::with_capacity(44 + data as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&self.rate.to_le_bytes());
        out.extend_from_slice(&(self.rate * 4).to_le_bytes());
        out.extend_from_slice(&4u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data.to_le_bytes());
        for s in &self.samples {
            out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
        out
    }
}

/// The synth's own noise: a linear congruential generator, the same sequence every run.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / 8_388_608.0 - 1.0
    }
}

fn hz(midi: f32) -> f32 {
    440.0 * 2f32.powf((midi - 69.0) / 12.0)
}

const DT: f32 = 1.0 / RATE as f32;
const TAU: f32 = std::f32::consts::TAU;

/// Two buses: the dry mix and what feeds the echo.
struct Mix {
    left: Vec<f32>,
    right: Vec<f32>,
    send_left: Vec<f32>,
    send_right: Vec<f32>,
}

impl Mix {
    fn add(&mut self, at: usize, value: f32, pan: f32) {
        if at < self.left.len() {
            self.left[at] += value * (1.0 - pan.max(0.0));
            self.right[at] += value * (1.0 + pan.min(0.0));
        }
    }

    fn send(&mut self, at: usize, value: f32, pan: f32) {
        if at < self.left.len() {
            self.send_left[at] += value * (1.0 - pan.max(0.0));
            self.send_right[at] += value * (1.0 + pan.min(0.0));
        }
    }
}

fn kick(mix: &mut Mix, at: usize) {
    let mut phase = 0.0f32;
    for i in 0..(RATE as usize * 3 / 10) {
        let t = i as f32 * DT;
        phase += TAU * (46.0 + 120.0 * (-t * 30.0).exp()) * DT;
        let click = if i < 60 {
            0.3 * (1.0 - i as f32 / 60.0)
        } else {
            0.0
        };
        mix.add(at + i, (phase.sin() * (-t * 9.0).exp() + click) * 0.85, 0.0);
    }
}

fn snare(mix: &mut Mix, at: usize, noise: &mut Noise, level: f32) {
    let mut last = 0.0f32;
    for i in 0..(RATE as usize / 5) {
        let t = i as f32 * DT;
        let n = noise.next();
        let bright = n - last * 0.6;
        last = n;
        let body = (TAU * 185.0 * t).sin() * (-t * 28.0).exp() * 0.45;
        mix.add(
            at + i,
            (bright * (-t * 20.0).exp() * 0.34 + body) * level,
            -0.08,
        );
    }
}

fn hat(mix: &mut Mix, at: usize, noise: &mut Noise, open: bool) {
    let (length, fall, level) = if open {
        (RATE as usize / 5, 16.0, 0.10)
    } else {
        (RATE as usize / 20, 85.0, 0.14)
    };
    let mut last = 0.0f32;
    for i in 0..length {
        let t = i as f32 * DT;
        let n = noise.next();
        let high = n - last;
        last = n;
        mix.add(at + i, high * (-t * fall).exp() * level, 0.25);
    }
}

/// A state-variable low-pass (Chamberlin), one sample.
fn svf(low: &mut f32, band: &mut f32, input: f32, cutoff: f32, damp: f32) -> f32 {
    let f = 2.0 * (std::f32::consts::PI * (cutoff.min(7000.0)) * DT).sin();
    *low += f * *band;
    let high = input - *low - damp * *band;
    *band += f * high;
    *low
}

fn bass_note(mix: &mut Mix, at: usize, midi: f32, acid: f32, duck: &[f32]) {
    let freq = hz(midi);
    let (mut phase, mut low, mut band) = (0.0f32, 0.0f32, 0.0f32);
    let length = STEP_SAMPLES + STEP_SAMPLES / 4;
    for i in 0..length {
        let t = i as f32 * DT;
        phase = (phase + freq * DT).fract();
        let saw = 2.0 * phase - 1.0;
        let square = if phase < 0.5 { 0.5 } else { -0.5 };
        let env = (1.0 - (-t * 400.0).exp()) * (-t * 9.0).exp();
        let cutoff = 180.0 + (700.0 + 2600.0 * acid) * (-t * (16.0 - 8.0 * acid)).exp();
        let out = svf(
            &mut low,
            &mut band,
            saw * 0.7 + square * 0.3,
            cutoff,
            0.9 - 0.75 * acid,
        );
        let ducked = duck.get(at + i).copied().unwrap_or(1.0);
        mix.add(at + i, out * env * 0.5 * ducked, 0.0);
    }
}

fn arp_note(mix: &mut Mix, at: usize, midi: f32, pan: f32) {
    let freq = hz(midi);
    let mut phase = 0.0f32;
    for i in 0..STEP_SAMPLES {
        let t = i as f32 * DT;
        phase = (phase + freq * DT).fract();
        let pulse = if phase < 0.25 { 1.0 } else { -0.33 };
        let v = pulse * (-t * 16.0).exp() * (1.0 - (-t * 900.0).exp()) * 0.085;
        mix.add(at + i, v, pan);
        mix.send(at + i, v * 0.7, -pan);
    }
}

fn lead_note(mix: &mut Mix, at: usize, midi: f32, steps: usize, chip: bool) {
    let length = steps * STEP_SAMPLES;
    let (mut a, mut b, mut low) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..length + RATE as usize / 10 {
        let t = i as f32 * DT;
        let vibrato = 1.0 + 0.004 * (TAU * 5.5 * t).sin() * (t * 4.0).min(1.0);
        let freq = hz(midi) * vibrato;
        a = (a + freq * DT).fract();
        b = (b + freq * 1.007 * DT).fract();
        let raw = if chip {
            (if a < 0.5 { 0.6 } else { -0.6 }) + (if b < 0.5 { 0.2 } else { -0.2 })
        } else {
            (2.0 * a - 1.0) * 0.5 + (2.0 * b - 1.0) * 0.5
        };
        low += (raw - low) * if chip { 0.6 } else { 0.28 };
        let attack = (t * 180.0).min(1.0);
        let hold = if i < length {
            0.55 + 0.45 * (-t * 5.0).exp()
        } else {
            0.55 * (1.0 - (i - length) as f32 / (RATE as f32 / 10.0))
        };
        let v = low * attack * hold * if chip { 0.09 } else { 0.12 };
        mix.add(at + i, v, -0.12);
        mix.send(at + i, v * 0.6, 0.3);
    }
}

fn pad_bar(mix: &mut Mix, at: usize, p: &BarPattern, duck: &[f32]) {
    let third = if p.minor { 3 } else { 4 };
    let notes = [p.root + 24, p.root + 24 + third, p.root + 31, p.root + 36];
    let swell = RATE as usize * 3 / 10;
    for (n, midi) in notes.iter().enumerate() {
        let freq = hz(*midi as f32);
        let (mut a, mut b, mut la, mut lb) = (n as f32 * 0.21, n as f32 * 0.37, 0.0f32, 0.0f32);
        let level = p.pad * if n == 3 { 0.022 } else { 0.036 };
        for i in 0..BAR_SAMPLES + swell {
            a = (a + freq * 0.996 * DT).fract();
            b = (b + freq * 1.004 * DT).fract();
            la += ((2.0 * a - 1.0) - la) * 0.09;
            lb += ((2.0 * b - 1.0) - lb) * 0.09;
            let rise = (i as f32 / swell as f32).min(1.0);
            let fall = if i < BAR_SAMPLES {
                1.0
            } else {
                1.0 - (i - BAR_SAMPLES) as f32 / swell as f32
            };
            let gain = level * rise * fall * duck.get(at + i).copied().unwrap_or(1.0);
            if at + i < mix.left.len() {
                mix.left[at + i] += la * gain;
                mix.right[at + i] += lb * gain;
            }
        }
    }
}

fn blip(mix: &mut Mix, at: usize, midi: f32) {
    for i in 0..RATE as usize / 25 {
        let t = i as f32 * DT;
        let v = (TAU * hz(midi) * t).sin() * (-t * 70.0).exp() * 0.16;
        mix.add(at + i, v, 0.2);
        mix.send(at + i, v, -0.4);
    }
}

fn riser(mix: &mut Mix, at: usize, noise: &mut Noise, from: f32, to: f32) {
    let (mut low, mut band) = (0.0f32, 0.0f32);
    for i in 0..BAR_SAMPLES {
        let x = i as f32 / BAR_SAMPLES as f32;
        let level = from + (to - from) * x * x;
        let cutoff = 300.0 + 5200.0 * x * x;
        svf(&mut low, &mut band, noise.next(), cutoff, 0.25);
        mix.add(at + i, band * level * 0.16, (x * 9.0).sin() * 0.3);
    }
}

/// Renders the whole track.
pub fn render() -> Track {
    let frames = BARS as usize * BAR_SAMPLES;
    let mut mix = Mix {
        left: vec![0.0; frames],
        right: vec![0.0; frames],
        send_left: vec![0.0; frames],
        send_right: vec![0.0; frames],
    };
    // the kick ducks the bass and the pad
    let mut duck = vec![1.0f32; frames];
    for bar in 0..BARS {
        let p = pattern(bar);
        for step in 0..STEPS {
            if p.kick & (1 << step) != 0 {
                let at = bar as usize * BAR_SAMPLES + step * STEP_SAMPLES;
                for i in 0..(RATE as usize / 4).min(frames - at) {
                    let dip = 1.0 - 0.7 * (-(i as f32) * DT * 11.0).exp();
                    duck[at + i] = duck[at + i].min(dip);
                }
            }
        }
    }
    let mut noise = Noise(0x0f0c_5eed);
    let mut previous_riser = 0.0;
    for bar in 0..BARS {
        let p = pattern(bar);
        let base = bar as usize * BAR_SAMPLES;
        let third = if p.minor { 3 } else { 4 };
        let tones = [0, third, 7, 12, 12 + third, 19, 24, 19];
        if p.pad > 0.0 {
            pad_bar(&mut mix, base, &p, &duck);
        }
        if p.riser > 0.0 {
            riser(&mut mix, base, &mut noise, previous_riser, p.riser);
        }
        previous_riser = p.riser;
        for step in 0..STEPS {
            let at = base + step * STEP_SAMPLES;
            let bit = 1u16 << step;
            if p.kick & bit != 0 {
                kick(&mut mix, at);
            }
            if p.snare & bit != 0 {
                // a roll's ghost notes sit under its backbeats
                let level = if BACKBEAT & bit != 0 { 1.0 } else { 0.55 };
                snare(&mut mix, at, &mut noise, level);
            }
            if p.open_hat & bit != 0 {
                hat(&mut mix, at, &mut noise, true);
            } else if p.hat & bit != 0 {
                hat(&mut mix, at, &mut noise, false);
            }
            let line = match p.bass {
                Bass::Off => None,
                Bass::Drive => Some((&DRIVE, 0.0)),
                Bass::Syncop => Some((&SYNCOP, 0.15)),
                // the filter opens through the acid part
                Bass::Acid => Some((
                    &ACID,
                    0.35 + 0.65 * (bar.saturating_sub(36) as f32 / 8.0).min(1.0),
                )),
            };
            if let Some((notes, acid)) = line
                && notes[step] != R
            {
                bass_note(
                    &mut mix,
                    at,
                    (p.root + i32::from(notes[step])) as f32,
                    acid,
                    &duck,
                );
            }
            match p.arp {
                Arp::Off => {}
                Arp::Up => arp_note(
                    &mut mix,
                    at,
                    (p.root + 36 + tones[step % 8]) as f32,
                    if step % 2 == 0 { -0.5 } else { 0.5 },
                ),
                Arp::High => arp_note(
                    &mut mix,
                    at,
                    (p.root + 48 + tones[7 - step % 8]) as f32,
                    if step % 2 == 0 { 0.5 } else { -0.5 },
                ),
            }
            if p.blip && step % 4 == 0 {
                blip(&mut mix, at, if step == 0 { 93.0 } else { 88.0 });
            }
            // the lead: eighths over a four-bar phrase
            if step % 2 == 0 && p.lead != Lead::Off {
                let (phrase, lift, chip) = match p.lead {
                    Lead::Slow => (&SLOW, 0, false),
                    Lead::Answer => (&ANSWER, 0, false),
                    Lead::Chip => (&THEME, 12, true),
                    _ => (&THEME, 0, false),
                };
                let slot = (bar as usize % 4) * 8 + step / 2;
                if phrase[slot] != 0 {
                    let held = phrase[slot + 1..]
                        .iter()
                        .take_while(|n| **n == 0)
                        .count()
                        .min(7);
                    lead_note(
                        &mut mix,
                        at,
                        f32::from(phrase[slot]) + lift as f32,
                        (held + 1) * 2,
                        chip,
                    );
                }
            }
        }
    }
    // a ping-pong echo, three sixteenths long
    let delay = STEP_SAMPLES * 3;
    for i in delay..frames {
        let (l, r) = (
            mix.send_right[i - delay] * 0.46,
            mix.send_left[i - delay] * 0.46,
        );
        mix.send_left[i] += l;
        mix.send_right[i] += r;
    }
    // the master: the echo mixed in, a soft clip, and the closing fade
    let fade = BAR_SAMPLES * 5 / 2;
    let mut samples = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let gain = if frames - i < fade {
            ((frames - i) as f32 / fade as f32).powi(2)
        } else {
            1.0
        };
        for (dry, wet) in [
            (mix.left[i], mix.send_left[i]),
            (mix.right[i], mix.send_right[i]),
        ] {
            samples.push(((dry + wet * 0.5) * 1.5).tanh() * gain);
        }
    }
    Track {
        rate: RATE,
        samples,
    }
}

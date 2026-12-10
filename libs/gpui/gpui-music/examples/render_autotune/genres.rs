//! The clips (then the dry and light-reverb pairs and the speech polish): vulpi's own lines untouched, hard-tuned,
//! gently tuned, tidied as speech, sung as an A minor hook with a third above, and a witch-house track with the sung
//! hook on top and the sine-wave chirp choir under it. Every pattern is written for this example; none is taken from a
//! song. (The module keeps the name `genres` because the shared contact sheet, render_genres/sheet.rs, reads
//! `crate::genres::Song`.)

use vulpine_gpui_audio_io::loudness;
use vulpine_gpui_music::chop::Chopper;
use vulpine_gpui_music::drum::{Clap808, Hat808, Kick808};
use vulpine_gpui_music::filter::Biquad;
use vulpine_gpui_music::fx::{Freeverb, FreeverbParams, Verb};
use vulpine_gpui_music::master::limit;
use vulpine_gpui_music::mix::{db_to_gain, Stereo};
use vulpine_gpui_music::patch::{midi_hz, render_note, DreadPad, DroneDark};
use vulpine_gpui_music::pitch::{cents, track, PitchParams};
use vulpine_gpui_music::rng::Rng;
use vulpine_gpui_music::sws::{self, Scale};
use vulpine_gpui_music::tune::{
    harmony, notes_per_syllable, tune, MelodyNote, Polish, TuneParams, Tuned,
};

use crate::voice::{resample, Voice};
use crate::RATE;

/// The master ceiling: -1 dBFS.
pub const CEILING: f32 = 0.891_250_9;

pub struct Song {
    pub name: &'static str,
    pub file: &'static str,
    pub bpm: f32,
    pub mix: Stereo,
    /// The integrated loudness the master must land in.
    pub lufs_bounds: (f32, f32),
    /// The vocal stems behind the pitch panel: where each sits in the clip (s) and its curves.
    pub vocals: Vec<Placed>,
}

/// One tuned (or dry) vocal placed in a clip.
pub struct Placed {
    pub at_s: f32,
    /// The input's pitch, the note it was pulled to and the pitch measured on the result, per 5 ms frame (0: none).
    pub input_hz: Vec<f32>,
    pub target_hz: Vec<f32>,
    pub measured_hz: Vec<f32>,
    pub hop_s: f32,
}

impl Placed {
    fn new(at_s: f32, t: &Tuned, rate: u32, measure: bool) -> Self {
        let measured = if measure {
            track(&t.audio, rate, &PitchParams::voice(rate))
                .frames
                .iter()
                .map(|f| if f.voiced { f.hz } else { 0.0 })
                .collect()
        } else {
            Vec::new()
        };
        Self {
            at_s,
            input_hz: t
                .track
                .frames
                .iter()
                .map(|f| if f.voiced { f.hz } else { 0.0 })
                .collect(),
            target_hz: t.target_hz.clone(),
            measured_hz: measured,
            hop_s: t.track.hop as f32 / t.track.rate as f32,
        }
    }
}

/// How close the measured pitch sits to the target (or, without a target, to the nearest C major note), over frames
/// where both are voiced: (frames, median |cents|, 90th percentile |cents|, share within 20 cents).
pub fn on_note(p: &Placed) -> (usize, f32, f32, f32) {
    let notes = Scale::Diatonic.notes_hz();
    let mut errs: Vec<f32> = p
        .measured_hz
        .iter()
        .zip(&p.target_hz)
        .filter(|(m, t)| **m > 0.0 && **t > 0.0)
        .map(|(m, t)| cents(*m, *t).abs())
        .collect();
    if p.target_hz.iter().all(|t| *t == 0.0) {
        errs = p
            .measured_hz
            .iter()
            .filter(|m| **m > 0.0)
            .map(|m| cents(*m, sws::quantize_hz(*m, &notes)).abs())
            .collect();
    }
    if errs.is_empty() {
        return (0, 0.0, 0.0, 0.0);
    }
    errs.sort_by(f32::total_cmp);
    let within = errs.iter().filter(|e| **e <= 20.0).count() as f32 / errs.len() as f32;
    (
        errs.len(),
        errs[errs.len() / 2],
        errs[errs.len() * 9 / 10],
        within,
    )
}

fn samples(secs: f32) -> usize {
    (secs * RATE as f32).round() as usize
}

/// Trims to `secs` with a 0.3 s fade, brings the integrated loudness to `target_lufs`, then limits at the ceiling.
fn master(mut mix: Stereo, secs: f32, target_lufs: f32) -> Stereo {
    let n = samples(secs);
    mix.left.resize(n, 0.0);
    mix.right.resize(n, 0.0);
    let fade = samples(0.3).min(n);
    for i in 0..fade {
        let g = i as f32 / fade as f32;
        mix.left[n - 1 - i] *= g;
        mix.right[n - 1 - i] *= g;
    }
    let lufs = loudness::integrated(&[&mix.left, &mix.right], RATE) as f32;
    if lufs.is_finite() {
        mix.scale(db_to_gain(target_lufs - lufs));
    }
    limit(&mut mix.left, &mut mix.right, RATE, 0.1, CEILING);
    mix
}

fn reverb(bus: &mut Stereo, room: f32, wet: f32) {
    Freeverb::with_params(
        RATE,
        FreeverbParams {
            room,
            damp: 0.35,
            wet,
            dry: 0.75,
            width: 1.0,
        },
    )
    .process(&mut bus.left, &mut bus.right);
}

/// The lighter reverb a listener can choose over dry: Freeverb at room 0.35, damp 0.5, wet 0.05 beside the full dry signal.
fn light_reverb(bus: &mut Stereo) {
    Freeverb::with_params(
        RATE,
        FreeverbParams {
            room: 0.35,
            damp: 0.5,
            wet: 0.05,
            dry: 1.0,
            width: 1.0,
        },
    )
    .process(&mut bus.left, &mut bus.right);
}

/// The A minor hook, a semitone list from A3, moved by octaves to sit nearest `voice_hz`.
fn hook_notes(voice_hz: f32) -> Vec<f32> {
    const HOOK: [f32; 12] = [
        57.0, 60.0, 64.0, 62.0, 60.0, 59.0, 57.0, 55.0, 57.0, 64.0, 62.0, 60.0,
    ];
    let mean = HOOK.iter().sum::<f32>() / HOOK.len() as f32;
    let voice_midi = 69.0 + 12.0 * (voice_hz / 440.0).log2();
    let shift = [-24.0, -12.0, 0.0, 12.0]
        .into_iter()
        .min_by(|a, b| {
            (mean + a - voice_midi)
                .abs()
                .total_cmp(&(mean + b - voice_midi).abs())
        })
        .unwrap_or(0.0);
    HOOK.iter().map(|m| midi_hz(m + shift)).collect()
}

/// The median f0 of a voice's voiced frames.
fn median_hz(x: &[f32], rate: u32) -> f32 {
    let mut v: Vec<f32> = track(x, rate, &PitchParams::voice(rate))
        .frames
        .iter()
        .filter(|f| f.voiced)
        .map(|f| f.hz)
        .collect();
    if v.is_empty() {
        return 200.0;
    }
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

/// What every clip is made from: the lines, their tunes and the hook's sung line, harmony and chirp choir.
pub struct Material {
    pub lines: Vec<Voice>,
    pub hard: Vec<Tuned>,
    pub gentle: Vec<Tuned>,
    /// The lines tidied as speech (no notes): steady (smoothed hard), and lively.
    pub steady: Vec<Tuned>,
    pub lively: Vec<Tuned>,
    /// The hook line (the last one) sung on the A minor hook, and its third above.
    pub sung: Tuned,
    pub third: Tuned,
    /// The four-sine pentatonic choir of the hook line, at the render rate.
    pub chirps: Vec<f32>,
    pub hook_rate: u32,
    pub voice_hz: f32,
}

impl Material {
    pub fn new(lines: Vec<Voice>) -> Self {
        let hard = lines
            .iter()
            .map(|v| tune(&v.samples, v.rate, &TuneParams::hard(Scale::Diatonic)))
            .collect();
        let gentle = lines
            .iter()
            .map(|v| tune(&v.samples, v.rate, &TuneParams::gentle(Scale::Diatonic)))
            .collect();
        let speech = |p: Polish| -> Vec<Tuned> {
            lines
                .iter()
                .map(|v| tune(&v.samples, v.rate, &TuneParams::speech(p)))
                .collect()
        };
        let (steady, lively) = (speech(Polish::steady()), speech(Polish::lively()));
        let hook = lines.last().expect("at least one line");
        let voice_hz = median_hz(&hook.samples, hook.rate);
        let notes = hook_notes(voice_hz);
        let tr = track(&hook.samples, hook.rate, &PitchParams::voice(hook.rate));
        let params = TuneParams::melody(notes_per_syllable(&tr, &notes, 0.06));
        let sung = tune(&hook.samples, hook.rate, &params);
        let third = harmony(&hook.samples, hook.rate, &params, Scale::Diatonic, 2);
        let mut t = sws::analyse(&hook.samples, hook.rate, 4);
        t.quantize(Scale::Pentatonic);
        let chirps = sws::synthesize(&t, RATE, f32::sin, Some(sws::rms(&hook.samples)));
        Self {
            hook_rate: hook.rate,
            lines,
            hard,
            gentle,
            steady,
            lively,
            sung,
            third,
            chirps,
            voice_hz,
        }
    }
}

/// The lines one after another, 0.6 s apart, centred, with their pitch curves; dry, or with the light reverb.
fn lineup<'a>(
    name: &'static str,
    file: &'static str,
    m: &'a Material,
    wet: bool,
    pick: impl Fn(usize) -> (Vec<f32>, Option<&'a Tuned>),
) -> Song {
    let gap = 0.6f32;
    let mut bus = Stereo::new(RATE, 0);
    let mut vocals = Vec::new();
    let mut at = 0.4f32;
    for (k, v) in m.lines.iter().enumerate() {
        let (audio, tuned) = pick(k);
        let up = resample(&audio, v.rate, RATE);
        bus.add(samples(at), &up, 1.0, 0.0);
        let placed = match tuned {
            Some(t) => Placed::new(at, t, v.rate, true),
            None => {
                // the dry line: its own track, no target; measured is the input itself
                let tr = track(&v.samples, v.rate, &PitchParams::voice(v.rate));
                let hz: Vec<f32> = tr
                    .frames
                    .iter()
                    .map(|f| if f.voiced { f.hz } else { 0.0 })
                    .collect();
                Placed {
                    at_s: at,
                    input_hz: hz.clone(),
                    target_hz: vec![0.0; hz.len()],
                    measured_hz: hz,
                    hop_s: tr.hop as f32 / v.rate as f32,
                }
            }
        };
        vocals.push(placed);
        at += up.len() as f32 / RATE as f32 + gap;
    }
    let secs = at + 0.4;
    if wet {
        light_reverb(&mut bus);
    }
    Song {
        name,
        file,
        bpm: 0.0,
        mix: master(bus, secs, -16.0),
        lufs_bounds: (-19.0, -13.0),
        vocals,
    }
}

/// (a) The lines as vulpi said them: no tune, no reverb.
pub fn dry(m: &Material) -> Song {
    lineup("lines untouched", "autotune-a-lines.wav", m, false, |k| {
        (m.lines[k].samples.clone(), None)
    })
}

/// (b) Retune 0 onto A minor: the hard snap, stepped glides; dry, or with the light reverb.
pub fn hard(m: &Material, wet: bool) -> Song {
    let (name, file) = if wet {
        ("hard tune, light reverb", "autotune-b-hard-tune-reverb.wav")
    } else {
        ("hard tune, dry", "autotune-b-hard-tune-dry.wav")
    };
    lineup(name, file, m, wet, |k| {
        (m.hard[k].audio.clone(), Some(&m.hard[k]))
    })
}

/// (c) A 120 ms retune with a little drift: corrected, still speech; dry, or with the light reverb.
pub fn gentle(m: &Material, wet: bool) -> Song {
    let (name, file) = if wet {
        (
            "gentle tune, light reverb",
            "autotune-c-gentle-tune-reverb.wav",
        )
    } else {
        ("gentle tune, dry", "autotune-c-gentle-tune-dry.wav")
    };
    lineup(name, file, m, wet, |k| {
        (m.gentle[k].audio.clone(), Some(&m.gentle[k]))
    })
}

/// (f, g) The lines tidied as speech, no notes: steady, and lively. Dry.
pub fn speech(m: &Material, lively: bool) -> Song {
    if lively {
        lineup(
            "speech polish, lively",
            "autotune-g-polish-lively.wav",
            m,
            false,
            |k| (m.lively[k].audio.clone(), Some(&m.lively[k])),
        )
    } else {
        lineup(
            "speech polish, steady",
            "autotune-f-polish-steady.wav",
            m,
            false,
            |k| (m.steady[k].audio.clone(), Some(&m.steady[k])),
        )
    }
}

/// (d) The hook line sung syllable by syllable on the A minor hook, a third above it a little lower and wider; dry,
/// or with the light reverb.
pub fn sung(m: &Material, wet: bool) -> Song {
    let lead = resample(&m.sung.audio, m.hook_rate, RATE);
    let third = resample(&m.third.audio, m.hook_rate, RATE);
    let at = 0.4f32;
    let secs = at + lead.len() as f32 / RATE as f32 + 1.2;
    let mut bus = Stereo::new(RATE, samples(secs));
    bus.add(samples(at), &lead, 1.0, 0.0);
    bus.add(samples(at), &third, 0.5, -0.35);
    bus.add(samples(at + 0.012), &third, 0.35, 0.35);
    if wet {
        light_reverb(&mut bus);
    }
    let (name, file) = if wet {
        ("sung hook, light reverb", "autotune-d-sung-hook-reverb.wav")
    } else {
        ("sung hook, dry", "autotune-d-sung-hook-dry.wav")
    };
    Song {
        name,
        file,
        bpm: 0.0,
        mix: master(bus, secs, -16.0),
        lufs_bounds: (-19.0, -13.0),
        vocals: vec![Placed::new(at, &m.sung, m.hook_rate, true)],
    }
}

/// Plays `x` at `speed` (below 1: slower and lower) by linear interpolation.
fn slow(x: &[f32], speed: f32) -> Vec<f32> {
    let n = (x.len() as f32 / speed) as usize;
    (0..n)
        .map(|i| {
            let p = i as f32 * speed;
            let j = p as usize;
            let a = x.get(j).copied().unwrap_or(0.0);
            let b = x.get(j + 1).copied().unwrap_or(0.0);
            a + (b - a) * (p - j as f32)
        })
        .collect()
}

/// (e) Witch house, 70 BPM in A minor: the sung hook (with its third) is the hook in bars 3 and 7, the second time an
/// octave lower through the same PSOLA; the chirp choir of the same line runs underneath as texture; the hard-tuned
/// short lines answer between; dread-pad chords, a dark drone, a slowed 808, chops of the line.
pub fn witch_house(m: &Material) -> Song {
    let bpm = 70.0f32;
    let beat = 60.0 / bpm;
    let at = |b: f32| samples(b * beat);
    let secs = 32.0 * beat + 3.0;
    let n = samples(secs);
    let mut room = Stereo::new(RATE, n);
    let mut dry = Stereo::new(RATE, n);
    let mut vox = Stereo::new(RATE, n);
    let mut tex = Stereo::new(RATE, n);
    let chords = [
        [57.0, 60.0, 64.0],
        [53.0, 57.0, 60.0],
        [50.0, 53.0, 57.0],
        [52.0, 55.0, 59.0],
    ];
    for (k, chord) in chords.iter().enumerate() {
        for (note, pan) in chord.iter().zip([-0.4, 0.0, 0.4]) {
            let pad = render_note(
                &DreadPad::default(),
                midi_hz(*note - 12.0),
                8.0 * beat,
                1.0,
                RATE,
            );
            room.add(at(k as f32 * 8.0), &pad, 0.3, pan);
        }
    }
    let drone = render_note(&DroneDark::default(), midi_hz(33.0), 0.0, secs, RATE);
    dry.add(0, &drone, 0.8, 0.0);
    // the hook: the sung line and its third; the second time an octave down
    let lead = resample(&m.sung.audio, m.hook_rate, RATE);
    let third = resample(&m.third.audio, m.hook_rate, RATE);
    let low_params = TuneParams::melody(
        notes_of(&m.sung)
            .into_iter()
            .map(|mut n| {
                n.hz *= 0.5;
                n
            })
            .collect(),
    );
    let hook_voice = m.lines.last().expect("a hook line");
    let low = tune(&hook_voice.samples, hook_voice.rate, &low_params);
    let low = resample(&low.audio, m.hook_rate, RATE);
    let mut vocals = Vec::new();
    for (b, lead, gain) in [(8.0f32, &lead, 1.0f32), (24.0, &low, 1.1)] {
        vox.add(at(b), lead, gain, 0.0);
        vox.add(at(b), &third, 0.42 * gain, -0.4);
        vox.add(at(b) + samples(0.015), &third, 0.3 * gain, 0.4);
    }
    vocals.push(Placed::new(8.0 * beat, &m.sung, m.hook_rate, true));
    // the chirp choir under everything from bar 2, low, wide, slowed half the time
    let chirps_slow = slow(&m.chirps, 0.8);
    for (b, c, pan) in [
        (4.0f32, &m.chirps, -0.6f32),
        (12.0, &chirps_slow, 0.6),
        (20.0, &m.chirps, 0.6),
        (28.0, &chirps_slow, -0.6),
    ] {
        tex.add(at(b), c, 0.32, pan);
    }
    // the short lines, hard-tuned, answering at the ends of bars 4 and 8 and in the breaks
    let answers: Vec<Vec<f32>> = m
        .hard
        .iter()
        .take(m.hard.len().saturating_sub(1))
        .zip(&m.lines)
        .map(|(t, v)| resample(&t.audio, v.rate, RATE))
        .collect();
    for (k, b) in [2.0f32, 14.0, 18.0, 30.0].iter().enumerate() {
        if let Some(a) = answers.get(k % answers.len().max(1)) {
            vox.add(at(*b), a, 0.7, if k % 2 == 0 { 0.3 } else { -0.3 });
        }
    }
    // chops of the sung line, screwed, under a sweeping low-pass
    let screwed = slow(&lead, 0.8);
    let step = at(0.25);
    let mut rng = Rng::new(70);
    let loud: Vec<usize> = screwed
        .chunks(samples(0.02))
        .enumerate()
        .filter(|(_, c)| sws::rms(c) > 0.05)
        .map(|(k, _)| k * samples(0.02))
        .collect();
    let pattern = "x.x.xx.x..x.x.xxx..x.x.xx.x..xx.";
    let steps: Vec<Option<usize>> = (0..32)
        .map(|k| {
            let pick = if loud.is_empty() {
                0
            } else {
                loud[(rng.unit() * loud.len() as f32) as usize % loud.len()]
            };
            (pattern.as_bytes()[k % pattern.len()] == b'x').then_some(pick)
        })
        .collect();
    let mut chopped = Chopper::default().render(&screwed, &steps, step);
    let mut lp = Biquad::rlpf(900.0, 0.5, RATE as f32);
    let len = chopped.len();
    for (i, v) in chopped.iter_mut().enumerate() {
        if i % 64 == 0 {
            let sweep = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / len as f32).cos();
            lp.set_rlpf(600.0 + 2_400.0 * sweep, 0.45, RATE as f32);
        }
        *v = lp.tick(*v);
    }
    let mut chop_bus = Stereo::new(RATE, n);
    for (b, pan) in [(16.0f32, 0.3f32), (20.0, -0.3)] {
        chop_bus.add(at(b), &chopped, 0.45, pan);
    }
    // drums
    let kick = slow(
        &Kick808 {
            length_s: 0.7,
            base_hz: 45.0,
            sweep_hz: 80.0,
            sub_hz: 36.0,
            ..Kick808::default()
        }
        .render(RATE),
        0.8,
    );
    let clap = slow(&Clap808::default().render(RATE), 0.7);
    let hat = Hat808 {
        decay: 0.3,
        sizzle: 0.4,
        ..Hat808::default()
    }
    .render(RATE);
    let mut claps = Stereo::new(RATE, n);
    for bar in 1..8 {
        let b0 = bar as f32 * 4.0;
        for b in [0.0, 1.5] {
            dry.add(at(b0 + b), &kick, 1.0, 0.0);
        }
        claps.add(at(b0 + 2.0), &clap, 0.8, 0.0);
        if bar >= 2 {
            for e in 0..8 {
                let pan = if e % 2 == 0 { -0.25 } else { 0.25 };
                dry.add(at(b0 + e as f32 * 0.5), &hat, 0.09, pan);
            }
        }
    }
    reverb(&mut room, 0.92, 0.45);
    reverb(&mut tex, 0.9, 0.5);
    reverb(&mut vox, 0.84, 0.28);
    for bus in [&mut claps, &mut chop_bus] {
        let mut verb = Verb::new(RATE);
        verb.time = 0.8;
        verb.mix = 0.45;
        verb.process(&mut bus.left, &mut bus.right);
    }
    let mut mix = dry;
    mix.add_stereo(0, &room, 0.9);
    mix.add_stereo(0, &tex, 0.8);
    mix.add_stereo(0, &chop_bus, 0.7);
    mix.add_stereo(0, &claps, 0.7);
    mix.add_stereo(0, &vox, 1.0);
    Song {
        name: "witch house sung hook",
        file: "autotune-e-witch-house-70.wav",
        bpm,
        mix: master(mix, secs, -13.0),
        lufs_bounds: (-16.0, -10.0),
        vocals,
    }
}

/// The melody a sung line was pinned to, read back from its per-frame targets: one note per run of equal targets.
fn notes_of(t: &Tuned) -> Vec<MelodyNote> {
    let hop_s = t.track.hop as f32 / t.track.rate as f32;
    let mut notes: Vec<MelodyNote> = Vec::new();
    for (i, hz) in t.target_hz.iter().enumerate() {
        if *hz <= 0.0 {
            continue;
        }
        let time = i as f32 * hop_s;
        match notes.last_mut() {
            Some(n) if n.hz == *hz && time - (n.start_s + n.secs) < 2.0 * hop_s => {
                n.secs = time - n.start_s + hop_s
            }
            _ => notes.push(MelodyNote {
                start_s: time,
                secs: hop_s,
                hz: *hz,
            }),
        }
    }
    notes
}

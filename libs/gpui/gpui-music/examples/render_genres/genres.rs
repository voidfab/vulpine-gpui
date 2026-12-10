//! The four genres, eight bars each. Every pattern here is written for this example; none is taken from a song.

use vulpine_gpui_audio_io::loudness;
use vulpine_gpui_music::drum::{Clap808, Hat808, Kick808, Kick909};
use vulpine_gpui_music::env::asr;
use vulpine_gpui_music::fx::{Freeverb, FreeverbParams, Verb};
use vulpine_gpui_music::master::limit;
use vulpine_gpui_music::mix::{db_to_gain, Stereo};
use vulpine_gpui_music::osc::Pulse;
use vulpine_gpui_music::patch::{
    midi_hz, render_note, ChipLead, DarkAmbience, DreadPad, DroneDark, DubstepWobble, Growl, Patch,
    Reese, SubBass, SupersawPad, Wobble,
};

use crate::RATE;

/// The master ceiling: -1 dBFS.
pub const CEILING: f32 = 0.891_250_9;

pub struct Song {
    pub name: &'static str,
    pub file: &'static str,
    pub bpm: f32,
    pub bars: u32,
    pub mix: Stereo,
    /// The integrated loudness the master must land in.
    pub lufs_bounds: (f32, f32),
}

fn samples(secs: f32) -> usize {
    (secs * RATE as f32).round() as usize
}

/// Beats to seconds and sample offsets at one tempo.
struct Grid {
    beat_s: f32,
}

impl Grid {
    fn new(bpm: f32) -> Self {
        Self { beat_s: 60.0 / bpm }
    }
    fn secs(&self, beats: f32) -> f32 {
        beats * self.beat_s
    }
    fn at(&self, beat: f32) -> usize {
        samples(self.secs(beat))
    }
    fn note(&self, patch: &dyn Patch, midi: f32, beats: f32, tail_s: f32) -> Vec<f32> {
        render_note(patch, midi_hz(midi), self.secs(beats), tail_s, RATE)
    }
}

/// Plays `x` at `speed` (below 1: slower and lower, the screwed-tape move), by linear interpolation.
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

/// The chip-tune arpeggio: one pulse voice stepping through `notes` every `step_s`.
fn arp(notes: &[f32], secs: f32, step_s: f32) -> Vec<f32> {
    let mut pulse = Pulse::new(0.0);
    let r = RATE as f32;
    (0..samples(secs))
        .map(|i| {
            let t = i as f32 / r;
            let k = (t / step_s) as usize % notes.len();
            pulse.tick(midi_hz(notes[k]), 0.125, r) * asr(0.002, 0.02, secs - 0.02, t)
        })
        .collect()
}

fn reverb(bus: &mut Stereo, params: FreeverbParams) {
    Freeverb::with_params(RATE, params).process(&mut bus.left, &mut bus.right);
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

/// Dubstep, 140 BPM played half-time in F minor: kick on one, clap on three, wobble bars, then the Sonic Pi wobble,
/// then a reese with growl stabs, a sub under all of it.
pub fn dubstep() -> Song {
    let bpm = 140.0;
    let g = Grid::new(bpm);
    let mut mix = Stereo::new(RATE, 0);
    let kick = Kick808 {
        click_level: 0.35,
        ..Kick808::default()
    }
    .render(RATE);
    let clap = Clap808::default().render(RATE);
    let hat = Hat808 {
        decay: 0.2,
        sizzle: 0.7,
        ..Hat808::default()
    }
    .render(RATE);
    let open = Hat808 {
        open: true,
        decay: 0.15,
        sizzle: 0.7,
        ..Hat808::default()
    }
    .render(RATE);
    let roots = [29.0, 29.0, 32.0, 27.0, 29.0, 29.0, 25.0, 24.0];
    let sub = SubBass::default();
    let per_beat = bpm / 60.0;
    for (bar, root) in roots.iter().copied().enumerate() {
        let b0 = bar as f32 * 4.0;
        mix.add(g.at(b0), &kick, 1.0, 0.0);
        if bar % 2 == 1 {
            mix.add(g.at(b0 + 2.75), &kick, 0.7, 0.0);
        }
        mix.add(g.at(b0 + 2.0), &clap, 0.8, 0.0);
        for e in 0..8 {
            let beat = b0 + e as f32 * 0.5;
            if e == 7 {
                mix.add(g.at(beat), &open, 0.16, 0.3);
            } else {
                mix.add(g.at(beat), &hat, if e % 2 == 0 { 0.2 } else { 0.12 }, -0.3);
            }
        }
        mix.add(g.at(b0), &g.note(&sub, root, 4.0, 0.05), 0.45, 0.0);
        match bar {
            0..=3 => {
                // (start beat, beats, LFO cycles per beat, octave)
                for (start, len, div, up) in [
                    (0.0, 1.5, 2.0, 0.0),
                    (1.5, 0.5, 6.0, 12.0),
                    (2.0, 2.0, 3.0, 0.0),
                ] {
                    let up = if bar % 2 == 1 { up } else { 0.0 };
                    let wob = DubstepWobble {
                        rate_hz: per_beat * div,
                        ..DubstepWobble::default()
                    };
                    mix.add(
                        g.at(b0 + start),
                        &g.note(&wob, root + up, len, 0.1),
                        0.8,
                        0.0,
                    );
                }
            }
            4 | 5 => {
                for (start, period) in [(0.0, 1.0), (2.0, 1.0 / 3.0)] {
                    let wob = Wobble {
                        period_s: g.secs(period),
                        ..Wobble::default()
                    };
                    mix.add(
                        g.at(b0 + start),
                        &g.note(&wob, root + 12.0, 2.0, 0.1),
                        0.9,
                        0.0,
                    );
                }
            }
            _ => {
                mix.add(
                    g.at(b0),
                    &g.note(&Reese::default(), root + 12.0, 4.0, 0.15),
                    0.8,
                    0.0,
                );
                for (start, len, pan) in [(1.5, 0.5, -0.4), (3.0, 0.75, 0.4)] {
                    mix.add(
                        g.at(b0 + start),
                        &g.note(&Growl::default(), root + 24.0, len, 0.1),
                        0.45,
                        pan,
                    );
                }
            }
        }
    }
    let secs = g.secs(32.0) + 0.6;
    Song {
        name: "dubstep",
        file: "genres-dubstep-140.wav",
        bpm,
        bars: 8,
        mix: master(mix, secs, -10.0),
        lufs_bounds: (-13.0, -7.0),
    }
}

/// Witch house, 70 BPM in C minor: dread-pad chords and a dark drone in a big room, a slowed 808 and clap, hats with
/// triplet rolls, a slow pad melody in the second half.
pub fn witch_house() -> Song {
    let bpm = 70.0;
    let g = Grid::new(bpm);
    let secs = g.secs(32.0) + 3.0;
    let mut room = Stereo::new(RATE, samples(secs));
    let mut dry = Stereo::new(RATE, samples(secs));
    let chords = [
        [48.0, 51.0, 55.0],
        [44.0, 48.0, 51.0],
        [41.0, 44.0, 48.0],
        [43.0, 46.0, 50.0],
    ];
    let pad = DreadPad::default();
    for (k, chord) in chords.iter().enumerate() {
        for (note, pan) in chord.iter().zip([-0.4, 0.0, 0.4]) {
            room.add(
                g.at(k as f32 * 8.0),
                &g.note(&pad, *note, 8.0, 1.0),
                0.35,
                pan,
            );
        }
    }
    let melody = [
        (16.0, 67.0, 2.0),
        (18.0, 63.0, 2.0),
        (20.0, 60.0, 4.0),
        (24.0, 62.0, 2.0),
        (26.0, 63.0, 2.0),
        (28.0, 67.0, 4.0),
    ];
    for (beat, note, len) in melody {
        room.add(g.at(beat), &g.note(&pad, note, len, 0.8), 0.18, 0.2);
    }
    let drone = render_note(&DroneDark::default(), midi_hz(36.0), 0.0, secs, RATE);
    dry.add(0, &drone, 0.9, 0.0);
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
    let mut claps = Stereo::new(RATE, samples(secs));
    for bar in 0..8 {
        let b0 = bar as f32 * 4.0;
        for beat in [0.0, 1.5] {
            dry.add(g.at(b0 + beat), &kick, 1.0, 0.0);
        }
        if bar % 2 == 1 {
            dry.add(g.at(b0 + 3.25), &kick, 0.8, 0.0);
        }
        claps.add(g.at(b0 + 2.0), &clap, 0.9, 0.0);
        for e in 0..8 {
            let beat = b0 + e as f32 * 0.5;
            if bar % 2 == 1 && e >= 6 {
                // the last beat of an odd bar is the roll below
                continue;
            }
            dry.add(g.at(beat), &hat, 0.1, if e % 2 == 0 { -0.25 } else { 0.25 });
        }
        if bar % 2 == 1 {
            // the roll: twelfths of the last beat, fading
            for k in 0..12 {
                let gain = 0.12 * (1.0 - k as f32 / 14.0);
                dry.add(
                    g.at(b0 + 3.0 + k as f32 / 12.0),
                    &hat,
                    gain,
                    -0.25 + 0.5 * (k % 2) as f32,
                );
            }
        }
    }
    reverb(
        &mut room,
        FreeverbParams {
            room: 0.92,
            damp: 0.4,
            wet: 0.45,
            dry: 0.55,
            width: 1.0,
        },
    );
    let mut verb = Verb::new(RATE);
    verb.time = 0.85;
    verb.mix = 0.5;
    verb.process(&mut claps.left, &mut claps.right);
    let mut mix = dry;
    mix.add_stereo(0, &room, 1.0);
    mix.add_stereo(0, &claps, 0.8);
    Song {
        name: "witch house",
        file: "genres-witch-house-70.wav",
        bpm,
        bars: 8,
        mix: master(mix, secs, -13.0),
        lufs_bounds: (-16.0, -10.0),
    }
}

/// Dark ambient, no drums: Sonic Pi's dark ambience on long notes in D minor that overlap, two high rings, all in a
/// Freeverb hall. Eight bars at a nominal 60 BPM.
pub fn dark_ambient() -> Song {
    let bpm = 60.0;
    let g = Grid::new(bpm);
    let secs = g.secs(32.0) + 4.0;
    let mut hall = Stereo::new(RATE, samples(secs));
    // (start s, note, gate s, pan, seed, cutoff, gain)
    let voices = [
        (0.0, 38.0, 11.0, -0.35, 11, 100.0, 1.0),
        (6.0, 33.0, 11.0, 0.35, 12, 96.0, 1.0),
        (13.0, 41.0, 10.0, -0.2, 13, 104.0, 0.9),
        (19.0, 34.0, 10.0, 0.25, 14, 98.0, 1.0),
        (25.0, 38.0, 6.0, 0.0, 15, 92.0, 1.0),
        (8.0, 74.0, 6.0, 0.6, 21, 112.0, 0.25),
        (20.0, 69.0, 7.0, -0.6, 22, 112.0, 0.25),
    ];
    for (start, note, gate, pan, seed, cutoff, gain) in voices {
        let voice = DarkAmbience {
            attack_s: 2.5,
            release_s: 3.0,
            cutoff,
            seed,
            ..DarkAmbience::default()
        };
        hall.add(
            samples(start),
            &render_note(&voice, midi_hz(note), gate, 3.0, RATE),
            gain,
            pan,
        );
    }
    reverb(
        &mut hall,
        FreeverbParams {
            room: 0.95,
            damp: 0.6,
            wet: 0.5,
            dry: 0.7,
            width: 1.0,
        },
    );
    Song {
        name: "dark ambient",
        file: "genres-dark-ambient.wav",
        bpm,
        bars: 8,
        mix: master(hall, secs, -18.0),
        lufs_bounds: (-22.0, -15.0),
    }
}

/// Chip / demoscene, 150 BPM in A minor: a pulse lead with an echo, a 50 Hz arpeggio of each chord, an octave-
/// jumping pulse bass, the 909 kick on every beat, and a supersaw pad in the second half.
pub fn chip() -> Song {
    let bpm = 150.0;
    let g = Grid::new(bpm);
    let secs = g.secs(32.0) + 1.0;
    let mut mix = Stereo::new(RATE, samples(secs));
    let chords = [
        [57.0, 60.0, 64.0],
        [53.0, 57.0, 60.0],
        [48.0, 52.0, 55.0],
        [55.0, 59.0, 62.0],
        [57.0, 60.0, 64.0],
        [53.0, 57.0, 60.0],
        [55.0, 59.0, 62.0],
        [52.0, 56.0, 59.0],
    ];
    let kick = Kick909::default().render(RATE);
    let hat = Hat808 {
        decay: 0.15,
        sizzle: 0.9,
        ..Hat808::default()
    }
    .render(RATE);
    let clap = Clap808::default().render(RATE);
    let bass = ChipLead {
        duty: 0.5,
        vibrato_semis: 0.0,
        ..ChipLead::default()
    };
    let pad = SupersawPad::default();
    for (bar, chord) in chords.iter().enumerate() {
        let b0 = bar as f32 * 4.0;
        for beat in 0..4 {
            let at = b0 + beat as f32;
            mix.add(g.at(at), &kick, 0.9, 0.0);
            mix.add(g.at(at + 0.5), &hat, 0.15, 0.35);
            if beat % 2 == 1 {
                mix.add(g.at(at), &clap, 0.35, -0.1);
            }
        }
        let tones: Vec<f32> = chord.iter().map(|n| n + 12.0).collect();
        mix.add(g.at(b0), &arp(&tones, g.secs(4.0), 0.02), 0.16, 0.25);
        for e in 0..8 {
            let note = chord[0] - 24.0 + if e % 2 == 1 { 12.0 } else { 0.0 };
            mix.add(
                g.at(b0 + e as f32 * 0.5),
                &g.note(&bass, note, 0.35, 0.05),
                0.6,
                0.0,
            );
        }
        if bar >= 4 {
            for (note, pan) in chord.iter().zip([-0.5, 0.0, 0.5]) {
                mix.add(g.at(b0), &g.note(&pad, *note, 4.0, 0.3), 0.12, pan);
            }
        }
    }
    // (beat, note, beats): two four-bar phrases
    let first = [
        (0.0, 76.0, 1.0),
        (1.0, 72.0, 0.5),
        (1.5, 74.0, 0.5),
        (2.0, 76.0, 1.0),
        (3.0, 79.0, 1.0),
        (4.0, 77.0, 1.5),
        (5.5, 76.0, 0.5),
        (6.0, 74.0, 1.0),
        (7.0, 72.0, 1.0),
        (8.0, 72.0, 1.0),
        (9.0, 74.0, 0.5),
        (9.5, 76.0, 0.5),
        (10.0, 79.0, 1.5),
        (11.5, 81.0, 0.5),
        (12.0, 79.0, 1.0),
        (13.0, 77.0, 0.5),
        (13.5, 76.0, 0.5),
        (14.0, 74.0, 2.0),
    ];
    let second = [
        (16.0, 81.0, 1.0),
        (17.0, 79.0, 0.5),
        (17.5, 77.0, 0.5),
        (18.0, 76.0, 1.5),
        (19.5, 72.0, 0.5),
        (20.0, 77.0, 1.0),
        (21.0, 76.0, 0.5),
        (21.5, 74.0, 0.5),
        (22.0, 72.0, 2.0),
        (24.0, 74.0, 1.0),
        (25.0, 76.0, 1.0),
        (26.0, 79.0, 1.0),
        (27.0, 83.0, 1.0),
        (28.0, 80.0, 2.0),
        (30.0, 76.0, 2.0),
    ];
    let lead = ChipLead::default();
    for (beat, note, len) in first.iter().chain(&second) {
        let voice = g.note(&lead, *note, len * 0.9, 0.05);
        mix.add(g.at(*beat), &voice, 0.5, -0.1);
        mix.add(g.at(beat + 0.75), &voice, 0.18, 0.5);
    }
    Song {
        name: "chip",
        file: "genres-chip-150.wav",
        bpm,
        bars: 8,
        mix: master(mix, secs, -12.0),
        lufs_bounds: (-15.0, -9.0),
    }
}

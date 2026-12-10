//! The voice-texture tracks. Every pattern here is written for this example; none is taken from a song.

use vulpine_gpui_audio_io::loudness;
use vulpine_gpui_music::chop::Chopper;
use vulpine_gpui_music::drum::{Clap808, Hat808, Kick808};
use vulpine_gpui_music::filter::Biquad;
use vulpine_gpui_music::fx::{Freeverb, FreeverbParams, Verb};
use vulpine_gpui_music::master::limit;
use vulpine_gpui_music::mix::{db_to_gain, Stereo};
use vulpine_gpui_music::osc::Supersaw;
use vulpine_gpui_music::patch::{midi_hz, render_note, DreadPad, DroneDark};
use vulpine_gpui_music::rng::Rng;
use vulpine_gpui_music::sws::{self, Scale, Tracks};
use vulpine_gpui_music::vowel::{Vowel, VowelFilter};

use crate::voice::{resample, Voice};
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

/// What every track is made from: the line at the render rate, its formant tracks snapped to the pentatonic scale
/// (C major pentatonic: the notes of A minor pentatonic, the key of the tracks) and the choir they sing.
pub struct Material {
    /// The line itself at the render rate.
    pub line: Vec<f32>,
    /// The four-sine pentatonic choir at the render rate.
    pub choir: Vec<f32>,
    pub tracks: Tracks,
    pub line_rms: f32,
}

impl Material {
    pub fn new(voice: &Voice) -> Self {
        let mut tracks = sws::analyse(&voice.samples, voice.rate, 4);
        tracks.quantize(Scale::Pentatonic);
        let line_rms = sws::rms(&voice.samples);
        let choir = sws::synthesize(&tracks, RATE, f32::sin, Some(line_rms));
        Self {
            line: resample(&voice.samples, voice.rate, RATE),
            choir,
            tracks,
            line_rms,
        }
    }

    /// The tracks moved by `semitones` (and deepened by `depth` octaves), sung with `wave`.
    fn sing(&self, semitones: f32, depth: f32, wave: fn(f32) -> f32) -> Vec<f32> {
        let mut t = self.tracks.clone();
        t.transpose(semitones);
        if depth > 0.0 {
            t.add_depth(depth);
        }
        sws::synthesize(&t, RATE, wave, Some(self.line_rms))
    }
}

/// A soft triangle from the phase in radians: a breathier choir than the sine.
fn triangle(phase: f32) -> f32 {
    let p = phase / std::f32::consts::TAU;
    1.0 - 4.0 * (p - (p + 0.5).floor()).abs()
}

/// The reversed tail of `x`, `secs` long, swelling in: the rush before a hook.
fn reverse_swell(x: &[f32], secs: f32) -> Vec<f32> {
    let n = samples(secs).min(x.len());
    let mut tail: Vec<f32> = x[x.len() - n..].iter().rev().copied().collect();
    for (i, v) in tail.iter_mut().enumerate() {
        *v *= (i as f32 / n as f32).powi(2);
    }
    tail
}

/// Start points worth chopping: the onsets of the line's loud 20 ms frames, `count` of them, picked by `seed`.
fn chop_points(line: &[f32], count: usize, seed: u64) -> Vec<usize> {
    let frame = samples(0.02);
    let energy: Vec<f32> = line.chunks(frame).map(sws::rms).collect();
    let loud = energy.iter().fold(0.0f32, |m, v| m.max(*v)) * 0.35;
    let mut onsets: Vec<usize> = energy
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0] < loud && w[1] >= loud)
        .map(|(k, _)| (k + 1) * frame)
        .collect();
    if onsets.is_empty() {
        onsets.push(0);
    }
    let mut rng = Rng::new(seed);
    (0..count)
        .map(|_| onsets[(rng.unit() * onsets.len() as f32) as usize % onsets.len()])
        .collect()
}

/// `bars` of 16th-note chops of `source`: `pattern` marks the steps that play, each from one of `points` by `seed`.
fn chops(
    source: &[f32],
    points: &[usize],
    pattern: &str,
    bars: usize,
    step: usize,
    seed: u64,
) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let hits: Vec<bool> = pattern
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c == 'x')
        .collect();
    let steps: Vec<Option<usize>> = (0..bars * 16)
        .map(|k| {
            let pick = points[(rng.unit() * points.len() as f32) as usize % points.len()];
            hits[k % hits.len()].then_some(pick)
        })
        .collect();
    Chopper::default().render(source, &steps, step)
}

/// Witch house, 70 BPM in A minor: the line sung as a four-sine pentatonic choir is the hook (bars 3 and 7, the
/// second time an octave down and deepened), each entry rushed in by the choir reversed; 16th-note chops of the
/// line slowed to 0.8 under a sweeping low-pass, dread-pad chords and a dark drone in a big room, a slowed 808.
pub fn witch_house(m: &Material) -> Song {
    let bpm = 70.0;
    let g = Grid::new(bpm);
    let secs = g.secs(32.0) + 3.0;
    let mut room = Stereo::new(RATE, samples(secs));
    let mut dry = Stereo::new(RATE, samples(secs));
    let mut choir_bus = Stereo::new(RATE, samples(secs));
    let chords = [
        [57.0, 60.0, 64.0],
        [53.0, 57.0, 60.0],
        [50.0, 53.0, 57.0],
        [52.0, 55.0, 59.0],
    ];
    let pad = DreadPad::default();
    for (k, chord) in chords.iter().enumerate() {
        for (note, pan) in chord.iter().zip([-0.4, 0.0, 0.4]) {
            let n = render_note(&pad, midi_hz(*note - 12.0), g.secs(8.0), 1.0, RATE);
            room.add(g.at(k as f32 * 8.0), &n, 0.3, pan);
        }
    }
    let drone = render_note(&DroneDark::default(), midi_hz(33.0), 0.0, secs, RATE);
    dry.add(0, &drone, 0.8, 0.0);
    // the hook
    let low = m.sing(-12.0, 1.0, f32::sin);
    for (beat, voice, pan) in [(8.0, &m.choir, -0.15), (24.0, &low, 0.15)] {
        let swell = reverse_swell(voice, 1.6);
        let at = g.at(beat);
        choir_bus.add(at.saturating_sub(swell.len()), &swell, 0.6, -pan);
        choir_bus.add(at, voice, 1.0, pan);
    }
    // a ghost of the choir an octave up on triangles under the second half
    let ghost = m.sing(12.0, 0.0, triangle);
    choir_bus.add(g.at(16.0), &ghost, 0.25, 0.5);
    // chops of the line, screwed
    let screwed = slow(&m.line, 0.8);
    let points = chop_points(&screwed, 6, 70);
    let step = g.at(0.25);
    let pattern = "x.x. xx.x ..x. x.xx  x..x .x.x x.x. .xx.";
    let mut chopped = chops(&screwed, &points, pattern, 2, step, 71);
    let mut lp = Biquad::rlpf(900.0, 0.5, RATE as f32);
    let n_chop = chopped.len();
    for (i, v) in chopped.iter_mut().enumerate() {
        if i % 64 == 0 {
            let sweep = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n_chop as f32).cos();
            lp.set_rlpf(600.0 + 2_400.0 * sweep, 0.45, RATE as f32);
        }
        *v = lp.tick(*v);
    }
    let mut chop_bus = Stereo::new(RATE, samples(secs));
    for (beat, pan) in [(0.0, -0.3), (16.0, 0.3), (24.0, -0.3)] {
        chop_bus.add(g.at(beat), &chopped, 0.55, pan);
    }
    // drums: a slowed 808 from bar 2, hats from bar 3 with a triplet roll every other bar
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
    for bar in 1..8 {
        let b0 = bar as f32 * 4.0;
        for beat in [0.0, 1.5] {
            dry.add(g.at(b0 + beat), &kick, 1.0, 0.0);
        }
        claps.add(g.at(b0 + 2.0), &clap, 0.8, 0.0);
        if bar >= 2 {
            for e in 0..8 {
                if bar % 2 == 1 && e >= 6 {
                    continue;
                }
                let beat = b0 + e as f32 * 0.5;
                dry.add(
                    g.at(beat),
                    &hat,
                    0.09,
                    if e % 2 == 0 { -0.25 } else { 0.25 },
                );
            }
            if bar % 2 == 1 {
                for k in 0..12 {
                    let gain = 0.1 * (1.0 - k as f32 / 14.0);
                    let pan = -0.25 + 0.5 * (k % 2) as f32;
                    dry.add(g.at(b0 + 3.0 + k as f32 / 12.0), &hat, gain, pan);
                }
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
    reverb(
        &mut choir_bus,
        FreeverbParams {
            room: 0.88,
            damp: 0.3,
            wet: 0.4,
            dry: 0.7,
            width: 1.0,
        },
    );
    for bus in [&mut claps, &mut chop_bus] {
        let mut verb = Verb::new(RATE);
        verb.time = 0.8;
        verb.mix = 0.45;
        verb.process(&mut bus.left, &mut bus.right);
    }
    let mut mix = dry;
    mix.add_stereo(0, &room, 0.9);
    mix.add_stereo(0, &choir_bus, 0.9);
    mix.add_stereo(0, &chop_bus, 0.8);
    mix.add_stereo(0, &claps, 0.7);
    Song {
        name: "witch house choir",
        file: "voice-textures-witch-house-choir-70.wav",
        bpm,
        bars: 8,
        mix: master(mix, secs, -13.0),
        lufs_bounds: (-16.0, -10.0),
    }
}

/// Ambient, no drums: a supersaw pad in A minor through the five-band vowel filter, its mouth moving a, o, u, o
/// over the chords, the choir drifting in twice an octave up, all in a Freeverb hall. Eight bars at a nominal 60 BPM.
pub fn ambient(m: &Material) -> Song {
    let bpm = 60.0;
    let g = Grid::new(bpm);
    let secs = g.secs(32.0) + 5.0;
    let n = samples(secs);
    let chords: [&[f32]; 4] = [
        &[45.0, 52.0, 57.0, 60.0, 64.0],
        &[41.0, 48.0, 53.0, 57.0, 64.0],
        &[48.0, 55.0, 60.0, 64.0, 67.0],
        &[43.0, 50.0, 55.0, 59.0, 62.0],
    ];
    let vowels = [Vowel::A, Vowel::O, Vowel::U, Vowel::O, Vowel::A];
    let chord_s = g.secs(8.0);
    let mut saws: Vec<Supersaw> = (0..5).map(|k| Supersaw::new(400 + k)).collect();
    let mut filter = VowelFilter::new(&Vowel::A.formants(), RATE);
    let mut pad = vec![0.0f32; n];
    for (i, y) in pad.iter_mut().enumerate() {
        let t = i as f32 / RATE as f32;
        let k = ((t / chord_s) as usize).min(chords.len() - 1);
        if i % 64 == 0 {
            let pos = (t / chord_s).min(vowels.len() as f32 - 1.0);
            let v = (pos as usize).min(vowels.len() - 2);
            filter.set(
                &vowels[v]
                    .formants()
                    .lerp(&vowels[v + 1].formants(), pos - v as f32),
            );
        }
        // each chord breathes in over 1.5 s and out over its last second; the last rings 4 s past its bar
        let into = t - k as f32 * chord_s;
        let out = if k + 1 == chords.len() {
            1.0 - ((into - chord_s) / 4.0).clamp(0.0, 1.0)
        } else {
            (chord_s - into).clamp(0.0, 1.0)
        };
        let env = (into / 1.5).min(1.0) * out;
        let x: f32 = chords[k]
            .iter()
            .zip(saws.iter_mut())
            .map(|(note, saw)| saw.tick(midi_hz(*note), 0.35, 0.6, RATE as f32))
            .sum();
        *y = filter.tick(x * 0.2) * env;
    }
    let mut hall = Stereo::new(RATE, n);
    hall.add(0, &pad, 1.0, 0.0);
    let high = m.sing(12.0, 0.0, f32::sin);
    hall.add(g.at(6.0), &high, 0.3, -0.45);
    hall.add(g.at(20.0), &m.choir, 0.35, 0.45);
    reverb(
        &mut hall,
        FreeverbParams {
            room: 0.95,
            damp: 0.55,
            wet: 0.5,
            dry: 0.6,
            width: 1.0,
        },
    );
    Song {
        name: "ambient formant pad",
        file: "voice-textures-ambient-vowel-pad.wav",
        bpm,
        bars: 8,
        mix: master(hall, secs, -18.0),
        lufs_bounds: (-22.0, -15.0),
    }
}

/// The ingredients one after another for the ear: the line, its choir on the pentatonic scale, on the chromatic
/// scale, unsnapped, and deepened an octave on triangles, half a second apart.
pub fn stems(m: &Material) -> Song {
    let free = {
        let mut t = m.tracks.clone();
        t.quantize(Scale::Chromatic);
        sws::synthesize(&t, RATE, f32::sin, Some(m.line_rms))
    };
    let parts = [
        m.line.clone(),
        m.choir.clone(),
        free,
        m.sing(-12.0, 1.0, triangle),
    ];
    let buses: Vec<Stereo> = parts
        .iter()
        .map(|p| {
            let mut s = Stereo::new(RATE, p.len());
            s.add(0, p, 1.0, 0.0);
            s
        })
        .collect();
    let mix = Stereo::concat(&buses.iter().collect::<Vec<_>>(), 0.5);
    let secs = mix.frames() as f32 / RATE as f32;
    Song {
        name: "line and choirs",
        file: "voice-textures-choir-stems.wav",
        bpm: 0.0,
        bars: 0,
        mix: master(mix, secs, -16.0),
        lufs_bounds: (-19.0, -13.0),
    }
}

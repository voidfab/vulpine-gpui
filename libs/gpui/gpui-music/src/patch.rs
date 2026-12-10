//! Patches: a note in, samples out. `render` fills `out` for a note at `freq` held for `gate_s`; what `out` holds past
//! the gate is the release.
//!
//! - From vibelang's standard library (MIT OR Apache-2.0, taken under MIT; LICENSE-vibelang beside this crate), value
//!   for value: [`WobbleClassic`] (bass/wobble/wobble_classic.vibe:21-30), [`DubstepWobble`] and [`Growl`]
//!   (modern/dubstep.vibe: dubstep_wobble, dubstep_growl), [`Reese`] (bass/reese/reese_classic.vibe:16-30),
//!   [`Kick808Sine`] (drums/kicks/kick_808.vibe:6-27), [`DroneDark`] (textures/drone/drone_dark.vibe:13-22). Their
//!   UGens are SuperCollider's; here `saw_ar` is the PolyBLEP saw, `rlpf_ar` and `lpf_ar` the cookbook biquads, `perc`
//!   and `asr` the envelopes of [`crate::env`].
//! - From k-synth (MIT, Copyright (c) 2026 octetta / Joseph Stewart; LICENSE-k-synth): [`DreadPad`]
//!   (nap/nap-pad-dread.ks) and [`SubBass`] (nap/nap-bass-sub-dist.ks). k-synth renders one-shots; a gate envelope
//!   is added so a note ends without a click.
//! - Written from Sonic Pi's synth graphs as its docs describe them (EPL-2.0 there, so technique only, no code):
//!   [`Wobble`] (fx_wobble: a resonant low-pass swept between two MIDI cutoffs by an LFO of one period) over the
//!   ladder, and [`DarkAmbience`] (dark_ambience: noise ringing three resonators at the note and one and two octaves
//!   up, a big room, tanh and a resonant low-pass).
//! - This crate's own: [`ChipLead`] (a PolyBLEP pulse with delayed vibrato) and [`SupersawPad`] (Szabo's supersaw
//!   into the ladder).

use std::f32::consts::TAU;

use crate::env::{asr, perc};
use crate::filter::{ks_coeff, Biquad, KsFilter, Ladder, Resonator};
use crate::fx::{Freeverb, FreeverbParams};
use crate::osc::{wave_at, Brown, Pink, Pulse, Saw, Sine, Supersaw, Wave};
use crate::rng::Rng;

/// A voice: render a note at `freq` held `gate_s` into `out` (overwritten) at `rate`.
pub trait Patch {
    fn render(&self, freq: f32, gate_s: f32, rate: u32, out: &mut [f32]);
}

/// A note of `gate_s` plus `tail_s` of release.
pub fn render_note(patch: &dyn Patch, freq: f32, gate_s: f32, tail_s: f32, rate: u32) -> Vec<f32> {
    let mut out = vec![0.0; ((gate_s + tail_s) * rate as f32).ceil() as usize];
    patch.render(freq, gate_s, rate, &mut out);
    out
}

/// A MIDI note number to Hz (A4 = 69 = 440 Hz).
pub fn midi_hz(note: f32) -> f32 {
    440.0 * 2f32.powf((note - 69.0) / 12.0)
}

const BUTTERWORTH_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

fn normalise(x: &mut [f32]) {
    crate::drum::normalise(x);
}

/// wobble_classic.vibe: a saw into rlpf(200 + (0.5 + 0.5 sin(2π·rate·t)) × 2500, rq 0.1), asr(0.01, 1, 0.1).
#[derive(Clone, Debug, PartialEq)]
pub struct WobbleClassic {
    pub wobble_hz: f32,
    pub amp: f32,
}

impl Default for WobbleClassic {
    fn default() -> Self {
        Self {
            wobble_hz: 4.0,
            amp: 0.6,
        }
    }
}

impl Patch for WobbleClassic {
    fn render(&self, freq: f32, gate_s: f32, rate: u32, out: &mut [f32]) {
        let r = rate as f32;
        let mut saw = Saw::new(0.0);
        let mut f = Biquad::default();
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f32 / r;
            let lfo = (TAU * self.wobble_hz * t).sin() * 0.5 + 0.5;
            f.set_rlpf(200.0 + lfo * 2500.0, 0.1, r);
            *o = f.tick(saw.tick(freq, r)) * asr(0.01, 0.1, gate_s, t) * self.amp;
        }
    }
}

/// dubstep.vibe's dubstep_wobble: saws at f and 1.005f (×0.4) over a sine sub at f/2 (×0.4), cutoff
/// 200 + (0.5 + 0.5 lfo) × intensity × 3000 at rq 0.25, grit tanh(1.5x).
#[derive(Clone, Debug, PartialEq)]
pub struct DubstepWobble {
    /// The LFO in Hz; bind it to the beat (BPM / 60 × divisions).
    pub rate_hz: f32,
    pub intensity: f32,
    pub amp: f32,
}

impl Default for DubstepWobble {
    fn default() -> Self {
        Self {
            rate_hz: 4.0,
            intensity: 0.8,
            amp: 0.6,
        }
    }
}

impl Patch for DubstepWobble {
    fn render(&self, freq: f32, gate_s: f32, rate: u32, out: &mut [f32]) {
        let r = rate as f32;
        let (mut s1, mut s2, mut sub) = (Saw::new(0.0), Saw::new(0.0), Sine::new(0.0));
        let mut f = Biquad::default();
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f32 / r;
            let mix =
                (s1.tick(freq, r) + s2.tick(freq * 1.005, r)) * 0.4 + sub.tick(freq * 0.5, r) * 0.4;
            let lfo = (TAU * self.rate_hz * t).sin();
            f.set_rlpf(200.0 + (lfo * 0.5 + 0.5) * self.intensity * 3000.0, 0.25, r);
            let grit = (f.tick(mix) * 1.5).tanh();
            *o = grit * asr(0.01, 0.1, gate_s, t) * self.amp;
        }
    }
}

/// reese_classic.vibe: five saws at ×0.985/0.992/1/1.008/1.015 (×0.2) into lpf(400 + perc(0.02, 0.8) × 1200),
/// asr(0.01, 1, 0.15).
#[derive(Clone, Debug, PartialEq)]
pub struct Reese {
    pub amp: f32,
}

impl Default for Reese {
    fn default() -> Self {
        Self { amp: 0.7 }
    }
}

const REESE_DETUNE: [f32; 5] = [0.985, 0.992, 1.0, 1.008, 1.015];

impl Patch for Reese {
    fn render(&self, freq: f32, gate_s: f32, rate: u32, out: &mut [f32]) {
        let r = rate as f32;
        let mut saws: [Saw; 5] = std::array::from_fn(|_| Saw::new(0.0));
        let mut f = Biquad::default();
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f32 / r;
            let mix: f32 = saws
                .iter_mut()
                .zip(REESE_DETUNE)
                .map(|(s, d)| s.tick(freq * d, r))
                .sum::<f32>()
                * 0.2;
            f.set_lowpass(400.0 + perc(0.02, 0.8, t) * 1200.0, BUTTERWORTH_Q, r);
            *o = f.tick(mix) * asr(0.01, 0.15, gate_s, t) * self.amp;
        }
    }
}

/// dubstep.vibe's dubstep_growl: a sine whose frequency is pushed by sines at 2f (× aggression × 5 Hz) and 3f (half
/// that), a sub at f/2 (×0.3), tanh((2 + 3a)x), lpf 4 kHz, × 0.7.
#[derive(Clone, Debug, PartialEq)]
pub struct Growl {
    pub aggression: f32,
    pub amp: f32,
}

impl Default for Growl {
    fn default() -> Self {
        Self {
            aggression: 0.7,
            amp: 0.6,
        }
    }
}

impl Patch for Growl {
    fn render(&self, freq: f32, gate_s: f32, rate: u32, out: &mut [f32]) {
        let r = rate as f32;
        let depth = self.aggression * 5.0;
        let (mut m1, mut m2, mut carrier, mut sub) = (
            Sine::new(0.0),
            Sine::new(0.0),
            Sine::new(0.0),
            Sine::new(0.0),
        );
        let mut f = Biquad::lowpass(4000.0, BUTTERWORTH_Q, r);
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f32 / r;
            let m = m1.tick(freq * 2.0, r) * depth + m2.tick(freq * 3.0, r) * depth * 0.5;
            let growl = carrier.tick(freq + m, r) + sub.tick(freq * 0.5, r) * 0.3;
            let dist = (growl * (2.0 + self.aggression * 3.0)).tanh();
            *o = f.tick(dist) * asr(0.01, 0.1, gate_s, t) * self.amp * 0.7;
        }
    }
}

/// kick_808.vibe: a sine at freq + perc(0.001, 0.08) × 3·freq under perc(0.001, 0.5), and a white-noise click under
/// perc(0.0001, 0.005) × 0.05. The gate is ignored, as upstream's.
#[derive(Clone, Debug, PartialEq)]
pub struct Kick808Sine {
    pub amp: f32,
    pub seed: u64,
}

impl Default for Kick808Sine {
    fn default() -> Self {
        Self { amp: 1.0, seed: 60 }
    }
}

impl Patch for Kick808Sine {
    fn render(&self, freq: f32, _gate_s: f32, rate: u32, out: &mut [f32]) {
        let r = rate as f32;
        let mut sine = Sine::new(0.0);
        let mut rng = Rng::new(self.seed);
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f32 / r;
            let f = freq + perc(0.001, 0.08, t) * freq * 3.0;
            let sig = sine.tick(f, r) * perc(0.001, 0.5, t);
            let click = rng.bipolar() * perc(0.0001, 0.005, t) * 0.05;
            *o = (sig + click) * self.amp;
        }
    }
}

/// drone_dark.vibe: saws at ×0.995/1/1.005 (×0.25) and an octave down (×0.25), lpf 600 Hz, perc(3, 20). The gate is
/// ignored: the drone is its envelope.
#[derive(Clone, Debug, PartialEq)]
pub struct DroneDark {
    pub amp: f32,
}

impl Default for DroneDark {
    fn default() -> Self {
        Self { amp: 0.4 }
    }
}

impl Patch for DroneDark {
    fn render(&self, freq: f32, _gate_s: f32, rate: u32, out: &mut [f32]) {
        let r = rate as f32;
        let mut saws: [Saw; 4] = std::array::from_fn(|_| Saw::new(0.0));
        let mut f = Biquad::lowpass(600.0, BUTTERWORTH_Q, r);
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f32 / r;
            let [a, b, c, d] = &mut saws;
            let mix = (a.tick(freq * 0.995, r) + b.tick(freq, r) + c.tick(freq * 1.005, r)) * 0.25
                + d.tick(freq * 0.5, r) * 0.25;
            *o = f.tick(mix) * perc(3.0, 20.0, t) * self.amp;
        }
    }
}

/// nap-pad-dread.ks: three voices at the note and about ±20 cents (132.5 and 129.2 against 130.8 Hz), each the
/// partials 1, 1/2, 1/3, 1/4, 1/5; averaged, low-passed twice by k-synth's `f` at 0.06, driven tanh(3 × 2x), under
/// e^(-2t/N) with N the note (gate plus `release_s`, not the buffer: a longer tail leaves the note alone), normalised.
#[derive(Clone, Debug, PartialEq)]
pub struct DreadPad {
    pub lp: f32,
    pub drive: f32,
    pub release_s: f32,
    pub amp: f32,
}

impl Default for DreadPad {
    fn default() -> Self {
        Self {
            lp: 0.06,
            drive: 2.0,
            release_s: 0.4,
            amp: 0.8,
        }
    }
}

const DREAD_RATIOS: [f64; 3] = [1.0, 132.5 / 130.8, 129.2 / 130.8];
const DREAD_PARTIALS: [f64; 5] = [1.0, 0.5, 0.333, 0.25, 0.2];

impl Patch for DreadPad {
    fn render(&self, freq: f32, gate_s: f32, rate: u32, out: &mut [f32]) {
        let r = rate as f32;
        // k-synth's N, the one-shot's length, is the note's: gate plus release, never the buffer's, so a longer tail
        // leaves the note as it was
        let n = ((gate_s + self.release_s) * r).max(1.0);
        let step = std::f64::consts::TAU * freq as f64 / rate as f64;
        let ct = ks_coeff(self.lp, r);
        let (mut f1, mut f2) = (KsFilter::default(), KsFilter::default());
        let mut phases = [0.0f64; 3];
        for (i, o) in out.iter_mut().enumerate() {
            let mut v = 0.0f64;
            for (p, ratio) in phases.iter_mut().zip(DREAD_RATIOS) {
                *p += step * ratio;
                v += DREAD_PARTIALS
                    .iter()
                    .enumerate()
                    .map(|(j, a)| a * (*p * (j + 1) as f64).sin())
                    .sum::<f64>();
            }
            let v = (v * 0.333) as f32;
            let b = f2.tick(f1.tick(v, ct, 0.0), ct, 0.0);
            let d = (3.0 * b * self.drive).tanh();
            *o = (-2.0 * i as f32 / n).exp() * d;
        }
        normalise(out);
        for (i, o) in out.iter_mut().enumerate() {
            *o *= asr(0.05, self.release_s, gate_s, i as f32 / r) * self.amp;
        }
    }
}

/// nap-bass-sub-dist.ks: a sine through tanh(3 × 2x), then tanh(3 × 3x), low-passed by k-synth's `f` at 0.08, under
/// e^(-4t/N) with N the note (gate plus `release_s`, not the buffer), normalised.
#[derive(Clone, Debug, PartialEq)]
pub struct SubBass {
    pub release_s: f32,
    pub amp: f32,
}

impl Default for SubBass {
    fn default() -> Self {
        Self {
            release_s: 0.05,
            amp: 0.9,
        }
    }
}

impl Patch for SubBass {
    fn render(&self, freq: f32, gate_s: f32, rate: u32, out: &mut [f32]) {
        let r = rate as f32;
        // k-synth's N is the note's length (gate plus release), never the buffer's, as in DreadPad
        let n = ((gate_s + self.release_s) * r).max(1.0);
        let mut sine = Sine::new(0.0);
        let mut f = KsFilter::default();
        let ct = ks_coeff(0.08, r);
        for (i, o) in out.iter_mut().enumerate() {
            let s = sine.tick(freq, r);
            let b = (3.0 * s * 2.0).tanh();
            let c = (3.0 * b * 3.0).tanh();
            *o = (-4.0 * i as f32 / n).exp() * f.tick(c, ct, 0.0);
        }
        normalise(out);
        for (i, o) in out.iter_mut().enumerate() {
            *o *= asr(0.005, self.release_s, gate_s, i as f32 / r) * self.amp;
        }
    }
}

/// Sonic Pi's fx_wobble as a voice: a supersaw and a sub through the ladder, its cutoff swept between two MIDI notes
/// by an LFO of period `period_s` (Sonic Pi's `phase`, given in beats there).
#[derive(Clone, Debug, PartialEq)]
pub struct Wobble {
    pub period_s: f32,
    pub cutoff_min: f32,
    pub cutoff_max: f32,
    /// The ladder's resonance, 0..1.1.
    pub res: f32,
    pub wave: Wave,
    pub amp: f32,
    pub seed: u64,
}

impl Default for Wobble {
    fn default() -> Self {
        Self {
            period_s: 0.5,
            cutoff_min: 60.0,
            cutoff_max: 120.0,
            res: 0.8,
            wave: Wave::Saw,
            amp: 0.6,
            seed: 1,
        }
    }
}

impl Patch for Wobble {
    fn render(&self, freq: f32, gate_s: f32, rate: u32, out: &mut [f32]) {
        let r = rate as f32;
        let mut saw = Supersaw::new(self.seed);
        let mut sub = Sine::new(0.0);
        let mut ladder = Ladder::new(rate);
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f32 / r;
            let lfo = (wave_at(self.wave, t / self.period_s.max(1e-3)) + 1.0) * 0.5;
            let cutoff = midi_hz(self.cutoff_min + (self.cutoff_max - self.cutoff_min) * lfo);
            let x = saw.tick(freq, 0.3, 0.5, r) + sub.tick(freq * 0.5, r) * 0.5;
            *o = ladder.tick(x, cutoff, self.res) * asr(0.01, 0.1, gate_s, t) * self.amp;
        }
    }
}

/// Sonic Pi's dark_ambience as its docs draw it: pink and brown noise ringing resonators at the note, +12 and +24
/// (each ringing for `ring_s`), a big room, tanh, then a resonant low-pass at MIDI `cutoff`.
#[derive(Clone, Debug, PartialEq)]
pub struct DarkAmbience {
    pub ring_s: f32,
    /// Freeverb's room, 0..1.
    pub room: f32,
    pub cutoff: f32,
    pub res: f32,
    pub attack_s: f32,
    pub release_s: f32,
    pub amp: f32,
    pub seed: u64,
}

impl Default for DarkAmbience {
    fn default() -> Self {
        Self {
            ring_s: 0.2,
            room: 0.7,
            cutoff: 110.0,
            res: 0.7,
            attack_s: 1.0,
            release_s: 1.0,
            amp: 0.7,
            seed: 2,
        }
    }
}

impl Patch for DarkAmbience {
    fn render(&self, freq: f32, gate_s: f32, rate: u32, out: &mut [f32]) {
        let r = rate as f32;
        let (mut pink, mut brown) = (Pink::new(self.seed), Brown::new(self.seed ^ 0x5eed));
        let mut rings = [
            Resonator::new(freq, self.ring_s, r),
            Resonator::new(freq * 2.0, self.ring_s, r),
            Resonator::new(freq * 4.0, self.ring_s, r),
        ];
        for o in out.iter_mut() {
            let noise = pink.tick() * 0.5 + brown.tick() * 0.5;
            *o = rings.iter_mut().map(|ring| ring.tick(noise)).sum::<f32>() / 3.0;
        }
        normalise(out);
        let mut left = out.to_vec();
        let mut right = out.to_vec();
        let params = FreeverbParams {
            room: self.room,
            damp: 0.5,
            wet: 1.0 / 3.0,
            dry: 0.25,
            width: 1.0,
        };
        Freeverb::with_params(rate, params).process(&mut left, &mut right);
        let mut lp = Biquad::rlpf(midi_hz(self.cutoff), (1.0 - self.res).max(0.05), r);
        for (i, o) in out.iter_mut().enumerate() {
            *o = lp.tick(((left[i] + right[i]) * 0.5 * 1.5).tanh());
        }
        normalise(out);
        for (i, o) in out.iter_mut().enumerate() {
            *o *= asr(self.attack_s, self.release_s, gate_s, i as f32 / r) * self.amp;
        }
    }
}

/// A chip lead: a PolyBLEP pulse with vibrato that waits `vibrato_delay_s`, a quick attack and a small decay to 70%.
#[derive(Clone, Debug, PartialEq)]
pub struct ChipLead {
    pub duty: f32,
    pub vibrato_hz: f32,
    pub vibrato_semis: f32,
    pub vibrato_delay_s: f32,
    pub amp: f32,
}

impl Default for ChipLead {
    fn default() -> Self {
        Self {
            duty: 0.25,
            vibrato_hz: 5.5,
            vibrato_semis: 0.15,
            vibrato_delay_s: 0.12,
            amp: 0.5,
        }
    }
}

impl Patch for ChipLead {
    fn render(&self, freq: f32, gate_s: f32, rate: u32, out: &mut [f32]) {
        let r = rate as f32;
        let mut pulse = Pulse::new(0.0);
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f32 / r;
            let depth = ((t - self.vibrato_delay_s) / 0.1).clamp(0.0, 1.0) * self.vibrato_semis;
            let f = freq * 2f32.powf(depth * (TAU * self.vibrato_hz * t).sin() / 12.0);
            let level = 0.7 + 0.3 * (-t / 0.15).exp();
            *o = pulse.tick(f, self.duty, r) * asr(0.003, 0.04, gate_s, t) * level * self.amp;
        }
    }
}

/// Szabo's supersaw into the ladder: the demoscene pad.
#[derive(Clone, Debug, PartialEq)]
pub struct SupersawPad {
    pub detune: f32,
    pub mix: f32,
    pub cutoff_hz: f32,
    pub res: f32,
    pub attack_s: f32,
    pub release_s: f32,
    pub amp: f32,
    pub seed: u64,
}

impl Default for SupersawPad {
    fn default() -> Self {
        Self {
            detune: 0.35,
            mix: 0.6,
            cutoff_hz: 2400.0,
            res: 0.2,
            attack_s: 0.4,
            release_s: 0.6,
            amp: 0.5,
            seed: 3,
        }
    }
}

impl Patch for SupersawPad {
    fn render(&self, freq: f32, gate_s: f32, rate: u32, out: &mut [f32]) {
        let r = rate as f32;
        let mut saw = Supersaw::new(self.seed);
        let mut ladder = Ladder::new(rate);
        for (i, o) in out.iter_mut().enumerate() {
            let t = i as f32 / r;
            let x = saw.tick(freq, self.detune, self.mix, r);
            *o = ladder.tick(x, self.cutoff_hz, self.res)
                * asr(self.attack_s, self.release_s, gate_s, t)
                * self.amp;
        }
    }
}

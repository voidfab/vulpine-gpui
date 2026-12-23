//! How a cue stands against the voice stand-in, shared by the score example and the direction tests: where a cue's
//! energy centers, where it lands on the stand-in (a loud syllable or a hiss) and how far it pokes out of the speech
//! in the octave band where it gets out most. Reads samples only; nothing here plays a sound.

use super::bands;
use super::stand_in::StandIn;

/// How far `on` looks for a syllable.
pub const SNAP_SECONDS: f64 = 0.35;
/// How much of a cue the bed margin measures: its first part, where it is heard.
pub const MARGIN_SECONDS: f64 = 0.15;

/// Where a placed cue lands on the stand-in.
#[derive(Clone, Copy, Debug)]
pub enum Snap {
    /// The loudest syllable (a vowel).
    Loud,
    /// The loudest consonant (an `s`, `sh` or `f`): the hardest place for a cue above the voice to be heard.
    Hiss,
}

/// `samples` from `from` to `to` seconds (clamped to the sound).
pub fn window(samples: &[f32], rate: u32, from: f64, to: f64) -> &[f32] {
    let at = |t: f64| ((t.max(0.0) * f64::from(rate)) as usize).min(samples.len());
    &samples[at(from)..at(to).max(at(from))]
}

/// Where a sound's energy centers, in seconds from its start.
pub fn energy_centre(samples: &[f32], rate: u32) -> f64 {
    let (mut moment, mut total) = (0.0, 0.0);
    for (i, sample) in samples.iter().enumerate() {
        let power = f64::from(*sample).powi(2);
        moment += i as f64 * power;
        total += power;
    }
    moment / total.max(1e-30) / f64::from(rate)
}

/// How far a cue stands over the bed where it is easiest to hear: the octave band (63 Hz to 16 kHz) in which it
/// sits furthest over the bed, among the bands holding at least a tenth of its energy, as `(dB, the band's centre)`.
/// A sound is heard when it pokes out of the masker in some band, so a cue with two parts is judged by whichever part
/// gets out.
pub fn over_bed(heard: &[f32], under: &[f32], rate: u32) -> (f64, f64) {
    let energy = |samples: &[f32]| -> f64 { samples.iter().map(|v| f64::from(*v).powi(2)).sum() };
    let (heard_total, under_total) = (energy(heard), energy(under));
    let mut best = (f64::NEG_INFINITY, 0.0);
    for octave in 0..9 {
        let centre = 62.5 * 2f64.powi(octave);
        let band = (
            centre / std::f64::consts::SQRT_2,
            centre * std::f64::consts::SQRT_2,
        );
        let share = bands::bands(heard, rate, band).inside;
        if share < 0.1 {
            continue;
        }
        let bed_share = bands::bands(under, rate, band).inside;
        let db = 10.0
            * ((heard_total * share).max(1e-30) / (under_total * bed_share).max(1e-30)).log10();
        if db > best.0 {
            best = (db, centre);
        }
    }
    best
}

/// The time (from the score's start) of the loudest syllable, or consonant, of `stand` within [`SNAP_SECONDS`] of
/// `target`; when none is that close, the nearest one. `None` only when the bed has no syllable (or consonant).
pub fn snapped(stand: &StandIn, bed_start: f64, target: f64, snap: Snap) -> Option<f64> {
    let candidates: Vec<(f64, f64)> = stand
        .syllables
        .iter()
        .filter_map(|syllable| match snap {
            Snap::Loud => Some((syllable.centre, syllable.energy)),
            Snap::Hiss => syllable.hiss,
        })
        .map(|(centre, energy)| (bed_start + centre, energy))
        .collect();
    let near = candidates
        .iter()
        .filter(|(time, _)| (time - target).abs() <= SNAP_SECONDS)
        .max_by(|a, b| a.1.total_cmp(&b.1));
    let nearest = || {
        candidates
            .iter()
            .min_by(|a, b| (a.0 - target).abs().total_cmp(&(b.0 - target).abs()))
    };
    near.or_else(nearest).map(|(time, _)| *time)
}

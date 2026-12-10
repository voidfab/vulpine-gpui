//! The voice's real waveform for the Scope look (this repository's; the technique is scope-tui's, MIT: a
//! rising-edge trigger holds the trace still, and the trace is assembled from the newest samples after it). A mono
//! voice has no left and right to plot against each other, so the X-Y figure is a delay embedding: the signal against
//! itself a quarter of its pitch period later (a sine draws a circle, a voiced vowel a loop).
//!
//! [`capture`] reads the newest played samples and returns one [`Wave`]: [`WAVE`] samples starting [`FRONT`] before an
//! edge-triggered point (found to a fraction of a sample, so a steady voice lands on the same phase in every frame),
//! scaled so the loudest sample is under 1 (the loudness is the level's, drawn by the style), and the delay in samples.
//! The host hands it to `StyleRenderer::set_wave`, which writes the 1-row float texture the Scope fragment loads from.
//!
//! The texture is [`TEXELS`] wide: the samples, then the delay, then 1 when the wave is live (0: the fragment draws its
//! own synthesized trace, as before).

/// The samples in a wave: the [`FRONT`] before the trigger, the [`VIEW`] drawn across the glass, the [`TAIL`] the
/// delay embedding reaches into.
pub const WAVE: usize = 512;
pub const FRONT: usize = 96;
pub const VIEW: usize = 320;
pub const TAIL: usize = WAVE - FRONT - VIEW;
/// The texture's width: the samples, the delay, the live flag.
pub const TEXELS: usize = WAVE + 2;
/// The newest samples a capture looks at (the meter's analyser frame).
const LOOK: usize = 2048;
/// A frame whose loudest sample is under this is silence (no wave).
const MIN_PEAK: f32 = 0.004;
/// The edge re-arms below this share of the peak (below zero).
const HYSTERESIS: f32 = 0.05;
/// The most the wave is scaled up by: a peak under 0.045 draws under full height.
const MAX_GAIN: f32 = 20.0;
/// The delay when the voice has no pitch (noise, a breath), samples; and its bounds.
const NOISE_DELAY: f32 = 12.0;
const MIN_DELAY: f32 = 2.0;
const MAX_DELAY: f32 = TAIL as f32 - 2.0;

/// One captured wave (see the module docs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wave {
    /// Edge-triggered, scaled to a peak under 1; the drawn view is `FRONT..FRONT + VIEW`.
    pub samples: [f32; WAVE],
    /// A quarter of the pitch period, samples (the phase portrait's delay).
    pub delay: f32,
}

impl Wave {
    /// A wave from the wire (a host that sends the samples and the delay as numbers): exactly [`WAVE`] finite samples
    /// (clamped to -1..1) and a finite delay (clamped to the bounds); else none.
    pub fn from_wire(samples: &[f64], delay: f64) -> Option<Wave> {
        if samples.len() != WAVE || !delay.is_finite() || !samples.iter().all(|s| s.is_finite()) {
            return None;
        }
        let mut out = [0.0f32; WAVE];
        for (slot, s) in out.iter_mut().zip(samples) {
            *slot = s.clamp(-1.0, 1.0) as f32;
        }
        Some(Wave {
            samples: out,
            delay: (delay as f32).clamp(MIN_DELAY, MAX_DELAY),
        })
    }

    /// The texture's row: the samples, the delay, 1.
    pub fn texels(&self) -> [f32; TEXELS] {
        let mut row = [0.0f32; TEXELS];
        row[..WAVE].copy_from_slice(&self.samples);
        row[WAVE] = self.delay;
        row[WAVE + 1] = 1.0;
        row
    }
}

/// The texture's row for no wave: all zeros, the live flag 0.
pub fn rest_texels() -> [f32; TEXELS] {
    [0.0; TEXELS]
}

/// The wave of the newest played samples `pcm` (mono, -1..1) at `rate` Hz, `pitch_hz` the voice's fundamental if the host
/// has it (`crate::f0::estimate`): `None` when it is silent, too short to hold a wave, or has no edge to trigger on.
///
/// The trigger is scope-tui's: a rising crossing of zero that follows a dip under `-HYSTERESIS` of the peak (a noisy
/// line does not retrigger). A voice crosses upward more than once a period, so of the crossings in the newest period the
/// steepest one fires: it is the same feature in every period, and a sliding frame lands on it again. The crossing is
/// found to a fraction of a sample and the wave is read from there by linear interpolation, so a steady voice repeats
/// to a hundredth of a sample, whatever the frame's offset.
pub fn capture(pcm: &[f32], rate: f32, pitch_hz: Option<f64>) -> Option<Wave> {
    if rate.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    let frame = &pcm[pcm.len().saturating_sub(LOOK)..];
    // a crossing at i needs FRONT samples before it and the rest of the wave (and one to interpolate with) after it
    let first = FRONT + 1;
    let last = frame.len().checked_sub(WAVE - FRONT + 2)?;
    if first > last {
        return None;
    }
    let peak = frame.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if peak.is_nan() || peak < MIN_PEAK {
        return None;
    }
    let dip = -HYSTERESIS * peak;
    let mut armed = false;
    let mut edges: Vec<(usize, f32)> = Vec::new();
    for i in 0..=last {
        let s = frame[i];
        if s <= dip {
            armed = true;
        } else if armed && s >= 0.0 && i > 0 && frame[i - 1] < 0.0 {
            armed = false;
            if i > first {
                edges.push((i - 1, frame[i] - frame[i - 1]));
            }
        }
    }
    let newest = edges.last()?.0;
    let period = pitch_hz
        .filter(|hz| *hz > 0.0)
        .map_or(0.0, |hz| f64::from(rate) / hz);
    let (at, _) = *edges
        .iter()
        .filter(|(i, _)| (newest - i) as f64 <= period)
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    // the zero between frame[at] and frame[at + 1], to a fraction of a sample
    let (a, b) = (frame[at], frame[at + 1]);
    let t = at as f32 + if b > a { -a / (b - a) } else { 0.0 };
    let start = t - FRONT as f32;
    let mut samples = [0.0f32; WAVE];
    for (k, slot) in samples.iter_mut().enumerate() {
        let x = start + k as f32;
        let i = x.floor();
        let (lo, hi) = (frame[i as usize], frame[i as usize + 1]);
        *slot = lo + (hi - lo) * (x - i);
    }
    let top = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    // capped, so a quiet tail (breath, a fading reply) stays small instead of drawing full-height noise
    let gain = (0.9 / top.max(MIN_PEAK)).min(MAX_GAIN);
    for s in &mut samples {
        *s *= gain;
    }
    let delay = pitch_hz.filter(|hz| *hz > 0.0).map_or(NOISE_DELAY, |hz| {
        (rate / (4.0 * hz as f32)).clamp(MIN_DELAY, MAX_DELAY)
    });
    Some(Wave { samples, delay })
}

#[cfg(test)]
#[path = "wave_tests.rs"]
mod tests;

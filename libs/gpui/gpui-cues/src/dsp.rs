//! The signal parts, each as cuelume's offline renderer and its output stage (src/audio/output.ts) have them: a seeded
//! random source, RBJ biquads with Web Audio's formulas, an FFT convolution, the shared noise and the small room, and
//! the soft clip. Storage that cuelume keeps in 32-bit floats (the noise, the room's reflections) is kept in 32-bit
//! floats here too, so the port renders the same samples.

use std::f64::consts::{LN_10, PI};

use crate::theme::Filter;

/// Seconds of shared noise. Noise layers read it from a seeded point, so none is made per play.
pub(crate) const NOISE_SECONDS: f64 = 2.0;
const NOISE_SEED: u32 = 1;

/// The shared room: a short, dense burst of reflections that dies away over this long. Reflections in the first
/// 80 ms or so move a sound out of the listener's head (Begault); a longer tail only adds distance.
pub(crate) const ROOM_SECONDS: f64 = 0.25;
/// The gap before the first reflection: a small room's nearest wall.
const ROOM_PREDELAY: f64 = 0.008;
/// Reflections are low-passed here: walls swallow the highs first.
const ROOM_LOWPASS: f64 = 3500.0;
/// 60 dB of decay, the conventional end of a room's tail.
const ROOM_DECAY_DB: f64 = 60.0;
/// The room's two channels are independent noise, so it is wide while the sound itself stays centred.
pub(crate) const ROOM_SEEDS: [u32; 2] = [3110, 5639];
const ROOM_REFLECTIONS_PER_SECOND: f64 = 48_000.0;

/// A lowpass or highpass Q, in dB, that gives a flat, unresonant corner.
pub(crate) const FLAT_Q: f64 = -3.0;

/// cuelume's `seeded` (mulberry32): the same stream for the same seed on every platform.
#[derive(Clone, Debug)]
pub(crate) struct Rng {
    state: u32,
}

impl Rng {
    pub(crate) const fn new(seed: u32) -> Self {
        Rng { state: seed }
    }

    /// The next value in [0, 1).
    pub(crate) fn next_f64(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let state = self.state;
        let mut mixed = (state ^ (state >> 15)).wrapping_mul(1 | state);
        mixed = mixed.wrapping_add((mixed ^ (mixed >> 7)).wrapping_mul(61 | mixed)) ^ mixed;
        f64::from(mixed ^ (mixed >> 14)) / 4_294_967_296.0
    }

    /// A factor within `amount` of 1: `1 + (r * 2 - 1) * amount`.
    pub(crate) fn nudge(&mut self, amount: f64) -> f64 {
        1.0 + (self.next_f64() * 2.0 - 1.0) * amount
    }
}

/// cuelume's `seedOf`: an FNV-1a style hash of a play's name, so each play reads its own stretch of noise. It reads
/// each character of `[...text]` with `charCodeAt(0)`, so a character past the Basic Multilingual Plane is hashed as
/// its first UTF-16 unit, here too.
pub(crate) fn seed_of(text: &str) -> u32 {
    text.chars().fold(2_166_136_261u32, |hash, c| {
        let mut units = [0u16; 2];
        let first = c.encode_utf16(&mut units)[0];
        (hash ^ u32::from(first)).wrapping_mul(16_777_619)
    })
}

/// One biquad's coefficients, normalised by a0: `[b0, b1, b2, a1, a2]`.
pub(crate) type Coefficients = [f64; 5];

/// The RBJ cookbook biquad with Web Audio's reading of Q (linear for a bandpass, dB for a lowpass or highpass).
pub(crate) fn biquad(filter: Filter, frequency: f64, q: f64, sample_rate: f64) -> Coefficients {
    let w = 2.0 * PI * frequency.min(sample_rate / 2.0 - 1.0) / sample_rate;
    let (c, s) = (w.cos(), w.sin());
    if filter == Filter::Bandpass {
        let a = s / (2.0 * q);
        let a0 = 1.0 + a;
        return [a / a0, 0.0, -a / a0, (-2.0 * c) / a0, (1.0 - a) / a0];
    }
    let a = s / (2.0 * 10f64.powf(q / 20.0));
    let b = if filter == Filter::Lowpass {
        [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0]
    } else {
        [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0]
    };
    let a0 = 1.0 + a;
    [
        b[0] / a0,
        b[1] / a0,
        b[2] / a0,
        (-2.0 * c) / a0,
        (1.0 - a) / a0,
    ]
}

/// One biquad run over a whole signal (direct form I), from rest.
pub(crate) fn filter(x: &[f64], k: &Coefficients) -> Vec<f64> {
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|&v| {
            let y = k[0] * v + k[1] * x1 + k[2] * x2 - k[3] * y1 - k[4] * y2;
            (x2, x1, y2, y1) = (x1, v, y1, y);
            y
        })
        .collect()
}

/// The shared noise buffer: white noise from one fixed seed, in 32-bit floats.
pub(crate) fn noise(sample_rate: f64) -> Vec<f32> {
    let len = ((NOISE_SECONDS * sample_rate).floor() as usize).max(1);
    let mut random = Rng::new(NOISE_SEED);
    (0..len)
        .map(|_| (2.0 * random.next_f64() - 1.0) as f32)
        .collect()
}

/// One channel of the room's impulse: seeded reflections falling 60 dB over ROOM_SECONDS after the predelay,
/// normalised to unit energy and spread onto the sample grid, then low-passed by the walls.
pub(crate) fn room(sample_rate: f64, seed: u32) -> Vec<f64> {
    let len = (ROOM_SECONDS * sample_rate).floor() as usize;
    let mut data = vec![0f32; len];
    let mut random = Rng::new(seed);
    let fall = (ROOM_DECAY_DB / 20.0) * LN_10;
    let count = (ROOM_SECONDS * ROOM_REFLECTIONS_PER_SECOND).floor() as usize;
    let mut reflections = vec![0f32; count];
    let mut energy = 0.0;
    for (i, reflection) in reflections.iter_mut().enumerate() {
        let t = i as f64 / ROOM_REFLECTIONS_PER_SECOND;
        *reflection = if t < ROOM_PREDELAY {
            0.0
        } else {
            ((2.0 * random.next_f64() - 1.0) * ((-fall * t) / ROOM_SECONDS).exp()) as f32
        };
        energy += f64::from(*reflection) * f64::from(*reflection);
    }
    let scale = 1.0 / energy.sqrt();
    for (i, reflection) in reflections.iter().enumerate() {
        let at = (i as f64 / ROOM_REFLECTIONS_PER_SECOND) * sample_rate;
        let sample = at.floor() as usize;
        let late = at - sample as f64;
        let value = f64::from(*reflection) * scale;
        if sample < len {
            data[sample] = (f64::from(data[sample]) + value * (1.0 - late)) as f32;
        }
        if sample + 1 < len {
            data[sample + 1] = (f64::from(data[sample + 1]) + value * late) as f32;
        }
    }
    let impulse: Vec<f64> = data.into_iter().map(f64::from).collect();
    filter(
        &impulse,
        &biquad(Filter::Lowpass, ROOM_LOWPASS, FLAT_Q, sample_rate),
    )
}

/// An in-place radix-2 FFT; `re.len()` is a power of two.
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -2.0 * PI / len as f64;
        let twiddles: Vec<(f64, f64)> = (0..len / 2)
            .map(|k| {
                let (s, c) = (angle * k as f64).sin_cos();
                (c, s)
            })
            .collect();
        for start in (0..n).step_by(len) {
            for (k, &(c, s)) in twiddles.iter().enumerate() {
                let (u, v) = (start + k, start + k + len / 2);
                let tr = re[v] * c - im[v] * s;
                let ti = re[v] * s + im[v] * c;
                re[v] = re[u] - tr;
                im[v] = im[u] - ti;
                re[u] += tr;
                im[u] += ti;
            }
        }
        len <<= 1;
    }
}

/// `x` convolved with `h`, cut to `x`'s length (the room's tail past the dry sound is not kept, as in cuelume's
/// offline renderer, whose length already allows for it).
pub(crate) fn convolve(x: &[f64], h: &[f64]) -> Vec<f64> {
    let n = (x.len() + h.len()).next_power_of_two();
    let (mut ar, mut ai) = (vec![0.0; n], vec![0.0; n]);
    let (mut br, mut bi) = (vec![0.0; n], vec![0.0; n]);
    ar[..x.len()].copy_from_slice(x);
    br[..h.len()].copy_from_slice(h);
    fft(&mut ar, &mut ai);
    fft(&mut br, &mut bi);
    for i in 0..n {
        let re = ar[i] * br[i] - ai[i] * bi[i];
        let im = ar[i] * bi[i] + ai[i] * br[i];
        ar[i] = re;
        ai[i] = -im;
    }
    // the inverse through the forward transform of the conjugate; the result is real
    fft(&mut ar, &mut ai);
    ar.truncate(x.len());
    for value in &mut ar {
        *value /= n as f64;
    }
    ar
}

/// The output stage's soft clip: identity under `knee`, a smooth shoulder above it to full scale, held past it (Web
/// Audio's WaveShaperNode clamps its input to [-1, 1]; a NaN is silence). No single cue reaches it (tests/bounds.rs),
/// so it only guards a person's own theme.
pub(crate) fn soft_clip(level: f64, knee: f64) -> f64 {
    let level = if level.is_nan() {
        0.0
    } else {
        level.clamp(-1.0, 1.0)
    };
    let over = level.abs() - knee;
    if over <= 0.0 {
        return level;
    }
    let shoulder = 1.0 - knee;
    level.signum() * (knee + over - (over * over) / (2.0 * shoulder))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_random_stream_is_cuelumes() {
        // seeded(1)'s first two values (src/audio/output.ts) and seedOf, run in JavaScript from cuelume's
        // own source
        let mut random = Rng::new(1);
        assert_eq!(random.next_f64(), 0.627_073_940_588_161_3);
        assert_eq!(random.next_f64(), 0.002_735_721_180_215_478);
        assert_eq!(seed_of("default.tap.normal.both.0"), 1_199_201_625);
        assert_eq!(seed_of(""), 2_166_136_261);
        // seedOf reads each character of `[...text]` with charCodeAt(0): past the Basic Multilingual Plane that is
        // the first UTF-16 unit, not the code point (a theme's name is a person's to choose)
        assert_eq!(seed_of("\u{1F98A}"), 981_608_993);
    }

    #[test]
    fn a_convolution_with_a_unit_impulse_is_the_signal() {
        let x = [0.5, -0.25, 1.0, 0.0, 0.125];
        let y = convolve(&x, &[1.0]);
        for (a, b) in x.iter().zip(&y) {
            assert!((a - b).abs() < 1e-12);
        }
    }

    #[test]
    fn the_soft_clip_holds_below_its_knee_and_never_passes_one() {
        assert_eq!(soft_clip(0.69, 0.7), 0.69);
        assert!(soft_clip(1.0, 0.7) <= 1.0);
        assert!(soft_clip(-1.0, 0.7) >= -1.0);
    }

    #[test]
    fn the_soft_clip_holds_whatever_it_is_fed() {
        // Web Audio's WaveShaperNode clamps its input to [-1, 1], so past full scale the curve's end holds; a NaN is
        // silence (2.0 folded to -0.82 and 10 to -134)
        let top = soft_clip(1.0, 0.7);
        for level in [1.0, 1.3, 2.0, 3.0, 10.0, 1e6, f64::MAX, f64::INFINITY] {
            assert_eq!(soft_clip(level, 0.7), top, "{level}");
            assert_eq!(soft_clip(-level, 0.7), -top, "{}", -level);
        }
        assert_eq!(soft_clip(f64::NAN, 0.7), 0.0);
        let mut last = 0.0;
        for step in 0..=300 {
            let clipped = soft_clip(f64::from(step) / 100.0, 0.7);
            assert!(clipped >= last && clipped <= 1.0, "{step}");
            last = clipped;
        }
    }
}

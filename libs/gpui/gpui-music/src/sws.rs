//! Sine-wave speech: a voice turned into a few sines that follow its formants, optionally snapped to a scale so
//! speech becomes a melody in key (a choir of whistles singing the words).
//!
//! Ported from sine_wave_speech by Václav Volhejn (wasm_realtime_sws, MIT (the crate also carries an Apache-2.0
//! text), taken under MIT; the notice is LICENSE-sine-wave-speech beside this crate):
//!
//! - [`fit_lpc`], from lpc.rs:9-89: `(window - hop) / 2` zeros each side, the 1 - 0.9 z^-1 pre-emphasis, a periodic Hann
//!   window per hop, the autocorrelation to lag p, the predictor solved from it, the gain the RMS of the windowed
//!   frame's prediction error. Upstream solves the Toeplitz system with a port of SciPy's Levinson solver; the
//!   autocorrelation system is symmetric, so Levinson-Durbin solves it here (written from the maths). The residual
//!   upstream also returns is not kept: nothing in sws reads it.
//! - [`Tracks::from_lpc`], from lpc.rs:91-150: the angles of the predictor's roots are the frequencies, gain / (1 - |root|)
//!   the magnitudes, angles at 0 and pi dropped, the rest sorted upward. Upstream takes the roots as nalgebra's
//!   companion-matrix eigenvalues; here Durand-Kerner iteration in f64 finds them, so the crate keeps to std.
//! - [`Scale`] and [`quantize_hz`], from music.rs:1-150: C chromatic, C major and C major pentatonic over octaves 0..=8, the
//!   nearest note in cents. The notes are equal temperament from A4 = 440 Hz (upstream's table is the same, rounded
//!   to 0.01 Hz).
//! - [`Tracks::add_depth`], from music.rs:152-169.
//! - [`synthesize`], from synthesis.rs:1-110 and lib.rs:41-55, 124-152: per wave a phase-accumulated oscillator, its
//!   frequency held per frame (nearest neighbour: the sines step, they do not glide), its magnitude ramped linearly
//!   between frames and divided by the number of waves and by signal_processing.rs's equal-loudness compensation;
//!   the waves summed and compressed by 2/pi atan.
//!
//! Changed from upstream: tracks are kept in Hz with their hop in seconds, so a voice analysed at one rate can be
//! sung at another; the phase is accumulated in f64 and wrapped; and [`synthesize`] can bring the summed sines to a
//! target RMS before the atan ([`sws`] uses the voice's own), because upstream's magnitudes scale with the roots'
//! radius, which moves with the sample rate.

use std::f64::consts::{PI, TAU};

/// The pre-emphasis coefficient (lpc.rs: `lfilter([1.0, -0.9], 1, audio)`).
pub const PRE_EMPHASIS: f64 = 0.9;

/// Upstream's hop, 256 samples at 48 kHz (5.33 ms), at `rate`.
pub fn default_hop(rate: u32) -> usize {
    ((rate as f64) * 256.0 / 48_000.0).round().max(1.0) as usize
}

/// The scales a track can be snapped to, all rooted on C (music.rs `FrequencyQuantizationType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scale {
    Chromatic,
    /// C major.
    Diatonic,
    /// C major pentatonic (the notes of A minor pentatonic too).
    Pentatonic,
}

impl Scale {
    /// The scale's notes as semitones above C.
    pub fn pitch_classes(self) -> &'static [u8] {
        match self {
            Scale::Chromatic => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
            Scale::Diatonic => &[0, 2, 4, 5, 7, 9, 11],
            Scale::Pentatonic => &[0, 2, 4, 7, 9],
        }
    }

    /// Every note of the scale over octaves 0..=8 in Hz, ascending (music.rs `generate_scale`).
    pub fn notes_hz(self) -> Vec<f32> {
        let mut notes = Vec::new();
        for octave in 0..=8i32 {
            for pc in self.pitch_classes() {
                let midi = 12 * (octave + 1) + *pc as i32;
                notes.push((440.0 * 2f64.powf((midi as f64 - 69.0) / 12.0)) as f32);
            }
        }
        notes
    }
}

/// The note of `allowed` nearest `hz` in cents (music.rs `quantize_frequency`). Zero and below stay as they are: a
/// silent slot; not-a-number and infinities become one (0 Hz).
pub fn quantize_hz(hz: f32, allowed: &[f32]) -> f32 {
    if !hz.is_finite() {
        return 0.0;
    }
    if hz <= 0.0 || allowed.is_empty() {
        return hz;
    }
    let mut best = allowed[0];
    let mut best_cents = f32::MAX;
    for &note in allowed {
        let cents = (1200.0 * (hz / note).log2()).abs();
        if cents < best_cents {
            best_cents = cents;
            best = note;
        }
    }
    best
}

/// signal_processing.rs's A-weighting curve.
pub fn a_weighting(hz: f32) -> f32 {
    let f2 = hz * hz;
    let a2 = 12_194.0f32 * 12_194.0;
    (a2 * f2 * f2)
        / ((f2 + 20.6 * 20.6) * ((f2 + 107.7 * 107.7) * (f2 + 737.9 * 737.9)).sqrt() * (f2 + a2))
}

/// signal_processing.rs's `equal_loudness_compensation`: a magnitude is divided by this, (A-weighting / 0.5)^0.5,
/// held at its 100 Hz and 20 kHz values outside that range.
pub fn equal_loudness_compensation(hz: f32) -> f32 {
    let adjusted = |f: f32| (a_weighting(f) / 0.5).powf(0.5);
    adjusted(hz.clamp(100.0, 20_000.0))
}

/// A linear-prediction fit, one row a hop.
#[derive(Clone, Debug, PartialEq)]
pub struct Lpc {
    pub order: usize,
    pub hop: usize,
    pub rate: u32,
    /// `order + 1` per hop: 1, then the prediction-error filter's taps (A(z) = 1 + sum a_k z^-k). A frame the fit
    /// could not solve (silence) is all zeros, as upstream leaves it.
    pub coeffs: Vec<f64>,
    pub gain: Vec<f32>,
}

impl Lpc {
    pub fn frames(&self) -> usize {
        self.gain.len()
    }

    pub fn row(&self, frame: usize) -> &[f64] {
        let w = self.order + 1;
        &self.coeffs[frame * w..(frame + 1) * w]
    }
}

/// Levinson-Durbin on the autocorrelation `r` (lags 0..=p): A(z)'s taps with a leading 1, or None when the system
/// is singular (upstream's "Singular principal minor").
fn levinson(r: &[f64], p: usize) -> Option<Vec<f64>> {
    let mut a = vec![0.0; p + 1];
    a[0] = 1.0;
    let mut err = r[0];
    if err <= 0.0 || !err.is_finite() {
        return None;
    }
    for i in 1..=p {
        let mut acc = r[i];
        for j in 1..i {
            acc += a[j] * r[i - j];
        }
        let k = -acc / err;
        let prev = a.clone();
        for j in 1..i {
            a[j] = prev[j] + k * prev[i - j];
        }
        a[i] = k;
        err *= 1.0 - k * k;
        if err <= 0.0 || !err.is_finite() {
            return None;
        }
    }
    Some(a)
}

/// Fits an order-`order` predictor every `hop` samples over a window of `window` (upstream's default: two hops).
pub fn fit_lpc(audio: &[f32], rate: u32, order: usize, hop: usize, window: Option<usize>) -> Lpc {
    let hop = hop.max(1);
    let window = window.unwrap_or(2 * hop).max(order + 1);
    let n_hops = audio.len() / hop;
    let pad = window.saturating_sub(hop) / 2;
    let mut padded = vec![0.0f64; audio.len() + 2 * pad];
    for (d, s) in padded[pad..].iter_mut().zip(audio) {
        *d = *s as f64;
    }
    let mut pre = vec![0.0f64; padded.len()];
    let mut last = 0.0;
    for (d, s) in pre.iter_mut().zip(&padded) {
        *d = s - PRE_EMPHASIS * last;
        last = *s;
    }
    let hann: Vec<f64> = (0..window)
        .map(|n| 0.5 * (1.0 - (TAU * n as f64 / window as f64).cos()))
        .collect();
    let mut coeffs = vec![0.0f64; n_hops * (order + 1)];
    let mut gain = vec![0.0f32; n_hops];
    let mut frame = vec![0.0f64; window];
    for hop_i in 0..n_hops {
        let start = hop_i * hop;
        for (k, (f, w)) in frame.iter_mut().zip(&hann).enumerate() {
            *f = pre.get(start + k).copied().unwrap_or(0.0) * w;
        }
        let r: Vec<f64> = (0..=order)
            .map(|lag| {
                frame[..window.saturating_sub(lag)]
                    .iter()
                    .zip(&frame[lag..])
                    .map(|(a, b)| a * b)
                    .sum()
            })
            .collect();
        let Some(a) = levinson(&r, order) else {
            continue;
        };
        let mut sq = 0.0f64;
        for i in 0..window {
            let e: f64 = a
                .iter()
                .take(i + 1)
                .enumerate()
                .map(|(j, c)| c * frame[i - j])
                .sum();
            sq += e * e;
        }
        coeffs[hop_i * (order + 1)..(hop_i + 1) * (order + 1)].copy_from_slice(&a);
        gain[hop_i] = (sq / window as f64).sqrt() as f32;
    }
    Lpc {
        order,
        hop,
        rate,
        coeffs,
        gain,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Complex {
    re: f64,
    im: f64,
}

impl Complex {
    const ONE: Self = Self { re: 1.0, im: 0.0 };

    fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }
}

impl std::ops::Add for Complex {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.re + o.re, self.im + o.im)
    }
}

impl std::ops::Sub for Complex {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.re - o.re, self.im - o.im)
    }
}

impl std::ops::Mul for Complex {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        Self::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }
}

impl std::ops::Div for Complex {
    type Output = Self;
    fn div(self, o: Self) -> Self {
        let d = o.re * o.re + o.im * o.im;
        Self::new(
            (self.re * o.re + self.im * o.im) / d,
            (self.im * o.re - self.re * o.im) / d,
        )
    }
}

/// The roots of the monic polynomial z^p + a\[1\] z^(p-1) + ... + a\[p\] (`a[0]` is 1) by Durand-Kerner iteration.
fn roots(a: &[f64]) -> Vec<Complex> {
    let p = a.len().saturating_sub(1);
    let eval = |z: Complex| {
        a[1..]
            .iter()
            .fold(Complex::ONE, |acc, c| acc * z + Complex::new(*c, 0.0))
    };
    // starts on a circle inside the unit circle, turned off the real axis so no start is a conjugate of another
    let mut z: Vec<Complex> = (0..p)
        .map(|k| {
            let angle = TAU * k as f64 / p as f64 + 0.4;
            Complex::new(0.9 * angle.cos(), 0.9 * angle.sin())
        })
        .collect();
    for _ in 0..500 {
        let mut moved = 0.0f64;
        for k in 0..p {
            let zk = z[k];
            let den = z
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != k)
                .fold(Complex::ONE, |d, (_, zj)| d * (zk - *zj));
            if den.re == 0.0 && den.im == 0.0 {
                continue;
            }
            let step = eval(zk) / den;
            z[k] = zk - step;
            moved = moved.max(step.abs());
        }
        if moved < 1e-14 {
            break;
        }
    }
    z
}

/// Formant tracks: per frame, `n_waves` frequencies (Hz, ascending; 0 marks an unused slot) and magnitudes.
#[derive(Clone, Debug, PartialEq)]
pub struct Tracks {
    pub n_waves: usize,
    /// Seconds from one frame to the next.
    pub hop_s: f64,
    /// Frames by waves, row by row.
    pub hz: Vec<f32>,
    pub mag: Vec<f32>,
}

impl Tracks {
    /// The tracks of a fit: `order / 2` waves (lpc.rs `lpc_coefficients_to_frequencies`).
    pub fn from_lpc(lpc: &Lpc) -> Self {
        let n = lpc.order / 2;
        let rate = lpc.rate as f64;
        let mut hz = vec![0.0f32; lpc.frames() * n];
        let mut mag = vec![0.0f32; lpc.frames() * n];
        for f in 0..lpc.frames() {
            let row = lpc.row(f);
            if row[0] == 0.0 || n == 0 {
                continue;
            }
            let gain = lpc.gain[f] as f64;
            let mut found: Vec<(f64, f64)> = roots(row)
                .into_iter()
                .filter_map(|z| {
                    let mut angle = z.im.atan2(z.re);
                    // the angle pi is a real root, like 0; upstream turns it negative so the filter drops it
                    if angle >= PI - 1e-3 {
                        angle = -angle;
                    }
                    // a root on or outside the unit circle would give an unbounded magnitude; 1e-3 caps it at 1000 × gain
                    (angle >= 1e-3).then(|| (angle, gain / (1.0 - z.abs()).max(1e-3)))
                })
                .collect();
            found.sort_by(|a, b| a.0.total_cmp(&b.0));
            found.truncate(n);
            for (i, (angle, m)) in found.into_iter().enumerate() {
                hz[f * n + i] = (angle * rate / TAU) as f32;
                mag[f * n + i] = m as f32;
            }
        }
        Self {
            n_waves: n,
            hop_s: lpc.hop as f64 / rate,
            hz,
            mag,
        }
    }

    pub fn frames(&self) -> usize {
        self.hz.len().checked_div(self.n_waves).unwrap_or(0)
    }

    /// Snaps every frequency to the scale's nearest note.
    pub fn quantize(&mut self, scale: Scale) {
        let notes = scale.notes_hz();
        for f in &mut self.hz {
            *f = quantize_hz(*f, &notes);
        }
    }

    /// Lowers the first wave by `width` octaves and the last by none, the ones between by a straight line
    /// (music.rs `add_depth`): a deeper, wider choir.
    pub fn add_depth(&mut self, width: f32) {
        let n = self.n_waves;
        if n <= 1 {
            return;
        }
        for frame in self.hz.chunks_exact_mut(n) {
            for (i, f) in frame.iter_mut().enumerate() {
                let fraction = i as f32 / (n - 1) as f32;
                *f *= 0.5f32.powf(width * (1.0 - fraction));
            }
        }
    }

    /// Moves every wave by `semitones`.
    pub fn transpose(&mut self, semitones: f32) {
        let ratio = 2f32.powf(semitones / 12.0);
        for f in &mut self.hz {
            *f *= ratio;
        }
    }
}

/// The RMS of `x` (0 when empty).
pub fn rms(x: &[f32]) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|v| (*v as f64) * (*v as f64)).sum::<f64>() / x.len() as f64).sqrt() as f32
}

/// Sings `tracks` at `rate` with `wave` (a function of the phase in radians, `f32::sin` for sines). With
/// `target_rms`, the summed waves are brought to that RMS before the atan. Fewer than two frames give nothing
/// (upstream panics); the output is `(frames - 1) × hop` long.
pub fn synthesize(
    tracks: &Tracks,
    rate: u32,
    wave: impl Fn(f32) -> f32,
    target_rms: Option<f32>,
) -> Vec<f32> {
    let frames = tracks.frames();
    let n = tracks.n_waves;
    if frames < 2 || n == 0 {
        return Vec::new();
    }
    let hop = tracks.hop_s * rate as f64;
    let len = ((frames - 1) as f64 * hop).round() as usize;
    // a slot at or above half the rate would fold back down as an alias, so it is silent, like 0 Hz
    let nyquist = 0.5 * rate as f64;
    let audible = |f: f32| f.is_finite() && f > 0.0 && (f as f64) < nyquist;
    let mags: Vec<f64> = tracks
        .mag
        .iter()
        .zip(&tracks.hz)
        .map(|(m, f)| {
            if audible(*f) {
                *m as f64 / n as f64 / equal_loudness_compensation(*f) as f64
            } else {
                0.0
            }
        })
        .collect();
    let mut out = vec![0.0f64; len];
    for w in 0..n {
        let mut phase = 0.0f64;
        for (i, o) in out.iter_mut().enumerate() {
            let pos = i as f64 / hop;
            let k = (pos as usize).min(frames - 2);
            let frac = pos - k as f64;
            // at an onset (silent in frame k, sounding in k + 1) the magnitude ramps up under frame k + 1's
            // frequency, so the phase moves and the ramp is a tone, not a DC step
            let Some(f) = [tracks.hz[k * n + w], tracks.hz[(k + 1) * n + w]]
                .into_iter()
                .find(|f| audible(*f))
            else {
                continue;
            };
            phase = (phase + TAU * f as f64 / rate as f64) % TAU;
            let m = mags[k * n + w] * (1.0 - frac) + mags[(k + 1) * n + w] * frac;
            *o += wave(phase as f32) as f64 * m;
        }
    }
    if let Some(target) = target_rms {
        let now = (out.iter().map(|v| v * v).sum::<f64>() / len as f64).sqrt();
        if now > 0.0 {
            let g = target as f64 / now;
            for v in &mut out {
                *v *= g;
            }
        }
    }
    out.iter().map(|v| (v.atan() * 2.0 / PI) as f32).collect()
}

/// The formant tracks of `voice` at upstream's settings: order `2 × n_waves`, [`default_hop`], a window of two
/// hops.
pub fn analyse(voice: &[f32], rate: u32, n_waves: usize) -> Tracks {
    Tracks::from_lpc(&fit_lpc(voice, rate, 2 * n_waves, default_hop(rate), None))
}

/// Sine-wave speech of `voice` at its own rate: `n_waves` waves of `wave` on its formants, snapped to `scale` when
/// one is given, at the voice's RMS before the atan.
pub fn sws(
    voice: &[f32],
    rate: u32,
    scale: Option<Scale>,
    n_waves: usize,
    wave: impl Fn(f32) -> f32,
) -> Vec<f32> {
    let mut tracks = analyse(voice, rate, n_waves);
    if let Some(scale) = scale {
        tracks.quantize(scale);
    }
    synthesize(&tracks, rate, wave, Some(rms(voice)))
}

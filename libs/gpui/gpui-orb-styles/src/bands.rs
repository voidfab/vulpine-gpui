//! A real band tap of played audio, for [`crate::OrbFace::set_bands`] and the Spectrogram look. The same algorithm as
//! the Glyph page's `estimateBands`, so a picture drawn here from a synthetic clip is the picture the page's tap draws.
//!
//! One Hann-windowed FFT of the newest 2048 samples, its power summed into [`BANDS`] log-spaced bands from [`LOW_HZ`]
//! to [`HIGH_HZ`] (a band narrower than a bin reads its nearest bin), each band's amplitude in dBFS mapped onto 0..1
//! over [`FLOOR_DB`]..[`CEIL_DB`] (a full-scale sine reads 0 dB, a bin-centred one lights its own band alone). The FFT
//! is a plain radix-2 written here. A host runs it off its audio thread, on samples it already played; a silent frame
//! is all zeros and a frame too short to read is `None`.

/// How many bands a frame holds.
pub const BANDS: usize = 16;
/// The span the bands cover, Hz (log-spaced).
pub const LOW_HZ: f64 = 80.0;
pub const HIGH_HZ: f64 = 5000.0;
/// The amplitudes (dBFS) that read 0 and 1.
pub const FLOOR_DB: f64 = -60.0;
pub const CEIL_DB: f64 = -6.0;
/// The window the transform reads, samples.
pub const WINDOW: usize = 2048;
/// A frame whose RMS is under this is silence (all zeros).
const GATE: f64 = 0.001;

/// The lower edge of band `i` (`i` = [`BANDS`] gives the top edge), Hz.
pub fn edge_hz(i: usize) -> f64 {
    LOW_HZ * (HIGH_HZ / LOW_HZ).powf(i as f64 / BANDS as f64)
}

/// The geometric centre of band `i`, Hz.
pub fn centre_hz(i: usize) -> f64 {
    (edge_hz(i) * edge_hz(i + 1)).sqrt()
}

/// In-place radix-2 FFT of `re`/`im` (length a power of two).
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0, 0.0);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let next = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = next;
            }
        }
        len <<= 1;
    }
}

/// The band energies (0..1, low band first) of the newest [`WINDOW`] samples of `pcm` (mono, -1..1) at `rate` Hz:
/// all zeros when silent, `None` when `pcm` is shorter than the window or the rate is no rate.
pub fn estimate(pcm: &[f32], rate: f32) -> Option<[f32; BANDS]> {
    if rate.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || pcm.len() < WINDOW {
        return None;
    }
    let frame = &pcm[pcm.len() - WINDOW..];
    let rms = (frame.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / WINDOW as f64).sqrt();
    if rms < GATE {
        return Some([0.0; BANDS]);
    }
    let mut re: Vec<f64> = frame
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / WINDOW as f64).cos();
            f64::from(*s) * hann
        })
        .collect();
    let mut im = vec![0.0; WINDOW];
    fft(&mut re, &mut im);
    // a bin's amplitude for a bin-centred sine of amplitude A is A (Hann: sum of the window is N/2); a sine's two
    // neighbours at half amplitude make the power sum 1.5 A^2, divided out below
    let power = |k: usize| (re[k] * re[k] + im[k] * im[k]) * (4.0 / WINDOW as f64).powi(2);
    let bin_hz = f64::from(rate) / WINDOW as f64;
    let top = WINDOW / 2 - 1;
    let mut out = [0.0f32; BANDS];
    for (i, slot) in out.iter_mut().enumerate() {
        let (lo, hi) = (edge_hz(i), edge_hz(i + 1));
        let first = ((lo / bin_hz).ceil() as usize).max(1);
        let last = (((hi / bin_hz).ceil() as usize).saturating_sub(1)).min(top);
        let sum = if first <= last {
            (first..=last).map(power).sum::<f64>()
        } else {
            // narrower than a bin: the nearest bin to the centre speaks for it
            power(((centre_hz(i) / bin_hz).round() as usize).clamp(1, top))
        };
        let db = 10.0 * (sum / 1.5).max(1e-12).log10();
        *slot = ((db - FLOOR_DB) / (CEIL_DB - FLOOR_DB)).clamp(0.0, 1.0) as f32;
    }
    Some(out)
}

/// A voiced spectrum painted as bands from a level and a pitch position, for a host with no band tap (the
/// Spectrogram's earlier model, kept so a face that is told no bands still draws a voice): harmonics at k x f0 fall
/// away with k; `pitch` is the 0..1 position of [`crate::pitch_position`], `None` an unvoiced sound (noise, brighter
/// toward the top).
pub fn voiced(level: f64, pitch: Option<f64>) -> [f32; BANDS] {
    let level = level.clamp(0.0, 1.0);
    let mut out = [0.0f32; BANDS];
    if level <= 0.0 {
        return out;
    }
    let span = (HIGH_HZ / LOW_HZ).ln();
    for (i, slot) in out.iter_mut().enumerate() {
        let y = (i as f64 + 0.5) / BANDS as f64;
        let s = match pitch {
            Some(p) => {
                let lnf0 =
                    p.clamp(0.0, 1.0) * (crate::face::PITCH_HZ.1 / crate::face::PITCH_HZ.0).ln();
                (1..=14)
                    .map(|k| {
                        let d = (y * span - (lnf0 + f64::from(k).ln())) / 0.15;
                        (-d * d).exp() * 0.8f64.powi(k - 1)
                    })
                    .sum::<f64>()
                    .min(1.0)
            }
            None => 0.35 * (0.25 + 0.75 * y),
        };
        *slot = (s * level) as f32;
    }
    out
}

#[cfg(test)]
#[path = "bands_tests.rs"]
mod tests;

//! A cheap fundamental-frequency estimate of played audio, for [`crate::OrbFace::set_pitch`]. The same algorithm as the
//! Glyph page's `estimatePitch`, so a picture drawn here from a synthetic clip is the picture the page's estimate
//! draws.
//!
//! YIN (de Cheveigne and Kawahara, 2002; an algorithm, written here): the difference function over the newest 256 to
//! 512 decimated samples, its cumulative-mean normalisation, the first dip under 0.15 taken down to its floor (a vowel
//! whose second harmonic is the loudest still reads its fundamental), a parabola through the three points around it.
//! A frame under the RMS gate, or with no dip under 0.35, has no pitch: silence, noise or an unvoiced sound. The frame
//! is first averaged down toward 12 kHz; a host runs this off its audio thread, on samples it already played.

/// The lowest and highest fundamental reported, Hz (a speaking voice and its high end).
pub const MIN_HZ: f64 = 70.0;
pub const MAX_HZ: f64 = 1000.0;
const TARGET_RATE: f64 = 12_000.0;
const WINDOW: usize = 512;
/// The fewest decimated samples a difference is summed over: about three periods of the lowest pitch.
const MIN_WINDOW: usize = 256;
const DIP: f32 = 0.15;
const VOICED: f32 = 0.35;
const GATE: f32 = 0.01;

/// The pitch (Hz) of the voice in the newest samples of `pcm` (mono, -1..1) at `rate` Hz, `None` when it is silent,
/// unvoiced or noise (or `pcm` is too short to tell).
pub fn estimate(pcm: &[f32], rate: f32) -> Option<f64> {
    if rate.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    let step = ((f64::from(rate) / TARGET_RATE).floor() as usize).max(1);
    let rate = f64::from(rate) / step as f64;
    let max_tau = WINDOW.min((rate / MIN_HZ).floor() as usize);
    let min_tau = ((rate / MAX_HZ).floor() as usize).max(2);
    let window = WINDOW.min((pcm.len() / step).saturating_sub(max_tau + 1));
    if window < MIN_WINDOW {
        return None;
    }
    let from = pcm.len() - (window + max_tau + 1) * step;
    let x: Vec<f32> = (0..window + max_tau + 1)
        .map(|i| {
            pcm[from + i * step..from + (i + 1) * step]
                .iter()
                .sum::<f32>()
                / step as f32
        })
        .collect();
    let energy: f32 = x.iter().map(|v| v * v).sum();
    if (energy / x.len() as f32).sqrt() < GATE {
        return None;
    }
    let mut d = vec![0.0f32; max_tau + 1];
    for (tau, slot) in d.iter_mut().enumerate().skip(1) {
        *slot = x[..window]
            .iter()
            .zip(&x[tau..])
            .map(|(a, b)| (a - b) * (a - b))
            .sum();
    }
    // the cumulative mean normalised difference
    let mut running = 0.0f32;
    for (tau, slot) in d.iter_mut().enumerate().skip(1) {
        running += *slot;
        *slot = if running > 0.0 {
            *slot * tau as f32 / running
        } else {
            1.0
        };
    }
    let mut best = None;
    let mut tau = min_tau;
    while tau < max_tau {
        if d[tau] < DIP {
            while tau + 1 < max_tau && d[tau + 1] < d[tau] {
                tau += 1;
            }
            best = Some(tau);
            break;
        }
        tau += 1;
    }
    let best = match best {
        Some(t) => t,
        None => {
            let low = (min_tau..max_tau).min_by(|a, b| d[*a].total_cmp(&d[*b]))?;
            if d[low] >= VOICED {
                return None;
            }
            low
        }
    };
    let mut tau = best as f64;
    if best > 1 && best < max_tau {
        let (a, b, c) = (
            f64::from(d[best - 1]),
            f64::from(d[best]),
            f64::from(d[best + 1]),
        );
        let bend = a - 2.0 * b + c;
        if bend > 0.0 {
            tau += (a - c) / (2.0 * bend);
        }
    }
    let hz = rate / tau;
    (MIN_HZ * 0.95..=MAX_HZ * 1.05).contains(&hz).then_some(hz)
}

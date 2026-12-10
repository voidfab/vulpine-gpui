//! The reference engine of the bisect: a phase vocoder with identity phase locking (Laroche and Dolson 1999,
//! "Improved phase vocoder time-scale modification of audio", written from the paper) that stretches the line by
//! the plan's ratio, then a resampler that reads the stretched line back at that ratio, so the pitch moves and the
//! timing does not. Offline only. It shares nothing with the PSOLA engine but the plan: no pitch marks, no grains,
//! no runs. It has its own faults, which are not PSOLA's: the formants move with the pitch (it resamples), and
//! moved sound is a little smeared in time (a 43 ms window).

use vulpine_gpui_music::analysis::fft;

const N: usize = 1024;
const HS: usize = 128;
/// Half the resampler's windowed sinc, in taps.
const TAPS: isize = 12;

fn hann(k: usize) -> f64 {
    0.5 - 0.5 * (std::f64::consts::TAU * k as f64 / N as f64).cos()
}

fn wrap(p: f64) -> f64 {
    let t = std::f64::consts::TAU;
    p - t * (p / t).round()
}

/// x with each frame's pitch moved from in_hz to out_hz (frames hop samples apart; 0 where there is no move).
pub fn shift(x: &[f32], hop: usize, in_hz: &[f32], out_hz: &[f32]) -> Vec<f32> {
    let n = x.len();
    // the ratio at every sample: the frames' ratios joined by straight lines in log
    let lr: Vec<f64> = in_hz
        .iter()
        .zip(out_hz)
        .map(|(a, b)| {
            if *a > 0.0 && *b > 0.0 {
                (*b as f64 / *a as f64).ln()
            } else {
                0.0
            }
        })
        .collect();
    let at = |i: usize| lr.get(i).copied().unwrap_or(0.0);
    // s[k]: where input sample k sits on the stretched line
    let mut s = vec![0.0f64; n + 1];
    for k in 0..n {
        let p = k as f64 / hop as f64;
        let i = p as usize;
        let l = at(i) + (at(i + 1) - at(i)) * (p - i as f64);
        s[k + 1] = s[k] + l.exp();
    }
    let len = s[n].ceil() as usize + N;
    let mut z = vec![0.0f64; len];
    let mut norm = vec![0.0f64; len];
    let half = N / 2;
    let (mut prev_in, mut prev_out) = (vec![0.0f64; half + 1], vec![0.0f64; half + 1]);
    let (mut re, mut im) = (vec![0.0f64; N], vec![0.0f64; N]);
    let (mut mag, mut ph, mut out_ph) = (
        vec![0.0f64; half + 1],
        vec![0.0f64; half + 1],
        vec![0.0f64; half + 1],
    );
    let mut cursor = 0usize;
    let mut last_c: Option<isize> = None;
    let mut frame = 0usize;
    loop {
        let sk = (frame * HS) as f64;
        if sk > s[n] {
            break;
        }
        // the input time under this stretched time
        while cursor < n && s[cursor + 1] <= sk {
            cursor += 1;
        }
        let span = (s[(cursor + 1).min(n)] - s[cursor]).max(1e-9);
        let c = (cursor as f64 + (sk - s[cursor]) / span).round() as isize;
        for k in 0..N {
            let i = c + k as isize - half as isize;
            let v = if i >= 0 && (i as usize) < n {
                x[i as usize] as f64
            } else {
                0.0
            };
            re[k] = v * hann(k);
            im[k] = 0.0;
        }
        fft(&mut re, &mut im);
        for b in 0..=half {
            mag[b] = re[b].hypot(im[b]);
            ph[b] = im[b].atan2(re[b]);
        }
        // nothing moved anywhere under the window: the frame keeps its own phases, so unmoved sound is a copy
        let lo = (c - half as isize).clamp(0, n as isize) as usize;
        let hi = (c + half as isize).clamp(0, n as isize) as usize;
        let still = ((s[hi] - s[lo]) - (hi - lo) as f64).abs() < 1e-6;
        match last_c {
            Some(pc) if !still && c > pc => {
                let ha = (c - pc) as f64;
                // peaks: larger than two neighbours either side
                let mut peaks: Vec<usize> = Vec::new();
                for b in 2..half - 1 {
                    if mag[b] > mag[b - 1]
                        && mag[b] > mag[b - 2]
                        && mag[b] >= mag[b + 1]
                        && mag[b] >= mag[b + 2]
                    {
                        peaks.push(b);
                    }
                }
                if peaks.is_empty() {
                    peaks.push(1);
                }
                for (i, p) in peaks.iter().enumerate() {
                    let w = std::f64::consts::TAU * *p as f64 / N as f64;
                    let inst = w + wrap(ph[*p] - prev_in[*p] - w * ha) / ha;
                    let peak_ph = prev_out[*p] + inst * HS as f64;
                    // the bins this peak leads: to the midpoint between it and its neighbours
                    let from = if i == 0 {
                        0
                    } else {
                        (peaks[i - 1] + *p) / 2 + 1
                    };
                    let to = if i + 1 == peaks.len() {
                        half
                    } else {
                        (*p + peaks[i + 1]) / 2
                    };
                    for b in from..=to {
                        out_ph[b] = peak_ph + ph[b] - ph[*p];
                    }
                }
            }
            _ => out_ph.copy_from_slice(&ph),
        }
        prev_in.copy_from_slice(&ph);
        prev_out.copy_from_slice(&out_ph);
        last_c = Some(c);
        // back to time: the inverse transform by the forward one on the conjugate
        for b in 0..=half {
            re[b] = mag[b] * out_ph[b].cos();
            im[b] = -mag[b] * out_ph[b].sin();
        }
        for b in 1..half {
            re[N - b] = re[b];
            im[N - b] = -im[b];
        }
        fft(&mut re, &mut im);
        let centre = frame * HS;
        for (k, v) in re.iter().enumerate() {
            let i = centre as isize + k as isize - half as isize;
            if i >= 0 && (i as usize) < len {
                let w = hann(k);
                z[i as usize] += v / N as f64 * w;
                norm[i as usize] += w * w;
            }
        }
        frame += 1;
    }
    for (v, w) in z.iter_mut().zip(&norm) {
        if *w > 1e-3 {
            *v /= *w;
        }
    }
    // read the stretched line back at the ratio: a Hann-windowed sinc
    (0..n)
        .map(|k| {
            let p = s[k];
            let base = p.floor() as isize;
            let frac = p - base as f64;
            let mut acc = 0.0;
            for t in -TAPS + 1..=TAPS {
                let i = base + t;
                if i < 0 || i as usize >= len {
                    continue;
                }
                let d = t as f64 - frac;
                let sinc = if d.abs() < 1e-9 {
                    1.0
                } else {
                    (std::f64::consts::PI * d).sin() / (std::f64::consts::PI * d)
                };
                let win = 0.5 + 0.5 * (std::f64::consts::PI * d / TAPS as f64).cos();
                acc += z[i as usize] * sinc * win;
            }
            acc as f32
        })
        .collect()
}

//! What the bisect measures, inside voiced runs only (runs of 80 ms or more, 20 ms in from each end, so nothing
//! here is about a run's edges): how the level flutters against the dry line at the rates heard as a chop
//! (10 to 40 Hz), and how even neighbouring periods are (their peaks' level and spacing).

use vulpine_gpui_music::pitch::{cents, PitchTrack};

/// The envelope's step: 2.5 ms, so the envelope is sampled 400 times a second.
const STEP_MS: f64 = 2.5;

#[derive(Default)]
pub struct Flutter {
    /// The 10 to 40 Hz part of the level, in dB RMS: the dry line's own, this render's own, and that of the
    /// render's level over the dry line's (what the render added).
    pub dry_db: f64,
    pub own_db: f64,
    pub added_db: f64,
    /// The added part within 25 ms of a plan step over 40 cents, within 25 ms of a frame changing between moved
    /// and not moved, and everywhere else.
    pub near_steps_db: f64,
    pub near_toggles_db: f64,
    pub elsewhere_db: f64,
    /// Neighbouring periods: the mean level change between their peaks in dB, and the mean change of their
    /// spacing as a share of the period, in percent (after taking out the plan's own glide).
    pub shimmer_db: f64,
    pub jitter_pct: f64,
    /// The same spacing change read another way: each cycle's length is the lag at which the waveform best
    /// matches itself one cycle on (no peaks involved).
    pub cycle_jitter_pct: f64,
    /// 20 log10(rms(dry) / rms(render - dry)).
    pub null_db: f64,
    pub steps_per_s: f64,
    pub toggles_per_s: f64,
}

/// The sample ranges judged: each voiced run of 80 ms or more, 20 ms in from each end.
pub fn interiors(tr: &PitchTrack) -> Vec<(usize, usize)> {
    let rate = tr.rate as usize;
    tr.voiced_runs()
        .into_iter()
        .filter(|r| (r.end - r.start) * tr.hop * 1000 / rate >= 80)
        .map(|r| {
            (
                r.start * tr.hop + rate / 50,
                (r.end - 1) * tr.hop - rate / 50,
            )
        })
        .collect()
}

/// The level in dB of the 20 ms centred on every step.
fn level_db(x: &[f32], rate: u32) -> Vec<f64> {
    let step = STEP_MS * rate as f64 / 1000.0;
    let half = rate as usize / 100;
    let mut sq = vec![0.0f64; x.len() + 1];
    for (i, v) in x.iter().enumerate() {
        sq[i + 1] = sq[i] + (*v as f64) * (*v as f64);
    }
    let n = (x.len() as f64 / step) as usize;
    (0..n)
        .map(|j| {
            let c = (j as f64 * step) as usize;
            let (a, b) = (c.saturating_sub(half), (c + half).min(x.len()));
            10.0 * ((sq[b] - sq[a]) / (b - a).max(1) as f64 + 1e-12).log10()
        })
        .collect()
}

/// The 10 to 40 Hz part of v at j: its 25 ms mean less its 100 ms mean. None when the 100 ms is not all inside a..b.
fn band(v: &[f64], j: usize, a: usize, b: usize) -> Option<f64> {
    if j < a + 20 || j + 20 >= b {
        return None;
    }
    let mean = |h: usize| v[j - h..=j + h].iter().sum::<f64>() / (2 * h + 1) as f64;
    Some(mean(5) - mean(20))
}

fn rms(v: &[f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    (v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64).sqrt()
}

/// The peaks of x one period apart from a to b (the period read from hz, frames hop apart), on the line low-passed
/// to its first harmonics so a period has one peak: each peak's time and height.
fn periods(x: &[f32], rate: u32, hop: usize, hz: &[f32], a: usize, b: usize) -> Vec<(f64, f64)> {
    // two one-pole low-passes at 700 Hz, run from 30 ms before a
    let k = 1.0 - (-std::f64::consts::TAU * 700.0 / rate as f64).exp();
    let from = a.saturating_sub(rate as usize * 3 / 100);
    let (mut y1, mut y2) = (0.0f64, 0.0f64);
    let lp: Vec<f64> = x[from..b.min(x.len())]
        .iter()
        .map(|v| {
            y1 += k * (*v as f64 - y1);
            y2 += k * (y1 - y2);
            y2
        })
        .collect();
    let at = |i: usize| lp[i - from];
    let period = |i: usize| {
        let f = hz.get((i + hop / 2) / hop).copied().unwrap_or(0.0);
        if f > 0.0 {
            Some(rate as f64 / f as f64)
        } else {
            None
        }
    };
    let argmax = |lo: usize, hi: usize| {
        let mut m = lo;
        for i in lo..hi {
            if at(i) > at(m) {
                m = i;
            }
        }
        m
    };
    let mut out = Vec::new();
    let Some(p0) = period(a) else { return out };
    let end = b.min(x.len()).saturating_sub(2);
    let mut m = argmax(a, (a + p0.ceil() as usize).min(end));
    loop {
        if m == 0 || m + 1 >= end || m <= from {
            break;
        }
        let (l, c, r) = (at(m - 1), at(m), at(m + 1));
        let den = l - 2.0 * c + r;
        let off = if den.abs() > 1e-15 {
            (0.5 * (l - r) / den).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        out.push((m as f64 + off, c.abs().max(1e-9)));
        let Some(p) = period(m) else { break };
        let lo = m + (0.8 * p) as usize;
        let hi = m + (1.2 * p).ceil() as usize + 1;
        if hi >= end || lo <= m {
            break;
        }
        m = argmax(lo, hi);
    }
    out
}

/// The normalised correlation of the len samples from a with the len samples from a + lag.
fn match_at(x: &[f32], a: usize, len: usize, lag: usize) -> f64 {
    let (mut ab, mut aa, mut bb) = (0.0f64, 1e-12f64, 1e-12f64);
    for i in 0..len {
        let (p, q) = (x[a + i] as f64, x[a + lag + i] as f64);
        ab += p * q;
        aa += p * p;
        bb += q * q;
    }
    ab / (aa * bb).sqrt()
}

/// The lag from lo to hi at which the cycle starting at a best matches the next one, to a fraction of a sample.
fn best_lag(x: &[f32], a: usize, len: usize, lo: usize, hi: usize) -> f64 {
    let mut best = lo;
    let mut top = f64::MIN;
    for lag in lo..=hi {
        let c = match_at(x, a, len, lag);
        if c > top {
            top = c;
            best = lag;
        }
    }
    if best > lo && best < hi {
        let (l, c, r) = (
            match_at(x, a, len, best - 1),
            top,
            match_at(x, a, len, best + 1),
        );
        let den = l - 2.0 * c + r;
        if den.abs() > 1e-12 {
            return best as f64 + (0.5 * (l - r) / den).clamp(-0.5, 0.5);
        }
    }
    best as f64
}

/// The length of each cycle of x from a to b: the lag (within a fifth of the period read from hz) at which a
/// cycle best matches the next.
fn cycles(x: &[f32], rate: u32, hop: usize, hz: &[f32], a: usize, b: usize) -> Vec<f64> {
    let mut out = Vec::new();
    let end = b.min(x.len());
    let mut p = a;
    loop {
        let f = hz.get((p + hop / 2) / hop).copied().unwrap_or(0.0);
        if f <= 0.0 {
            break;
        }
        let period = rate as f64 / f as f64;
        let len = period.round() as usize;
        let (lo, hi) = ((0.8 * period) as usize, (1.2 * period).ceil() as usize);
        if lo == 0 || p + hi + len + 1 >= end {
            break;
        }
        let lag = best_lag(x, p, len, lo, hi);
        out.push(lag);
        p += lag.round() as usize;
    }
    out
}

/// The spacing of neighbouring cycles against the mean of the spacings either side, as a share of it.
fn unevenness(t: &[f64], into: &mut Vec<f64>) {
    for w in t.windows(3) {
        into.push((w[1] - 0.5 * (w[0] + w[2])).abs() / w[1].max(1.0));
    }
}

/// How far the engine's way of setting pitch marks (the largest sample within a fifth of a period of where the
/// last mark and the tracked period predict) is from the waveform's own cycle (the best-matching lag from the
/// same mark): the RMS difference of the two spacings in samples, the mean period in samples, and the marks
/// judged. Inside the judged runs of the dry line.
pub fn mark_noise(x: &[f32], tr: &PitchTrack) -> (f64, f64, usize) {
    let rate = tr.rate;
    let hz: Vec<f32> = tr
        .frames
        .iter()
        .map(|f| if f.voiced { f.hz } else { 0.0 })
        .collect();
    let period = |i: usize| {
        let f = hz.get((i + tr.hop / 2) / tr.hop).copied().unwrap_or(0.0);
        (f > 0.0).then(|| rate as f64 / f as f64)
    };
    let argmax = |lo: usize, hi: usize| {
        let mut m = lo;
        for i in lo..hi {
            if x[i] > x[m] {
                m = i;
            }
        }
        m
    };
    let fine = |m: usize| {
        let (l, c, r) = (x[m - 1] as f64, x[m] as f64, x[m + 1] as f64);
        let den = l - 2.0 * c + r;
        m as f64
            + if den.abs() > 1e-12 {
                (0.5 * (l - r) / den).clamp(-0.5, 0.5)
            } else {
                0.0
            }
    };
    let (mut sq, mut n, mut periods) = (0.0f64, 0usize, 0.0f64);
    for (a, b) in interiors(tr) {
        let Some(p0) = period(a) else { continue };
        let mut m = argmax(a, a + p0.ceil() as usize);
        while let Some(p) = period(m) {
            let w = (p / 5.0).max(1.0);
            let pred = m as f64 + p;
            let lo = ((pred - w).ceil() as usize).max(m + ((p / 2.0) as usize).max(1));
            let hi = ((pred + w).floor() as usize + 1).max(lo + 1);
            let len = p.round() as usize;
            if hi + len + 2 >= b.min(x.len()) || m < len / 2 + 1 {
                break;
            }
            let next = argmax(lo, hi);
            let marks = fine(next) - fine(m);
            // the cycle centred on the mark against the one a lag on
            let own = best_lag(x, m - len / 2, len, lo - m, hi - 1 - m);
            sq += (marks - own).powi(2);
            periods += p;
            n += 1;
            m = next;
        }
    }
    let k = n.max(1) as f64;
    ((sq / k).sqrt(), periods / k, n)
}

/// out against dry: tr is the dry line's track and out_hz the pitch the render was given (0 where unvoiced; the
/// dry line's own pitch for the dry line).
pub fn flutter(dry: &[f32], out: &[f32], tr: &PitchTrack, out_hz: &[f32]) -> Flutter {
    let rate = tr.rate;
    let step = STEP_MS * rate as f64 / 1000.0;
    let (ld, lo) = (level_db(dry, rate), level_db(out, rate));
    let diff: Vec<f64> = ld.iter().zip(&lo).map(|(d, o)| o - d).collect();
    let frames = tr.frames.len().min(out_hz.len());
    let ratio_c = |i: usize| {
        if tr.frames[i].voiced && out_hz[i] > 0.0 {
            cents(out_hz[i], tr.frames[i].hz)
        } else {
            0.0
        }
    };
    // frames where the plan steps, and frames where it changes between moved (5 cents or more) and not
    let mut step_at = vec![false; frames];
    let mut toggle_at = vec![false; frames];
    let (mut voiced, mut steps, mut toggles) = (0usize, 0usize, 0usize);
    for i in 1..frames {
        if out_hz[i] > 0.0 && out_hz[i - 1] > 0.0 {
            voiced += 1;
            if cents(out_hz[i], out_hz[i - 1]).abs() > 40.0 {
                step_at[i] = true;
                steps += 1;
            }
            if (ratio_c(i).abs() >= 5.0) != (ratio_c(i - 1).abs() >= 5.0) {
                toggle_at[i] = true;
                toggles += 1;
            }
        }
    }
    let near = |flags: &[bool], sample: f64| {
        let f = (sample / tr.hop as f64) as isize;
        (f - 5..=f + 5).any(|i| i >= 0 && (i as usize) < flags.len() && flags[i as usize])
    };
    let (mut d_own, mut o_own, mut added) = (Vec::new(), Vec::new(), Vec::new());
    let (mut by_step, mut by_toggle, mut rest) = (Vec::new(), Vec::new(), Vec::new());
    let (mut shim, mut jit, mut cyc) = (Vec::new(), Vec::new(), Vec::new());
    for (a, b) in interiors(tr) {
        let (ja, jb) = (
            (a as f64 / step).ceil() as usize,
            (b as f64 / step) as usize,
        );
        for j in ja..jb.min(diff.len()) {
            let (Some(x), Some(y), Some(z)) = (
                band(&ld, j, ja, jb),
                band(&lo, j, ja, jb),
                band(&diff, j, ja, jb),
            ) else {
                continue;
            };
            d_own.push(x);
            o_own.push(y);
            added.push(z);
            let s = j as f64 * step;
            if near(&step_at, s) {
                by_step.push(z);
            } else if near(&toggle_at, s) {
                by_toggle.push(z);
            } else {
                rest.push(z);
            }
        }
        unevenness(&cycles(out, rate, tr.hop, out_hz, a, b), &mut cyc);
        let ps = periods(out, rate, tr.hop, out_hz, a, b);
        for w in ps.windows(2) {
            shim.push((20.0 * (w[1].1 / w[0].1).log10()).abs());
        }
        for w in ps.windows(4) {
            // the spacing's second difference: a steady glide leaves none
            let (t0, t1, t2) = (w[1].0 - w[0].0, w[2].0 - w[1].0, w[3].0 - w[2].0);
            jit.push((t1 - 0.5 * (t0 + t2)).abs() / t1.max(1.0));
        }
    }
    let mean = |v: &[f64]| {
        if v.is_empty() {
            0.0
        } else {
            v.iter().sum::<f64>() / v.len() as f64
        }
    };
    let err: f64 = dry
        .iter()
        .zip(out)
        .map(|(a, b)| ((a - b) as f64).powi(2))
        .sum::<f64>()
        + 1e-18;
    let sig: f64 = dry.iter().map(|a| (*a as f64).powi(2)).sum::<f64>() + 1e-18;
    let secs = voiced.max(1) as f64 * tr.hop as f64 / rate as f64;
    Flutter {
        dry_db: rms(&d_own),
        own_db: rms(&o_own),
        added_db: rms(&added),
        near_steps_db: rms(&by_step),
        near_toggles_db: rms(&by_toggle),
        elsewhere_db: rms(&rest),
        shimmer_db: mean(&shim),
        jitter_pct: 100.0 * mean(&jit),
        cycle_jitter_pct: 100.0 * mean(&cyc),
        null_db: 10.0 * (sig / err).log10(),
        steps_per_s: steps as f64 / secs,
        toggles_per_s: toggles as f64 / secs,
    }
}

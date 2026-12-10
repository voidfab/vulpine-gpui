//! The control for tune_probe: an older vulpine_gpui_music::tune, kept so the probe can put the
//! tune that was heard clipping syllable ends beside today's on the same line. Only its paths changed (crate:: to
//! vulpine_gpui_music::). Not used by anything else.
use vulpine_gpui_music::pitch::{cents, track, PitchParams, PitchTrack};
use vulpine_gpui_music::rng::Rng;
use vulpine_gpui_music::sws::{quantize_hz, Scale};

/// One note of a melody: from `start_s` for `secs`, at `hz`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub start_s: f32,
    pub secs: f32,
    pub hz: f32,
}

/// What the voice is pulled to.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// The nearest note of a scale, every frame.
    Scale(Scale),
    /// The note sounding at the frame's time; between notes the last one started (before the first: the first).
    Melody(Vec<Note>),
}

/// The tune's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct TuneParams {
    pub target: Target,
    /// The time constant of the pull onto the note; 0 snaps at once.
    pub retune_ms: f32,
    /// The depth of a seeded slow drift (a new random point every 50 ms, joined by straight lines), in cents.
    pub humanize_cents: f32,
    /// A vibrato's rate in Hz and depth in cents (0: none).
    pub vibrato_hz: f32,
    pub vibrato_cents: f32,
    /// The humanize drift's seed.
    pub seed: u64,
}

/// A tuned signal and its per-frame curves (frame `i` of `track`; 0 Hz where unvoiced).
#[derive(Clone, Debug, PartialEq)]
pub struct Tuned {
    pub audio: Vec<f32>,
    /// The input's track.
    pub track: PitchTrack,
    /// The note each frame is pulled to.
    pub target_hz: Vec<f32>,
    /// The pitch the output is given.
    pub output_hz: Vec<f32>,
}

/// The largest pitch move, either way, as a ratio.
const MAX_RATIO: f32 = 2.0;
/// Humanize's drift points, seconds apart.
const DRIFT_S: f32 = 0.05;

fn melody_note(notes: &[Note], t: f32) -> Option<f32> {
    if let Some(n) = notes
        .iter()
        .find(|n| t >= n.start_s && t < n.start_s + n.secs)
    {
        return Some(n.hz);
    }
    notes
        .iter()
        .filter(|n| n.start_s <= t)
        .max_by(|a, b| a.start_s.total_cmp(&b.start_s))
        .or_else(|| notes.first())
        .map(|n| n.hz)
}

/// Each frame's target note (0 where unvoiced).
fn targets(tr: &PitchTrack, target: &Target) -> Vec<f32> {
    let scale_notes = match target {
        Target::Scale(s) => s.notes_hz(),
        Target::Melody(_) => Vec::new(),
    };
    tr.frames
        .iter()
        .enumerate()
        .map(|(i, f)| {
            if !f.voiced {
                return 0.0;
            }
            match target {
                Target::Scale(_) => quantize_hz(f.hz, &scale_notes),
                Target::Melody(notes) => melody_note(notes, tr.time_s(i) as f32).unwrap_or(f.hz),
            }
        })
        .collect()
}

/// The output pitch per frame: the retune's pull from the voice onto `target_hz`, reset at each voiced run, plus
/// humanize and vibrato.
fn plan(tr: &PitchTrack, target_hz: &[f32], params: &TuneParams) -> Vec<f32> {
    let hop_s = tr.hop as f32 / tr.rate as f32;
    let alpha = if params.retune_ms <= 0.0 {
        1.0
    } else {
        1.0 - (-hop_s * 1000.0 / params.retune_ms).exp()
    };
    let secs = tr.frames.len() as f32 * hop_s;
    let mut rng = Rng::new(params.seed);
    let knots: Vec<f32> = (0..(secs / DRIFT_S) as usize + 2)
        .map(|_| rng.bipolar() * params.humanize_cents)
        .collect();
    let drift = |t: f32| {
        let p = t / DRIFT_S;
        let k = (p as usize).min(knots.len() - 2);
        let u = p - k as f32;
        knots[k] + (knots[k + 1] - knots[k]) * u
    };
    let mut out = vec![0.0f32; tr.frames.len()];
    let mut corr = 0.0f32;
    let mut was_voiced = false;
    for (i, f) in tr.frames.iter().enumerate() {
        if !f.voiced || target_hz[i] <= 0.0 {
            was_voiced = false;
            continue;
        }
        let goal = cents(target_hz[i], f.hz);
        if !was_voiced {
            corr = if alpha >= 1.0 { goal } else { 0.0 };
        }
        corr += alpha * (goal - corr);
        was_voiced = true;
        let t = i as f32 * hop_s;
        let wobble =
            drift(t) + params.vibrato_cents * (std::f32::consts::TAU * params.vibrato_hz * t).sin();
        out[i] = f.hz * 2f32.powf((corr + wobble) / 1200.0);
    }
    out
}

/// The pitch marks of one voiced run (frames `run`): one per period, on the largest sample near each prediction.
fn pitch_marks(x: &[f32], tr: &PitchTrack, run: std::ops::Range<usize>) -> Vec<usize> {
    let s0 = run.start * tr.hop;
    let s1 = ((run.end - 1) * tr.hop).min(x.len().saturating_sub(1));
    let period = |n: usize| -> f64 {
        let hz = tr.hz_at(n as f64).unwrap_or(tr.frames[run.start].hz);
        tr.rate as f64 / hz.max(1.0) as f64
    };
    let argmax = |a: usize, b: usize| -> usize {
        let b = b.min(x.len());
        (a..b).fold(a, |m, k| if x[k] > x[m] { k } else { m })
    };
    let mut marks = Vec::new();
    if s0 >= s1 {
        return marks;
    }
    let first = argmax(s0, s0 + period(s0).ceil() as usize);
    marks.push(first);
    loop {
        let prev = *marks.last().unwrap();
        let t = period(prev);
        let pred = prev as f64 + t;
        if pred > s1 as f64 {
            break;
        }
        let w = (t / 5.0).max(1.0);
        let lo = ((pred - w).ceil() as usize).max(prev + (t / 2.0) as usize);
        let hi = (pred + w).floor() as usize + 1;
        if lo >= hi.min(x.len()) {
            break;
        }
        marks.push(argmax(lo, hi));
    }
    marks
}

/// The half-window that fades a run in and out: 0 to 1 over `len` samples.
fn rise(k: usize, len: usize) -> f32 {
    0.5 - 0.5 * (std::f32::consts::PI * k as f32 / len.max(1) as f32).cos()
}

/// `a`'s sub-sample offset: the vertex of the parabola through the peak and its neighbours.
fn peak_offset(x: &[f32], a: usize) -> f64 {
    if a == 0 || a + 1 >= x.len() {
        return 0.0;
    }
    let (l, c, r) = (x[a - 1] as f64, x[a] as f64, x[a + 1] as f64);
    let den = l - 2.0 * c + r;
    if den.abs() > 1e-12 {
        (0.5 * (l - r) / den).clamp(-0.5, 0.5)
    } else {
        0.0
    }
}

/// Overlap-adds one run's grains into `wet` and marks the samples it covers in `cover`. `hz_at(t)` gives the
/// input's and the output's pitch at sample time `t`.
fn psola_run(
    x: &[f32],
    marks: &[usize],
    hz_at: impl Fn(f64) -> (f32, f32),
    rate: u32,
    wet: &mut [f32],
    cover: &mut [f32],
) {
    let k_last = marks.len() - 1;
    let left = |k: usize| {
        if k > 0 {
            marks[k] - marks[k - 1]
        } else {
            marks[1] - marks[0]
        }
    };
    let right = |k: usize| {
        if k < k_last {
            marks[k + 1] - marks[k]
        } else {
            marks[k] - marks[k - 1]
        }
    };
    // each mark's epoch to a fraction of a sample, so a grain lands where its period starts, not on the nearest sample
    let epochs: Vec<f64> = marks
        .iter()
        .map(|a| *a as f64 + peak_offset(x, *a))
        .collect();
    let n = x.len();
    // the cover: a rising half-window before the first mark, 1 through the run, a falling one after the last
    let (a0, l0) = (marks[0], left(0));
    for k in 0..l0 {
        if let Some(i) = (a0 + k).checked_sub(l0) {
            cover[i] = cover[i].max(rise(k, l0));
        }
    }
    for c in cover.iter_mut().take(marks[k_last] + 1).skip(a0) {
        *c = 1.0;
    }
    let (ak, rk) = (marks[k_last], right(k_last));
    for k in 1..=rk {
        if ak + k < n {
            cover[ak + k] = cover[ak + k].max(1.0 - rise(k, rk));
        }
    }
    // one grain with its epoch on t; returns the output period at t
    let mut place = |t: f64| -> f64 {
        // the analysis epoch nearest t
        let j = epochs.partition_point(|e| *e <= t);
        let k = match j {
            0 => 0,
            _ if j > k_last => k_last,
            _ if t - epochs[j - 1] <= epochs[j] - t => j - 1,
            _ => j,
        };
        let (l, r) = (left(k), right(k));
        let (in_hz, out_hz) = hz_at(t);
        let ratio = (out_hz / in_hz).clamp(1.0 / MAX_RATIO, MAX_RATIO);
        let gain = 1.0 / ratio.sqrt();
        let pos = t - (epochs[k] - marks[k] as f64);
        let base = pos.floor();
        let frac = (pos - base) as f32;
        let base = base as isize;
        let a = marks[k] as isize;
        for d in -(l as isize)..=(r as isize) {
            let src = a + d;
            if src < 0 || src as usize >= n {
                continue;
            }
            let w = if d <= 0 {
                rise((d + l as isize) as usize, l)
            } else {
                1.0 - rise(d as usize, r)
            };
            let v = x[src as usize] * w * gain;
            let at = base + d;
            if at >= 0 && (at as usize) < n {
                wet[at as usize] += v * (1.0 - frac);
            }
            if at + 1 >= 0 && ((at + 1) as usize) < n {
                wet[(at + 1) as usize] += v * frac;
            }
        }
        rate as f64 / (in_hz * ratio) as f64
    };
    // Synthesis epochs are laid from the run's middle epoch both ways: the first epochs sit in the onset, where the
    // waveform is still building and its peak is not yet where the steady periods put theirs, so an anchor there
    // would shift every grain after it.
    let anchor = epochs[k_last / 2];
    let mut t = anchor;
    while t <= epochs[k_last] + 0.5 {
        t += place(t);
    }
    let period_at = |t: f64| {
        let (in_hz, out_hz) = hz_at(t);
        rate as f64 / (in_hz * (out_hz / in_hz).clamp(1.0 / MAX_RATIO, MAX_RATIO)) as f64
    };
    let mut t = anchor - period_at(anchor);
    while t >= epochs[0] - 0.5 {
        place(t);
        t -= period_at(t);
    }
}

/// Moves `x`'s pitch frame by frame to `output_hz` (0 where unvoiced) by TD-PSOLA; unvoiced audio passes untouched.
fn resynthesize(x: &[f32], tr: &PitchTrack, output_hz: &[f32]) -> Vec<f32> {
    let n = x.len();
    let mut wet = vec![0.0f32; n];
    let mut cover = vec![0.0f32; n];
    for run in tr.voiced_runs() {
        let marks = pitch_marks(x, tr, run.clone());
        if marks.len() < 3 {
            continue;
        }
        let (lo, hi) = (run.start as f64, (run.end - 1) as f64);
        let hz_at = |t: f64| {
            let p = (t / tr.hop as f64).clamp(lo, hi);
            let i = p.floor() as usize;
            let u = (p - i as f64) as f32;
            let j = (i + 1).min(run.end - 1);
            let lerp = |a: f32, b: f32| a + (b - a) * u;
            let input = lerp(tr.frames[i].hz, tr.frames[j].hz);
            let out = |k: usize| {
                if output_hz[k] > 0.0 {
                    output_hz[k]
                } else {
                    tr.frames[k].hz
                }
            };
            (input, lerp(out(i), out(j)))
        };
        psola_run(x, &marks, hz_at, tr.rate, &mut wet, &mut cover);
    }
    (0..n).map(|i| wet[i] + x[i] * (1.0 - cover[i])).collect()
}

fn tune_track(x: &[f32], tr: PitchTrack, params: &TuneParams, shift: impl Fn(f32) -> f32) -> Tuned {
    let base = targets(&tr, &params.target);
    let planned = plan(&tr, &base, params);
    let target_hz: Vec<f32> = base
        .iter()
        .map(|t| if *t > 0.0 { shift(*t) } else { 0.0 })
        .collect();
    let output_hz: Vec<f32> = planned
        .iter()
        .zip(base.iter().zip(&target_hz))
        .map(|(o, (b, t))| if *b > 0.0 { o * t / b } else { 0.0 })
        .collect();
    let audio = resynthesize(x, &tr, &output_hz);
    Tuned {
        audio,
        track: tr,
        target_hz,
        output_hz,
    }
}

/// Tunes `x` at `rate` by `params`. The output is as long as the input.
pub fn tune(x: &[f32], rate: u32, params: &TuneParams) -> Tuned {
    let tr = track(x, rate, &PitchParams::voice(rate));
    tune_track(x, tr, params, |t| t)
}

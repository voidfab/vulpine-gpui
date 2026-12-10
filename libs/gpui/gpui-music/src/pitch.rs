//! A frame pitch tracker: YIN's difference function (de Cheveigné and Kawahara 2002) with pYIN's probabilistic
//! thresholds and its pitch HMM (Mauch and Dixon 2014), written from the papers; std only, no model.
//!
//! Per frame (centred on sample `i × hop`, zero outside the signal):
//!
//! - YIN steps 2 and 3: the difference function d(τ) = Σ_j (x_j − x_{j+τ})² over a window of [`PitchParams::window`]
//!   samples, and its cumulative-mean normalisation d'(τ) = d(τ) / ((1/τ) Σ_{k≤τ} d(k)), so d' starts at 1 and dips
//!   towards 0 at the period and its multiples. Each lag's pairs are centred on the frame (half a lag either side),
//!   so a long lag is judged at the same time as a short one and a glide does not bias the estimate.
//! - pYIN stage 1: the troughs of d' between the shortest and longest period. For each of 100 thresholds s (0.01 to
//!   1.00) weighted by a Beta(2, 18) prior (mean 0.1), YIN's absolute-threshold rule picks the first trough below s and
//!   it gains that weight; when none is below s, the deepest trough gains the weight × 0.01. Each candidate's period
//!   is refined by a parabola through its neighbours (YIN step 5), then by a second pass over a window of two periods
//!   of the likeliest candidate (the nearest trough within 50 cents): a short window follows a fast glide closer. The
//!   candidates' weights sum to the frame's voicing probability, which is [`PitchFrame::confidence`].
//! - pYIN stage 2: an HMM over pitch bins 10 cents apart from `fmin` to `fmax`, each voiced and unvoiced. A voiced
//!   bin observes the weight of the candidates in it; every unvoiced bin observes (1 − the voicing probability) / bins.
//!   Pitch moves at most 25 bins a frame with a triangular weight, and voicing switches with probability 0.01. The
//!   Viterbi path says voiced or not; a voiced frame's f0 is the refined candidate nearest its bin (the bin's centre
//!   when no candidate is within 50 cents).
//!
//! A frame quieter than -60 dBFS RMS observes no candidate. Deterministic: no randomness anywhere.
//!
//! [`track`] reads a whole signal and keeps every frame's back-pointers for the Viterbi path: 4 bytes × 2 × bins per
//! frame, about 0.75 MB per second of signal with the voice settings at 24 kHz (200 frames a second, 474 bins).
//! [`StreamTracker`] is the same front end and the same HMM decided frame by frame with no look back (the forward
//! pass's best state at each frame), for a stream: it holds no path and allocates nothing after it is built.

use std::f64::consts::LN_2;

/// The tracker's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PitchParams {
    /// The lowest and highest f0 looked for, in Hz.
    pub fmin: f32,
    pub fmax: f32,
    /// Samples between frame centres.
    pub hop: usize,
    /// YIN's integration window in samples: at least the longest period.
    pub window: usize,
}

impl PitchParams {
    /// A speaking voice on a stream at `rate`: 90 Hz to 600 Hz, a 5 ms hop, a window of one longest period. The
    /// floor sets the stream's latency (see [`crate::stream`]); a frame under it reads as unvoiced and passes dry.
    pub fn speech(rate: u32) -> Self {
        let fmin = 90.0f32;
        Self {
            fmin,
            fmax: 600.0,
            hop: ((rate as f32 * 0.005).round() as usize).max(1),
            window: (rate as f32 / fmin).ceil() as usize,
        }
    }

    /// These settings made safe to run at `rate`: a floor of at least 20 Hz (and finite), a ceiling above the floor
    /// and under a quarter of the rate, a hop of at least one sample and a window of at least two.
    pub fn checked(&self, rate: u32) -> Self {
        let top = (rate as f32 / 4.0).max(40.0);
        let fmin = if self.fmin.is_finite() {
            self.fmin.clamp(20.0, top / 2.0)
        } else {
            20.0
        };
        let fmax = if self.fmax.is_finite() {
            self.fmax.clamp(fmin * 1.01, top.max(fmin * 1.01))
        } else {
            top.max(fmin * 1.01)
        };
        Self {
            fmin,
            fmax,
            hop: self.hop.max(1),
            window: self.window.max(2),
        }
    }

    /// The samples after a frame's centre that its estimate reads: half the window and half the longest lag.
    pub fn lookahead(&self, rate: u32) -> usize {
        let tau_max = (rate as f32 / self.fmin).ceil() as usize;
        self.window / 2 + tau_max / 2 + 2
    }

    /// A speaking or singing voice at `rate`: 65 Hz to 1 kHz, a 5 ms hop, a window of one longest period.
    pub fn voice(rate: u32) -> Self {
        let fmin = 65.0f32;
        Self {
            fmin,
            fmax: 1000.0,
            hop: ((rate as f32 * 0.005).round() as usize).max(1),
            window: (rate as f32 / fmin).ceil() as usize,
        }
    }
}

/// One frame's estimate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PitchFrame {
    /// f0 in Hz; 0 when unvoiced.
    pub hz: f32,
    pub voiced: bool,
    /// The voicing probability, 0..=1.
    pub confidence: f32,
}

/// The frames of one signal, frame `i` centred on sample `i × hop`.
#[derive(Clone, Debug, PartialEq)]
pub struct PitchTrack {
    pub rate: u32,
    pub hop: usize,
    pub frames: Vec<PitchFrame>,
}

impl PitchTrack {
    /// Frame `i`'s centre in seconds.
    pub fn time_s(&self, i: usize) -> f64 {
        (i * self.hop) as f64 / self.rate as f64
    }

    /// The runs of voiced frames as half-open frame ranges.
    pub fn voiced_runs(&self) -> Vec<std::ops::Range<usize>> {
        let mut runs = Vec::new();
        let mut start = None;
        for (i, f) in self.frames.iter().enumerate() {
            match (f.voiced, start) {
                (true, None) => start = Some(i),
                (false, Some(s)) => {
                    runs.push(s..i);
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(s) = start {
            runs.push(s..self.frames.len());
        }
        runs
    }

    /// f0 at `sample`, linearly interpolated between the voiced frames around it; `None` outside a voiced run.
    pub fn hz_at(&self, sample: f64) -> Option<f32> {
        let pos = sample / self.hop as f64;
        let i = pos.floor().max(0.0) as usize;
        let a = self.frames.get(i)?;
        let b = self.frames.get(i + 1);
        match b {
            Some(b) if a.voiced && b.voiced => {
                let u = (pos - i as f64) as f32;
                Some(a.hz + (b.hz - a.hz) * u)
            }
            _ if a.voiced => Some(a.hz),
            Some(b) if b.voiced => Some(b.hz),
            _ => None,
        }
    }
}

/// `a` over `b` in cents.
pub fn cents(a: f32, b: f32) -> f32 {
    1200.0 * (a / b).log2()
}

/// The pYIN thresholds and their Beta(2, 18) prior weights (normalised over the 100 points).
fn threshold_prior() -> ([f64; 100], [f64; 100]) {
    let s: [f64; 100] = std::array::from_fn(|i| (i + 1) as f64 / 100.0);
    // Beta(α = 2, β = 18): t^(α−1) (1 − t)^(β−1)
    let mut w: [f64; 100] = std::array::from_fn(|i| s[i] * (1.0 - s[i]).powi(17));
    let sum: f64 = w.iter().sum();
    for v in &mut w {
        *v /= sum;
    }
    (s, w)
}

/// The weight a candidate gains when no trough is below a threshold (pYIN's p_a).
const NO_TROUGH: f64 = 0.01;
/// The HMM's pitch resolution, cents per bin, and its largest move per frame in bins.
const BIN_CENTS: f64 = 10.0;
const MAX_MOVE: usize = 25;
/// The chance a frame changes voicing.
const SWITCH: f64 = 0.01;
/// Frames under this RMS observe nothing.
const SILENCE_RMS: f64 = 1e-3;

/// Where a frame's samples come from: a slice, or a stream's ring. Outside the signal reads 0.
pub(crate) trait Samples {
    fn at(&self, k: isize) -> f64;
}

impl Samples for [f32] {
    fn at(&self, k: isize) -> f64 {
        if k < 0 {
            0.0
        } else {
            self.get(k as usize).copied().unwrap_or(0.0) as f64
        }
    }
}

/// One frame's working memory, sized once for the longest lag so a frame allocates nothing.
pub(crate) struct Yin {
    dn: Vec<f64>,
    troughs: Vec<(f64, f64)>,
    fine: Vec<(f64, f64)>,
    weight: Vec<f64>,
    /// The frame's candidates: (f0 in Hz, weight).
    pub(crate) cands: Vec<(f64, f64)>,
    prior: ([f64; 100], [f64; 100]),
}

impl Yin {
    pub(crate) fn new(rate: u32, params: &PitchParams) -> Self {
        let tau_max = (rate as f32 / params.fmin).ceil() as usize;
        Self {
            dn: vec![1.0; tau_max + 2],
            troughs: Vec::with_capacity(tau_max + 2),
            fine: Vec::with_capacity(tau_max + 2),
            weight: Vec::with_capacity(tau_max + 2),
            cands: Vec::with_capacity(tau_max + 2),
            prior: threshold_prior(),
        }
    }

    /// The cumulative-mean-normalised difference function d' of the w samples centred on centre into dn, lags
    /// 0..=tau_max + 1. Each lag compares the samples half a lag before and after the centre, so every lag is
    /// judged at the frame's own time (a window that starts at a fixed sample judges long lags later than short
    /// ones, a bias on a glide).
    fn normalised_difference<S: Samples + ?Sized>(&mut self, x: &S, centre: usize, w: usize) {
        self.dn[0] = 1.0;
        let mut running = 0.0f64;
        for tau in 1..self.dn.len() {
            let base = centre as isize - (w / 2) as isize - (tau / 2) as isize;
            let mut d = 0.0;
            for j in 0..w as isize {
                let e = x.at(base + j) - x.at(base + j + tau as isize);
                d += e * e;
            }
            running += d;
            self.dn[tau] = if running > 0.0 {
                d * tau as f64 / running
            } else {
                1.0
            };
        }
    }

    /// The troughs of dn between tau_min and tau_max: (lag refined by a parabola, d' at the trough).
    fn troughs_into(dn: &[f64], tau_min: usize, tau_max: usize, out: &mut Vec<(f64, f64)>) {
        out.clear();
        for tau in tau_min.max(1)..=tau_max {
            if dn[tau] < dn[tau - 1] && dn[tau] <= dn[tau + 1] {
                let (a, b, c) = (dn[tau - 1], dn[tau], dn[tau + 1]);
                let den = a - 2.0 * b + c;
                let shift = if den.abs() > 1e-12 {
                    (0.5 * (a - c) / den).clamp(-0.5, 0.5)
                } else {
                    0.0
                };
                out.push((tau as f64 + shift, b));
            }
        }
    }

    /// Fills cands with the pitch candidates of the frame centred on centre.
    pub(crate) fn candidates<S: Samples + ?Sized>(
        &mut self,
        x: &S,
        centre: usize,
        rate: u32,
        params: &PitchParams,
    ) {
        self.cands.clear();
        let tau_min = ((rate as f32 / params.fmax).floor() as usize).max(2);
        let tau_max = self.dn.len() - 2;
        let w = params.window;
        let lo = centre as isize - (w / 2) as isize;
        let mut energy = 0.0f64;
        for k in lo.max(0)..(centre + w / 2) as isize {
            let v = x.at(k);
            energy += v * v;
        }
        if (energy / w as f64).sqrt() < SILENCE_RMS {
            return;
        }
        self.normalised_difference(x, centre, w);
        let mut troughs = std::mem::take(&mut self.troughs);
        Self::troughs_into(&self.dn, tau_min, tau_max, &mut troughs);
        if !troughs.is_empty() {
            let deepest =
                troughs.iter().enumerate().fold(
                    0,
                    |best, (k, t)| if t.1 < troughs[best].1 { k } else { best },
                );
            self.weight.clear();
            self.weight.resize(troughs.len(), 0.0);
            let (s, p) = &self.prior;
            for (threshold, prior_weight) in s.iter().zip(p) {
                match troughs.iter().position(|t| t.1 < *threshold) {
                    Some(k) => self.weight[k] += prior_weight,
                    None => self.weight[deepest] += prior_weight * NO_TROUGH,
                }
            }
            // A second pass over a window of two periods of the likeliest candidate: a shorter window follows a
            // glide closer. Each candidate takes the period of the second pass's trough within 50 cents of it,
            // keeping its weight.
            let best =
                self.weight.iter().enumerate().fold(
                    0,
                    |b, (k, v)| {
                        if *v > self.weight[b] {
                            k
                        } else {
                            b
                        }
                    },
                );
            let floor = 2 * tau_min;
            let short = ((2.0 * troughs[best].0).ceil() as usize).clamp(floor, w.max(floor));
            self.normalised_difference(x, centre, short);
            let mut fine = std::mem::take(&mut self.fine);
            Self::troughs_into(&self.dn, tau_min, tau_max, &mut fine);
            for (t, w) in troughs.iter().zip(&self.weight) {
                if *w <= 0.0 {
                    continue;
                }
                let tau = fine
                    .iter()
                    .map(|f| f.0)
                    .filter(|f| (1200.0 * (f / t.0).log2()).abs() <= 50.0)
                    .min_by(|a, b| (a - t.0).abs().total_cmp(&(b - t.0).abs()))
                    .unwrap_or(t.0);
                self.cands.push((rate as f64 / tau, *w));
            }
            self.fine = fine;
        }
        self.troughs = troughs;
    }
}

/// pYIN's pitch HMM, one forward step at a time: 2 × bins states, [0, bins) voiced and [bins, 2 bins) unvoiced.
pub(crate) struct Hmm {
    bins: usize,
    fmin: f64,
    fmax: f64,
    log_move: Vec<f64>,
    log_stay: f64,
    log_switch: f64,
    delta: Vec<f64>,
    next: Vec<f64>,
    obs: Vec<f64>,
    voiced_obs: Vec<f64>,
    started: bool,
}

const FLOOR: f64 = -1e3;

fn ln_or_floor(p: f64) -> f64 {
    if p > 0.0 {
        p.ln()
    } else {
        FLOOR
    }
}

impl Hmm {
    pub(crate) fn new(params: &PitchParams) -> Self {
        let fmin = params.fmin as f64;
        let bins = ((1200.0 * (params.fmax as f64 / fmin).log2() / BIN_CENTS).floor() as usize) + 1;
        // the triangular pitch move, normalised over its full width
        let norm: f64 = (0..=2 * MAX_MOVE)
            .map(|k| (MAX_MOVE + 1 - k.abs_diff(MAX_MOVE)) as f64)
            .sum();
        let states = 2 * bins;
        Self {
            bins,
            fmin,
            fmax: params.fmax as f64,
            log_move: (0..=MAX_MOVE)
                .map(|d| ((MAX_MOVE + 1 - d) as f64 / norm).ln())
                .collect(),
            log_stay: (1.0 - SWITCH).ln(),
            log_switch: SWITCH.ln(),
            delta: vec![-(states as f64).ln(); states],
            next: vec![0.0; states],
            obs: vec![0.0; states],
            voiced_obs: vec![0.0; bins],
            started: false,
        }
    }

    pub(crate) fn states(&self) -> usize {
        2 * self.bins
    }

    fn bin_of(&self, hz: f64) -> usize {
        ((1200.0 * (hz / self.fmin).log2() / BIN_CENTS)
            .round()
            .max(0.0) as usize)
            .min(self.bins - 1)
    }

    fn bin_hz(&self, b: usize) -> f64 {
        self.fmin * (b as f64 * BIN_CENTS / 1200.0 * LN_2).exp()
    }

    /// One frame forward on its candidates; from, when given, takes each state's best previous state.
    pub(crate) fn step(&mut self, cands: &[(f64, f64)], mut from: Option<&mut [u32]>) {
        let bins = self.bins;
        let voicing: f64 = cands.iter().map(|c| c.1).sum::<f64>().min(1.0);
        self.voiced_obs.fill(0.0);
        for (hz, w) in cands {
            if (*hz >= self.fmin * 0.97) && (*hz <= self.fmax * 1.03) {
                let b = self.bin_of(*hz);
                self.voiced_obs[b] += w;
            }
        }
        let (voiced_side, unvoiced_side) = self.obs.split_at_mut(bins);
        for (o, v) in voiced_side.iter_mut().zip(&self.voiced_obs) {
            *o = ln_or_floor(*v);
        }
        unvoiced_side.fill(ln_or_floor((1.0 - voicing) / bins as f64));
        if !self.started {
            self.started = true;
            for (d, o) in self.delta.iter_mut().zip(&self.obs) {
                *d += o;
            }
            if let Some(from) = from.as_deref_mut() {
                from.fill(0);
            }
            return;
        }
        for to in 0..2 * bins {
            let (side, b) = (to / bins, to % bins);
            let lo = b.saturating_sub(MAX_MOVE);
            let hi = (b + MAX_MOVE).min(bins - 1);
            let mut best = f64::NEG_INFINITY;
            let mut arg = 0usize;
            for prev_side in 0..2 {
                let voicing_term = if prev_side == side {
                    self.log_stay
                } else {
                    self.log_switch
                };
                for pb in lo..=hi {
                    let s = prev_side * bins + pb;
                    let v = self.delta[s] + self.log_move[pb.abs_diff(b)] + voicing_term;
                    if v > best {
                        best = v;
                        arg = s;
                    }
                }
            }
            self.next[to] = best + self.obs[to];
            if let Some(from) = from.as_deref_mut() {
                from[to] = arg as u32;
            }
        }
        std::mem::swap(&mut self.delta, &mut self.next);
    }

    /// The likeliest state after the last step.
    pub(crate) fn best(&self) -> usize {
        (0..self.delta.len()).fold(0, |best, s| {
            if self.delta[s] > self.delta[best] {
                s
            } else {
                best
            }
        })
    }

    /// A long stream's scores drift down without bound; this brings the best back to 0 (the path is unchanged).
    pub(crate) fn renormalise(&mut self) {
        let top = self.delta[self.best()];
        for d in &mut self.delta {
            *d -= top;
        }
    }

    /// The frame a state stands for, given the frame's candidates.
    pub(crate) fn frame(&self, state: usize, cands: &[(f64, f64)]) -> PitchFrame {
        let voicing: f64 = cands.iter().map(|c| c.1).sum::<f64>().min(1.0);
        let mut f = PitchFrame {
            confidence: voicing as f32,
            ..PitchFrame::default()
        };
        if state < self.bins {
            let centre = self.bin_hz(state);
            let nearest = cands
                .iter()
                .map(|c| c.0)
                .fold(None, |best: Option<f64>, hz| {
                    let d = (1200.0 * (hz / centre).log2()).abs();
                    match best {
                        Some(b) if (1200.0 * (b / centre).log2()).abs() <= d => Some(b),
                        _ => Some(hz),
                    }
                });
            f.voiced = true;
            f.hz = match nearest {
                Some(hz) if (1200.0 * (hz / centre).log2()).abs() <= 50.0 => hz as f32,
                _ => centre as f32,
            };
        }
        f
    }
}

/// Tracks x at rate: one [`PitchFrame`] every params.hop samples, ceil(len / hop) of them. Settings out of range are
/// brought into it ([`PitchParams::checked`]); a rate of 0 gives no frame.
pub fn track(x: &[f32], rate: u32, params: &PitchParams) -> PitchTrack {
    let params = params.checked(rate);
    let hop = params.hop;
    if rate == 0 {
        return PitchTrack {
            rate,
            hop,
            frames: Vec::new(),
        };
    }
    let n_frames = x.len().div_ceil(hop);
    let mut yin = Yin::new(rate, &params);
    let mut hmm = Hmm::new(&params);
    let states = hmm.states();
    let mut cands: Vec<Vec<(f64, f64)>> = Vec::with_capacity(n_frames);
    let mut back: Vec<Vec<u32>> = Vec::with_capacity(n_frames);
    for i in 0..n_frames {
        yin.candidates(x, i * hop, rate, &params);
        let mut from = vec![0u32; states];
        hmm.step(&yin.cands, Some(&mut from));
        back.push(from);
        cands.push(yin.cands.clone());
    }
    let mut frames = vec![PitchFrame::default(); n_frames];
    if n_frames == 0 {
        return PitchTrack { rate, hop, frames };
    }
    let mut state = hmm.best();
    for t in (0..n_frames).rev() {
        frames[t] = hmm.frame(state, &cands[t]);
        state = back[t][state] as usize;
    }
    PitchTrack { rate, hop, frames }
}

/// The tracker for a stream: the same candidates and the same HMM as [`track`], each frame decided as it arrives
/// (the forward pass's likeliest state, no path kept). Nothing is allocated after new.
pub(crate) struct StreamTracker {
    pub(crate) params: PitchParams,
    rate: u32,
    yin: Yin,
    hmm: Hmm,
    frames: usize,
}

impl StreamTracker {
    pub(crate) fn new(rate: u32, params: &PitchParams) -> Self {
        let params = params.checked(rate.max(1));
        Self {
            yin: Yin::new(rate.max(1), &params),
            hmm: Hmm::new(&params),
            params,
            rate: rate.max(1),
            frames: 0,
        }
    }

    /// Decides the next frame (frame i is centred on sample i × hop) from x, which must hold the frame's lookahead.
    pub(crate) fn next<S: Samples + ?Sized>(&mut self, x: &S) -> PitchFrame {
        let centre = self.frames * self.params.hop;
        self.yin.candidates(x, centre, self.rate, &self.params);
        self.hmm.step(&self.yin.cands, None);
        self.frames += 1;
        if self.frames.is_multiple_of(256) {
            self.hmm.renormalise();
        }
        self.hmm.frame(self.hmm.best(), &self.yin.cands)
    }
}

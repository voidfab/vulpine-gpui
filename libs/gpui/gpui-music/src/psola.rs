//! TD-PSOLA as a causal machine (Moulines and Charpentier 1990, written from the paper): samples and decided pitch
//! frames go in, the retuned signal comes out a fixed number of samples later. [`crate::tune::tune`] runs it over a
//! whole signal and [`crate::stream::TuneStream`] over a stream. What comes out depends on the samples and the
//! frames alone, never on how they were cut into pushes: every step waits for what it reads, the steps are taken
//! in one order (a mark is set only when the next grain needs it), and a choice that depends on what has been
//! pushed is made from what is certain to have been (the frame just decided and the mark just set say how far the
//! input has come), not from what happens to be there.
//!
//! A voiced run starts half a hop before its first voiced frame. Its first pitch mark is on the largest sample of
//! its first period; each mark after is one cycle on, where the cycle that ends there best matches the cycle
//! that ends on the mark before (the frame nearest that mark predicts the place, the match is looked for within a
//! fifth of a period of it), drawn a little towards the peak nearest. So every mark sits by the same peak of its
//! cycle and the marks' spacing is the waveform's own cycle length. (The largest sample will not do: measured on
//! four spoken lines it put the marks' spacing 6 samples RMS off the cycle's length, and every moved voice came
//! out rough.) Each mark's grain is the signal under a window rising from the mark before and falling
//! to the mark after. Synthesis epochs start on the first mark; each takes a mark's grain, placed to a fraction of a
//! sample.
//!
//! - Where a frame asks for no move (under 5 cents) the epochs step by the marks' own spacing, so every grain goes
//!   back where it came from and the voice comes back as it went in, its own jitter kept.
//! - Where a frame asks for a move they take the grain of the nearer mark (of the mark before, where the later
//!   mark's grain is not certain to have been pushed to its end: voices under about 170 Hz with the stream's
//!   settings, where a grain is longer than the frame's lookahead; about 13 % of
//!   a low voice's placements) and step one of two ways. When the
//!   plan's pitch is the point (a note, a smoothed contour) they step by the plan's own period, so the output
//!   sits on it whatever the tracker's last cents were. When the move is the point (a slow pull, a contour
//!   reshaped) they step by the marks' spacing over the ratio, so the voice's own periods are kept and none of
//!   the tracker's frame-to-frame reading error reaches the output. The grains' spacing moves and
//!   not their contents, which changes the pitch and keeps the formants. A grain is scaled by 1/√ratio so the
//!   level holds.
//! - Unvoiced frames are never moved: the run ends with the last grain before the first of them. The dry signal
//!   comes in under what the placed grains' falling windows leave (1 less their sum), so the hand-over is whole,
//!   takes one period, and a consonant after the voice is the dry one, on time.
//!
//! The run's share of the output is a cover: the output is wet × cover + dry × (1 − cover). It rises from 0 at the
//! run's start to 1 at the first mark, where the wet signal is whole too (before the first mark it is the dry
//! signal under the complement of the first grain's window), stays 1, and after the last grain follows the
//! windows' sum down to 0. So no gap opens at a run's edges whatever the ratio, and the tuned pitch is there from
//! the first period. What PSOLA cannot do is stop on a sample: an epoch takes the grain of the nearer mark, so
//! inside a moved run a sound can come out up to half a period early or late (a voice's hard stop rings on that
//! long; up to a period late where the mark before stands in), and where the wet and dry signals cross they are
//! that far apart at most.
//!
//! Latency: a mark is placed once the frame nearest the mark before it is decided and its search window has been
//! read, and an output sample is final once every grain that can reach it is placed; with a frame decided
//! [`crate::pitch::PitchParams::lookahead`] samples after its centre that comes to [`Psola::latency`] samples, about
//! 2.5 longest periods. No grain waits for more than that: a grain that would is not taken.

use crate::pitch::Samples;

/// The largest pitch move, either way, as a ratio.
const MAX_RATIO: f32 = 2.0;
/// A synthesis epoch within this share of a period before a mark takes that mark's grain: rounding never sets a
/// grain one period late.
const NEAR: f64 = 0.05;
/// A frame asked to move less than this is not moved: its grains keep their spacing exactly, so a voice already
/// where it should be comes back sample for sample (a pitch tracker's reading wanders by a few cents on a steady
/// voice; 5 cents is about the smallest step an ear can tell).
const DEAD_CENTS: f32 = 5.0;
/// A plan whose pitch is within this share of what the marks show is stepped by as it is.
const TRUST: f64 = 0.2;
/// A mark spacing this share off the one the marks show is a misplaced mark, not the voice's pitch.
const FLIP: f64 = 0.04;
/// A mark is predicted one matched cycle on from the last, plus this share of the cycle's last change in length
/// (at most TREND of the cycle): the match reads the cycle before, and a voice gliding has moved on since. Half:
/// all of it doubles the match's own reading error.
const CARRY: f64 = 0.5;
const TREND: f64 = 0.03;
/// A mark goes this share of the way from where it is predicted to the peak nearest it. The peak keeps the marks
/// on the waveform (a prediction alone drifts off it); the prediction keeps them even (a peak alone wanders with
/// the noise on it).
const PULL: f64 = 0.25;
/// A mark is set on the peak within this many samples of where its cycle best matches the one before.
const SNAP: usize = 3;
/// The most input the machine holds beyond its latency.
const BLOCK: usize = 4096;

/// One decided frame: voiced or not, the input's pitch, the ratio to move it by, and whether the output takes the
/// plan's own period (hz × ratio) or the voice's own periods over the ratio. An unvoiced frame holds the last
/// voiced frame's pitch.
#[derive(Clone, Copy, Default)]
struct Ctl {
    voiced: bool,
    hz: f32,
    ratio: f32,
    exact: bool,
}

#[derive(Clone, Copy, Default)]
struct Mark {
    pos: usize,
    /// pos refined to a fraction of a sample: the vertex of the parabola through the peak and its neighbours.
    epoch: f64,
    /// The tracked period that led to this mark, in samples.
    period: f64,
    /// The length of the cycle before the mark before, as the match that set this mark read it (0: not matched).
    lag: f64,
    /// The input was pushed at least this far when the mark was set: the end of the span searched for it.
    read: usize,
}

pub(crate) struct Psola {
    rate: u32,
    hop: usize,
    /// The longest period a mark may step by.
    pmax: usize,
    lookahead: usize,
    latency: usize,
    history: usize,
    cap: usize,
    x: Vec<f32>,
    wet: Vec<f32>,
    cover: Vec<f32>,
    /// The sum of the grain windows over each output sample.
    weight: Vec<f32>,
    n_in: usize,
    emitted: usize,
    total: Option<usize>,
    ctl: Vec<Ctl>,
    n_ctl: usize,
    last_ctl: Ctl,
    in_run: bool,
    /// The run's first sample and first frame, the grains placed in it, the last one's epoch and the last sample
    /// any reaches.
    run_start: usize,
    run_frame: usize,
    placed: usize,
    placed_t: f64,
    reach_end: usize,
    marks: [Mark; 4],
    n_marks: usize,
    t: f64,
    level: f32,
    /// The cover's rise per sample: at a run's start it is up by the first mark (16 samples at least).
    attack: f32,
    scan: usize,
    floor_start: usize,
}

/// 0 to 1 over len samples: half a Hann window.
fn rise(k: usize, len: usize) -> f32 {
    0.5 - 0.5 * (std::f32::consts::PI * k as f32 / len.max(1) as f32).cos()
}

impl Samples for Psola {
    fn at(&self, k: isize) -> f64 {
        if k < 0 || k as usize >= self.n_in {
            0.0
        } else {
            self.x[k as usize % self.cap] as f64
        }
    }
}

impl Psola {
    /// A machine at rate for frames hop samples apart whose pitch is fmin Hz or more, each decided lookahead
    /// samples after its centre.
    pub(crate) fn new(rate: u32, hop: usize, fmin: f32, lookahead: usize) -> Self {
        let hop = hop.max(1);
        let pmax = ((1.04 * rate as f32 / fmin.max(1.0)).ceil() as usize).max(4);
        let reach = (1.2 * pmax as f32).ceil() as usize + 3;
        let settle = (lookahead + hop / 2 + 2).max(reach + 1);
        // a mark can sit past its search span by the drift carried on, and is waited for
        let carried = (CARRY * TREND * 1.2 * pmax as f64).ceil() as usize;
        let latency = settle + reach + (NEAR * pmax as f64).ceil() as usize + carried + 7;
        let history = 2 * pmax + hop + 16;
        let cap = history + latency + BLOCK;
        Self {
            rate,
            hop,
            pmax,
            lookahead,
            latency,
            history,
            cap,
            x: vec![0.0; cap],
            wet: vec![0.0; cap],
            cover: vec![0.0; cap],
            weight: vec![0.0; cap],
            n_in: 0,
            emitted: 0,
            total: None,
            ctl: vec![Ctl::default(); cap / hop + 8],
            n_ctl: 0,
            last_ctl: Ctl {
                voiced: false,
                hz: 0.0,
                ratio: 1.0,
                exact: false,
            },
            in_run: false,
            run_start: 0,
            run_frame: 0,
            placed: 0,
            placed_t: 0.0,
            reach_end: 0,
            marks: [Mark::default(); 4],
            n_marks: 0,
            t: 0.0,
            level: 0.0,
            attack: 1.0,
            scan: 0,
            floor_start: 0,
        }
    }

    /// An output sample is final once this many samples after it have been pushed.
    pub(crate) fn latency(&self) -> usize {
        self.latency
    }

    pub(crate) fn pushed(&self) -> usize {
        self.n_in
    }

    /// The samples push can take now.
    pub(crate) fn room(&self) -> usize {
        if self.total.is_some() {
            return 0;
        }
        (self.cap - self.history).saturating_sub(self.n_in - self.emitted)
    }

    /// Takes input: room() samples of it at most, the rest is dropped.
    pub(crate) fn push(&mut self, input: &[f32]) {
        let n = input.len().min(self.room());
        for v in &input[..n] {
            self.x[self.n_in % self.cap] = if v.is_finite() { *v } else { 0.0 };
            self.n_in += 1;
        }
    }

    /// The frames decided so far.
    pub(crate) fn frames(&self) -> usize {
        self.n_ctl
    }

    /// True when the next frame's lookahead has been pushed (or the input has ended).
    pub(crate) fn frame_due(&self) -> bool {
        self.total.is_some() || self.n_in >= self.n_ctl * self.hop + self.lookahead
    }

    /// The next frame, in order: its voicing, the input's pitch and the output's pitch over it.
    pub(crate) fn push_frame(&mut self, voiced: bool, hz: f32, ratio: f32, exact: bool) {
        let c = if voiced && hz > 0.0 && ratio.is_finite() && ratio > 0.0 {
            let ratio = ratio.clamp(1.0 / MAX_RATIO, MAX_RATIO);
            Ctl {
                voiced: true,
                hz,
                ratio: if (1200.0 * ratio.log2()).abs() < DEAD_CENTS {
                    1.0
                } else {
                    ratio
                },
                exact,
            }
        } else {
            // unvoiced sound is never moved: a run ends at the first unvoiced frame its epochs reach
            Ctl {
                voiced: false,
                hz: self.last_ctl.hz,
                ratio: 1.0,
                exact: false,
            }
        };
        let len = self.ctl.len();
        self.ctl[self.n_ctl % len] = c;
        self.last_ctl = c;
        self.n_ctl += 1;
    }

    /// No more input: what is held plays out as if silence followed.
    pub(crate) fn finish(&mut self) {
        if self.total.is_none() {
            self.total = Some(self.n_in);
        }
    }

    fn ctl(&self, i: usize) -> Ctl {
        if i < self.n_ctl {
            self.ctl[i % self.ctl.len()]
        } else {
            Ctl {
                voiced: false,
                hz: self.last_ctl.hz,
                ratio: 1.0,
                exact: false,
            }
        }
    }

    fn period(&self, hz: f32, fallback: f64) -> f64 {
        if hz > 0.0 {
            (self.rate as f64 / hz as f64).clamp(2.0, self.pmax as f64)
        } else {
            fallback
        }
    }

    /// The largest sample in a..b (the first of equals).
    fn argmax(&self, a: usize, b: usize) -> usize {
        let mut m = a;
        let mut top = self.at(a as isize);
        for k in a + 1..b {
            let v = self.at(k as isize);
            if v > top {
                top = v;
                m = k;
            }
        }
        m
    }

    fn mark_at(&self, pos: usize, period: f64) -> Mark {
        let mut epoch = pos as f64;
        if pos > 0 {
            let (l, c, r) = (
                self.at(pos as isize - 1),
                self.at(pos as isize),
                self.at(pos as isize + 1),
            );
            let den = l - 2.0 * c + r;
            if den.abs() > 1e-12 {
                epoch += (0.5 * (l - r) / den).clamp(-0.5, 0.5);
            }
        }
        Mark {
            pos,
            epoch,
            period,
            lag: 0.0,
            read: 0,
        }
    }

    /// The mark after prev, from lo to hi. Where the cycle that ends there best matches the cycle that ends on prev
    /// gives the cycle's length to a fraction of a sample; the mark is predicted that far on (CARRY) and drawn
    /// towards the peak nearest the prediction (PULL). So every mark of a run sits by the same peak of its cycle
    /// as the first, and the marks' spacing is the waveform's own cycle length. The largest
    /// sample will not do: a cycle has several peaks of nearly one height, which of them is largest changes from
    /// cycle to cycle, and a mark a few samples off its neighbour's place is heard, once the grains are moved,
    /// as a rough voice. With no cycle before prev to compare (a run at the signal's start), or none that
    /// matches, the largest sample stands in.
    fn match_mark(&self, prev: Mark, lo: usize, hi: usize, period: f64) -> Mark {
        let len = (period.round() as usize).max(2);
        if prev.pos + 1 < len {
            return self.mark_at(self.argmax(lo, hi), period);
        }
        let score = |c: usize| {
            let (mut ab, mut bb) = (0.0f64, 1e-12f64);
            for i in 0..len {
                let p = self.at(prev.pos as isize - i as isize);
                let q = self.at(c as isize - i as isize);
                ab += p * q;
                bb += q * q;
            }
            ab / bb.sqrt()
        };
        let mut best = lo;
        let mut top = score(lo);
        for c in lo + 1..hi {
            let s = score(c);
            if s > top {
                top = s;
                best = c;
            }
        }
        if top <= 0.0 {
            return self.mark_at(self.argmax(lo, hi), period);
        }
        let (l, r) = (score(best - 1), score(best + 1));
        let den = l - 2.0 * top + r;
        let off = if den < -1e-12 {
            (0.5 * (l - r) / den).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        // the match names the place in the cycle; the peak nearest it (within SNAP samples) sets the mark, so
        // the mark is on the waveform itself and does not lag a changing pitch
        // the match gives the length of the cycle before prev (the cycle that ends on a mark is the sound of the
        // pulse before it); the cycle after is that length carried on by its last change
        let lag = (best - prev.pos) as f64 + off;
        let drift = if prev.lag > 0.0 {
            (lag - prev.lag).clamp(-TREND * lag, TREND * lag)
        } else {
            0.0
        };
        let mut epoch = prev.epoch + lag + CARRY * drift;
        let near = (epoch.round() as usize).clamp(lo, hi - 1);
        'peak: for d in 0..=SNAP {
            for c in [near + d, near.saturating_sub(d)] {
                let (l, v, r) = (
                    self.at(c as isize - 1),
                    self.at(c as isize),
                    self.at(c as isize + 1),
                );
                if c > prev.pos && c < hi && v >= l && v > r {
                    epoch += PULL * (self.mark_at(c, period).epoch - epoch);
                    break 'peak;
                }
            }
        }
        Mark {
            pos: (epoch.round() as usize).max(prev.pos + 1),
            epoch,
            period,
            lag,
            read: 0,
        }
    }

    /// Mark k of the run (one of the last four).
    fn mark(&self, k: usize) -> Mark {
        self.marks[k % 4]
    }

    /// True when sample hi - 1 and its neighbour have been pushed (or the input has ended).
    fn readable(&self, hi: usize) -> bool {
        self.total.is_some() || self.n_in > hi
    }

    fn try_start(&mut self) -> bool {
        while self.scan < self.n_ctl && !self.ctl(self.scan).voiced {
            self.scan += 1;
        }
        if self.scan >= self.n_ctl {
            return false;
        }
        let period = self.period(self.ctl(self.scan).hz, self.pmax as f64);
        let s0 = (self.scan * self.hop)
            .saturating_sub(self.hop / 2)
            .max(self.floor_start);
        let hi = s0 + period.ceil() as usize;
        if !self.readable(hi) {
            return false;
        }
        let mut first = self.mark_at(self.argmax(s0, hi), period);
        first.read = hi + 1;
        self.marks[0] = first;
        self.n_marks = 1;
        self.t = first.epoch;
        self.level = 0.0;
        // up to the first mark the wet signal is the dry one under the complement of the first grain's rising
        // window, so it is whole from the run's first sample; the cover rises over one period from there
        let left = (period.round() as usize).max(1);
        self.attack = 1.0 / (first.pos - s0).max(16) as f32;
        for n in s0..first.pos {
            self.level = (self.level + self.attack).min(1.0);
            let w = if n + left >= first.pos {
                rise(n + left - first.pos, left)
            } else {
                0.0
            };
            let i = n % self.cap;
            self.cover[i] = self.level;
            self.wet[i] += self.at(n as isize) as f32 * (1.0 - w);
        }
        self.run_start = s0;
        self.run_frame = self.scan;
        self.placed = 0;
        self.placed_t = first.epoch;
        self.reach_end = first.pos;
        self.in_run = true;
        true
    }

    fn try_mark(&mut self) -> bool {
        let prev = self.mark(self.n_marks - 1);
        let j = (prev.pos + self.hop / 2) / self.hop;
        if j >= self.n_ctl && self.total.is_none() {
            return false;
        }
        let period = self.period(self.ctl(j).hz, prev.period);
        let pred = prev.pos as f64 + period;
        let w = (period / 5.0).max(1.0);
        let lo = ((pred - w).ceil() as usize).max(prev.pos + ((period / 2.0) as usize).max(1));
        let hi = ((pred + w).floor() as usize + 1).max(lo + 1);
        if !self.readable(hi) {
            return false;
        }
        let mut next = self.match_mark(prev, lo, hi, period);
        // the carried drift can set the mark a few samples past the span it was looked for in (a creaky voice,
        // whose cycles change length faster than the span allows for): it waits for that sample too, so the
        // grain that ends on it is whole
        if !self.readable(next.pos) {
            return false;
        }
        next.read = hi.max(next.pos) + 1;
        for n in prev.pos..next.pos {
            self.level = (self.level + self.attack).min(1.0);
            if n >= self.emitted && n < self.emitted + self.cap {
                self.cover[n % self.cap] = self.level;
            }
        }
        self.marks[self.n_marks % 4] = next;
        self.n_marks += 1;
        true
    }

    /// Overlap-adds mark k's grain with its epoch on self.t; right is the grain's falling length.
    fn place(&mut self, k: usize, right: usize, ratio: f32) {
        let m = self.mark(k);
        let left = if k > 0 {
            m.pos - self.mark(k - 1).pos
        } else {
            (m.period.round() as usize).max(1)
        };
        let gain = 1.0 / ratio.sqrt();
        let pos = self.t - (m.epoch - m.pos as f64);
        let base = pos.floor();
        let frac = (pos - base) as f32;
        let base = base as isize;
        for d in -(left as isize)..=(right as isize) {
            let w = if d <= 0 {
                rise((d + left as isize) as usize, left)
            } else {
                1.0 - rise(d as usize, right)
            };
            let v = self.at(m.pos as isize + d) as f32 * w * gain;
            for (at, share) in [(base + d, 1.0 - frac), (base + d + 1, frac)] {
                // nothing lands before the run's start: that is the dry signal's, or the run before's
                if at >= self.emitted.max(self.run_start) as isize
                    && (at as usize) < self.emitted + self.cap
                {
                    let i = at as usize % self.cap;
                    self.wet[i] += v * share;
                    self.weight[i] += w * share;
                }
            }
        }
        self.placed += 1;
        self.placed_t = self.t;
        self.reach_end = self
            .reach_end
            .max((base + right as isize + 1).max(0) as usize);
    }

    /// The period the marks around k show: the middle one of up to three spacings, so one misplaced mark does not
    /// count.
    fn shown(&self, k: usize, top: usize) -> f64 {
        let lo = k.saturating_sub(2).max(top.saturating_sub(3));
        let hi = (k + 1).min(top);
        let n = (hi - lo).min(3);
        let mut spans = [0.0f64; 3];
        for (i, s) in spans.iter_mut().enumerate().take(n) {
            *s = self.mark(lo + i + 1).epoch - self.mark(lo + i).epoch;
        }
        spans[..n].sort_by(f64::total_cmp);
        match n {
            0 => 0.0,
            2 => 0.5 * (spans[0] + spans[1]),
            _ => spans[n / 2],
        }
    }

    /// How far a moved frame's epoch steps on from the grain between marks period apart. For a frame that is not
    /// exact it is that spacing over the ratio: the voice's own periods, scaled. For an exact one it is the plan's
    /// own period, so the output sits on the plan's pitch whatever the tracker's last cents were and the voice's
    /// jitter is smoothed with it. Two things are left to the marks: a spacing well off the one they show (a mark
    /// set on the wrong peak, or marks in noise) is followed, so the grain's contents stay where the marks put
    /// them; and a plan far from what the marks show (the tracker an octave off) is not trusted, and the spacing
    /// over the ratio stands in.
    fn step(&self, k: usize, top: usize, period: f64, c: Ctl) -> f64 {
        let ratio = c.ratio as f64;
        if !c.exact {
            return period / ratio;
        }
        let shown = self.shown(k, top).max(1.0);
        let plan = self.rate as f64 / (c.hz as f64 * ratio);
        let base = if (plan * ratio / shown - 1.0).abs() < TRUST {
            plan
        } else {
            shown / ratio
        };
        let off = period - shown;
        if off.abs() > FLIP * shown {
            base + off / ratio
        } else {
            base
        }
    }

    /// Closes the run after its last placed grain: the dry signal comes in under what the grains' falling windows
    /// leave (1 less their sum), so the hand-over is whole and over within a period, and a consonant after the
    /// voice is the dry one.
    fn end_run(&mut self) {
        let newest = self.mark(self.n_marks - 1).pos;
        let live = |n: usize, s: &Self| n >= s.emitted && n < s.emitted + s.cap;
        // with no grain placed the run is given back whole
        let from = if self.placed == 0 {
            self.run_start
        } else {
            self.placed_t.ceil().max(0.0) as usize
        };
        let tail_end = if self.placed == 0 {
            from
        } else {
            self.reach_end + 1
        };
        for n in from..tail_end {
            if !live(n, self) {
                continue;
            }
            // out = wet × cover + dry × (1 − cover): with the cover the windows' sum and the wet signal over it,
            // that is the grains as placed plus the dry signal under the rest
            let i = n % self.cap;
            let c = self.weight[i].min(1.0);
            if c > 1e-4 {
                self.wet[i] /= c;
                self.cover[i] = c;
            } else {
                self.wet[i] = 0.0;
                self.cover[i] = 0.0;
            }
        }
        for n in tail_end..=newest.max(tail_end) {
            if live(n, self) {
                let i = n % self.cap;
                self.cover[i] = 0.0;
                self.wet[i] = 0.0;
                self.weight[i] = 0.0;
            }
        }
        self.in_run = false;
        self.floor_start = tail_end;
    }

    /// Places every grain whose marks are known. Returns (it placed one or closed the run, it stopped for want of
    /// the next mark).
    fn synthesize(&mut self) -> (bool, bool) {
        let mut moved = false;
        loop {
            let top = self.n_marks - 1;
            // the last mark at or before t (t never falls behind the three marks before the newest), or the next
            // one when t is a hair before it
            let mut k = top;
            while k > 0 && k + 3 > top && self.mark(k).epoch > self.t + 1e-9 {
                k -= 1;
            }
            if k < top {
                let (a, b) = (self.mark(k), self.mark(k + 1));
                if b.epoch - self.t <= NEAR * (b.epoch - a.epoch) {
                    k += 1;
                }
            }
            // the frame the epoch is in (the first mark can sit a hair before the run's first frame)
            let j = (((self.t.max(0.0) as usize) + self.hop / 2) / self.hop).max(self.run_frame);
            if j >= self.n_ctl && self.total.is_none() {
                return (moved, false);
            }
            let c = self.ctl(j);
            if !c.voiced {
                // unvoiced sound is never moved: the run ends at the last grain before it
                self.end_run();
                self.scan = self.scan.max(j);
                return (true, false);
            }
            if k == top {
                return (moved, true);
            }
            let (a, b) = (self.mark(k), self.mark(k + 1));
            let period = (b.epoch - a.epoch).max(1.0);
            let late = (self.t - a.epoch).clamp(0.0, period);
            // a moved epoch takes the nearer mark's grain, so a sound lands half a period early or late at most;
            // the later mark's grain falls over the span it rose over (the mark after it may not be placed yet).
            // That grain ends a cycle past its mark, which a low voice's input may not have reached: it is taken
            // only where its last sample is certain to have been pushed (frame j is decided and mark b is set, and
            // each says how far the input has come), and the mark before stands in elsewhere. What is certain
            // does not depend on how the input was pushed, so neither does the choice.
            let right = b.pos - a.pos;
            let certain = b.read.max(j * self.hop + self.lookahead);
            let grain = if c.ratio != 1.0 && late > 0.5 * period && b.pos + right < certain {
                k + 1
            } else {
                k
            };
            debug_assert!(
                self.total.is_some() || self.mark(grain).pos + right < self.n_in,
                "a grain is placed before its last sample is pushed"
            );
            self.place(grain, right, c.ratio);
            let mut t = if c.ratio == 1.0 {
                // no move asked: the grains keep the voice's own spacing
                self.t + period
            } else {
                self.t + self.step(k, top, period, c)
            };
            if (t - b.epoch).abs() < 1e-6 {
                t = b.epoch;
            }
            self.t = t;
            moved = true;
        }
    }

    /// Does everything the pushed samples and frames allow.
    pub(crate) fn advance(&mut self) {
        loop {
            let moved = if self.in_run {
                // a mark is set only when the next grain needs it, so the marks known when a grain is placed
                // are the same however the input was pushed
                let (placed, starved) = self.synthesize();
                placed || (starved && self.try_mark())
            } else {
                self.try_start()
            };
            if !moved {
                break;
            }
        }
    }

    /// The first sample that is not final yet.
    fn frontier(&self) -> usize {
        let reach = (1.2 * self.pmax as f32).ceil() as usize + 3;
        let f = if self.in_run {
            let newest = self.mark(self.n_marks - 1).pos;
            newest.min((self.t.max(0.0) as usize).saturating_sub(reach))
        } else if self.scan < self.n_ctl {
            (self.scan * self.hop)
                .saturating_sub(self.hop / 2)
                .max(self.floor_start)
        } else if self.total.is_some() {
            usize::MAX
        } else {
            (self.n_ctl * self.hop)
                .saturating_sub(self.hop / 2)
                .max(self.floor_start)
        };
        f.min(self.total.unwrap_or(self.n_in)).max(self.emitted)
    }

    /// The samples pull can give now.
    pub(crate) fn ready(&self) -> usize {
        self.frontier() - self.emitted
    }

    /// Writes finished samples to out; returns how many.
    pub(crate) fn pull(&mut self, out: &mut [f32]) -> usize {
        let n = self.ready().min(out.len());
        for o in out.iter_mut().take(n) {
            let i = self.emitted % self.cap;
            let c = self.cover[i];
            *o = self.wet[i] * c + self.x[i] * (1.0 - c);
            self.wet[i] = 0.0;
            self.cover[i] = 0.0;
            self.weight[i] = 0.0;
            self.emitted += 1;
        }
        n
    }
}

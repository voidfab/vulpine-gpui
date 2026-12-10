//! The contour's samples and its clock rules: what is drawn at a time, whether a frame is needed, when it rests.
//!
//! A [`Sample`] is a pitch (Hz, or none when unvoiced) and a level (0..1) at a time on the caller's clock, in seconds.
//! The trace keeps only *active* samples (voiced, or a level over the floor): silence is never stored, so a mic open
//! on a quiet room asks nothing. Each kept sample gets a place on the *strip*, the strip's own time: a gap between two
//! samples longer than [`ContourTune::settle`] is folded to the settle, so a long pause never scrolls a blank strip by, and
//! the next words start where the last ones stopped.
//!
//! The strip's right edge follows the clock for at most [`ContourTune::settle`] after the last sample seen, then stops: a
//! frame after that is the same frame, so the view asks for none ([`Trace::moving`] is false). Pure and clock-free:
//! every answer is a function of the samples and the `now` the caller passes.

/// One reading: a time on the caller's clock (s), a pitch in Hz (`None` when unvoiced) and a level, 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub t: f64,
    pub pitch_hz: Option<f32>,
    pub level: f32,
}

impl Sample {
    pub fn new(t: f64, pitch_hz: Option<f32>, level: f32) -> Sample {
        Sample { t, pitch_hz, level }
    }
}

/// A kept sample and its place on the strip (`s`, seconds of strip time).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub t: f64,
    pub s: f64,
    pub pitch_hz: Option<f32>,
    pub level: f32,
}

/// The trace's rules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContourTune {
    /// Seconds of strip across the box.
    pub span: f64,
    /// How long the strip keeps moving after the last sample, and the longest pause it shows (s).
    pub settle: f64,
    /// An unvoiced sample under this level is silence and is not kept.
    pub floor: f32,
    /// The pitch scale's ends, Hz (drawn on a semitone scale between them).
    pub pitch: (f32, f32),
    /// The head marker's envelope: attack and release (s).
    pub attack: f64,
    pub release: f64,
    /// A break in the pitch line: two voiced samples further apart on the strip than this are not joined (s).
    pub voice_gap: f64,
}

impl ContourTune {
    pub const DEFAULT: ContourTune = ContourTune {
        span: 4.0,
        settle: 0.6,
        floor: 0.04,
        pitch: (70.0, 420.0),
        attack: 0.05,
        release: 0.25,
        voice_gap: 0.06,
    };
}

impl Default for ContourTune {
    fn default() -> Self {
        ContourTune::DEFAULT
    }
}

/// The most samples a trace holds (a 100 Hz tracker's 40 s); older ones go first.
pub const MAX_SAMPLES: usize = 4096;

/// The samples, placed on the strip, in time order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace {
    tune: ContourTune,
    samples: Vec<Placed>,
}

/// What to draw at one time: the strip's right edge, the samples in view (oldest first) and the head's envelope.
#[derive(Clone, Debug, PartialEq)]
pub struct StripView {
    pub tune: ContourTune,
    /// The strip time at the box's right edge.
    pub end: f64,
    /// The samples whose strip time is in `end - span ..= end`, plus one before it (so a line enters from the edge).
    pub samples: Vec<Placed>,
    /// The head marker's level, 0..1: an attack/release follower of the level, decayed after the last sample.
    pub head: f32,
    /// Whether this frame is the trace at rest (a later time draws the same frame).
    pub settled: bool,
}

impl Trace {
    pub fn new(tune: ContourTune) -> Trace {
        Trace {
            tune,
            samples: Vec::new(),
        }
    }

    pub fn tune(&self) -> ContourTune {
        self.tune
    }

    /// The kept samples.
    pub fn samples(&self) -> &[Placed] {
        &self.samples
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn clear(&mut self) {
        self.samples.clear();
    }

    /// Keeps `sample` when it is active and later than the last one; whether it was kept. A level is clamped to 0..1;
    /// a pitch that is not a positive number is unvoiced.
    pub fn push(&mut self, sample: Sample) -> bool {
        if !sample.t.is_finite() {
            return false;
        }
        let level = if sample.level.is_finite() {
            sample.level.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let pitch_hz = sample.pitch_hz.filter(|hz| hz.is_finite() && *hz > 0.0);
        if pitch_hz.is_none() && level < self.tune.floor {
            return false;
        }
        let s = match self.samples.last() {
            Some(last) if sample.t <= last.t => return false,
            // A pause longer than the settle folds to the settle: the strip stood still for the rest of it.
            Some(last) => last.s + (sample.t - last.t).min(self.tune.settle),
            None => 0.0,
        };
        self.samples.push(Placed {
            t: sample.t,
            s,
            pitch_hz,
            level,
        });
        if self.samples.len() > MAX_SAMPLES {
            // A quarter at a time, so a full trace does not move every sample on every push.
            self.samples.drain(..MAX_SAMPLES / 4);
        }
        true
    }

    /// How many samples have a time at or before `now`.
    fn seen_count(&self, now: f64) -> usize {
        self.samples.partition_point(|p| p.t <= now)
    }

    /// The last sample at or before `now`.
    pub fn seen(&self, now: f64) -> Option<&Placed> {
        self.seen_count(now)
            .checked_sub(1)
            .map(|i| &self.samples[i])
    }

    /// Whether the strip moves at `now` (a frame drawn later would differ).
    pub fn moving(&self, now: f64) -> bool {
        self.seen(now).is_some_and(|p| now < p.t + self.tune.settle)
    }

    /// The first sample time after `now` (a sample pushed ahead of the clock, as a fixture's playback does).
    pub fn next_after(&self, now: f64) -> Option<f64> {
        self.samples.get(self.seen_count(now)).map(|p| p.t)
    }

    /// Nothing moves at `now` and nothing is queued: no frame and no wake is needed.
    pub fn resting(&self, now: f64) -> bool {
        !self.moving(now) && self.next_after(now).is_none()
    }

    /// When the run of samples moving at `now` comes to rest (its last sample's time plus the settle): the wake a view
    /// that draws no motion asks for. `None` when nothing moves at `now`.
    pub fn settles_at(&self, now: f64) -> Option<f64> {
        if !self.moving(now) {
            return None;
        }
        let settle = self.tune.settle;
        let mut i = self.seen_count(now) - 1;
        while let Some(next) = self.samples.get(i + 1)
            && next.t < self.samples[i].t + settle
        {
            i += 1;
        }
        Some(self.samples[i].t + settle)
    }

    /// When the strip's right edge next crosses a column `dt` s of strip time wide (a board's step), or comes to rest
    /// when that is sooner: the wake a view that draws by columns asks for instead of a frame at the display's rate
    /// (the dot strip's picture changes only when a column steps). `None` when nothing moves at `now` or `dt` is not a
    /// width.
    pub fn next_step(&self, now: f64, dt: f64) -> Option<f64> {
        if !(dt.is_finite() && dt > 0.0) || !self.moving(now) {
            return None;
        }
        let last = *self.seen(now)?;
        let end = last.s + (now - last.t).clamp(0.0, self.tune.settle);
        let next_column = ((end / dt).floor() + 1.0) * dt;
        // The edge moves one strip second a clock second after the last sample, until the settle.
        let at = last.t + (next_column - last.s);
        Some(at.min(last.t + self.tune.settle))
    }

    /// What to draw at `now`.
    pub fn frame(&self, now: f64) -> StripView {
        let n = self.seen_count(now);
        let Some(last) = n.checked_sub(1).map(|i| self.samples[i]) else {
            return StripView {
                tune: self.tune,
                end: 0.0,
                samples: Vec::new(),
                head: 0.0,
                settled: true,
            };
        };
        let tail = (now - last.t).clamp(0.0, self.tune.settle);
        let end = last.s + tail;
        let start = end - self.tune.span;
        let from = self.samples[..n]
            .partition_point(|p| p.s < start)
            .saturating_sub(1);
        let samples = self.samples[from..n].to_vec();
        let head = self.head(&samples, tail);
        StripView {
            tune: self.tune,
            end,
            samples,
            head,
            settled: !self.moving(now),
        }
    }

    /// The head's envelope over `samples` (the frame's, oldest first), decayed for `tail` s after the last one: rises
    /// on the attack, falls on the release, falls across a pause first.
    fn head(&self, samples: &[Placed], tail: f64) -> f32 {
        let (attack, release) = (self.tune.attack.max(1e-3), self.tune.release.max(1e-3));
        let mut v = 0.0f64;
        let mut prev: Option<f64> = None;
        for p in samples {
            let mut dt = prev.map_or(0.01, |t| p.t - t);
            if dt > self.tune.voice_gap {
                v *= (-(dt - 0.01) / release).exp();
                dt = 0.01;
            }
            let target = p.level as f64;
            let tau = if target > v { attack } else { release };
            v += (target - v) * (1.0 - (-dt / tau).exp());
            prev = Some(p.t);
        }
        (v * (-tail / release).exp()).clamp(0.0, 1.0) as f32
    }
}

impl StripView {
    /// The x (px) of strip time `s` in a box `w` wide: the right edge is `end`, the left `end - span`.
    pub fn x(&self, s: f64, w: f32) -> f32 {
        (w as f64 * (1.0 - (self.end - s) / self.tune.span)) as f32
    }

    /// `hz` as a share of the pitch scale, 0 (its low end) to 1 (its high end), on semitones; clamped.
    pub fn pitch_share(&self, hz: f32) -> f32 {
        let (lo, hi) = self.tune.pitch;
        let span = (hi / lo).log2();
        if !(hz.is_finite() && hz > 0.0 && span.is_finite() && span > 0.0) {
            return 0.5;
        }
        ((hz / lo).log2() / span).clamp(0.0, 1.0)
    }

    /// The newest sample in view.
    pub fn latest(&self) -> Option<&Placed> {
        self.samples.last()
    }

    /// The voiced runs: consecutive voiced samples no further apart on the strip than the tune's voice gap.
    pub fn runs(&self) -> Vec<&[Placed]> {
        let mut out = Vec::new();
        let mut from: Option<usize> = None;
        for (i, p) in self.samples.iter().enumerate() {
            let voiced = p.pitch_hz.is_some();
            let joined = i > 0 && p.s - self.samples[i - 1].s <= self.tune.voice_gap;
            if let Some(f) = from
                && !(voiced && joined)
            {
                out.push(&self.samples[f..i]);
                from = None;
            }
            if voiced && from.is_none() {
                from = Some(i);
            }
        }
        if let Some(f) = from {
            out.push(&self.samples[f..]);
        }
        out
    }
}

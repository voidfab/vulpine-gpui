//! Auto-tune: a voice's own pitch moved onto notes, or, for speech, tidied without notes; its formants kept, so it
//! still sounds like the same voice.
//!
//! [`tune`] tracks the voice ([`crate::pitch`]; unvoiced gaps under 30 ms inside a word are bridged), plans the
//! output pitch frame by frame and moves the pitch by TD-PSOLA ([`crate::psola`]: the grains' spacing changes, their
//! contents do not, and a plan that asks for no change returns the voice as it was).
//!
//! The plan reads one frame at a time and never looks ahead, so the same plan runs on a stream
//! ([`crate::stream`]). Per [`TuneTarget`]:
//!
//! - a scale: the nearest note by sws's [`quantize_hz`], held: the voice changes note only once it is more than 60 %
//!   of the way to the next one and the note has sounded 30 ms, so a voice between two notes is not flipped from one
//!   to the other frame by frame;
//! - a melody: the note sounding at the frame's time;
//! - speech ([`Polish`]): no notes. The contour is the voice's own, smoothed (frame-to-frame jitter out, glides kept),
//!   carried through octave slips of the tracker, kept within a range around its own slow baseline, with an
//!   optional gentle declination and an optional gain on its excursions (a touch more expressive).
//!
//! The retune speed pulls the voice onto the target (0 ms snaps at once, the classic hard-tuned sound with its
//! stepped glides; 50 to 200 ms glide like a singer), humanize adds a seeded slow drift and vibrato a sine. The pull
//! carries over gaps under 30 ms and restarts after longer ones.

use crate::pitch::{cents, track, PitchFrame, PitchParams, PitchTrack};
use crate::psola::Psola;
use crate::rng::Rng;
use crate::sws::{quantize_hz, Scale};

/// One note of a melody: from `start_s` for `secs`, at `hz`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MelodyNote {
    pub start_s: f32,
    pub secs: f32,
    pub hz: f32,
}

/// What the voice is pulled to.
#[derive(Clone, Debug, PartialEq)]
pub enum TuneTarget {
    /// The nearest note of a scale, every frame.
    Scale(Scale),
    /// The note sounding at the frame's time; between notes the last one started (before the first: the first).
    Melody(Vec<MelodyNote>),
    /// No notes: the voice's own contour, tidied (speech).
    Speech(Polish),
}

/// How speech is tidied: its own contour smoothed and kept in range, never snapped to notes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Polish {
    /// How hard the contour is smoothed, 0 (not at all) to 1: the level share of each new frame is (1 - this)^1.3.
    pub smooth: f32,
    /// The gain on the contour's excursions from its slow baseline: 1 keeps them, above 1 is more expressive.
    pub expression: f32,
    /// Excursions are bent to stay within this many cents of the baseline (a soft limit).
    pub range_cents: f32,
    /// The baseline falls by this many cents a second through a phrase, to at most `declination_max_cents`.
    pub declination_cents_per_s: f32,
    pub declination_max_cents: f32,
    /// No frame is moved further than this many cents.
    pub max_move_cents: f32,
}

impl Polish {
    /// In range and otherwise as it came: nothing is smoothed, so nothing lags, and a voice inside the range is
    /// not moved at all.
    pub fn clean() -> Self {
        Self {
            smooth: 0.0,
            expression: 1.0,
            range_cents: 1200.0,
            declination_cents_per_s: 0.0,
            declination_max_cents: 0.0,
            max_move_cents: 300.0,
        }
    }

    /// Clean, with the excursions a quarter larger and a gentle fall through each phrase.
    pub fn lively() -> Self {
        Self {
            expression: 1.25,
            range_cents: 800.0,
            declination_cents_per_s: 40.0,
            declination_max_cents: 150.0,
            ..Self::clean()
        }
    }

    /// For a voice whose pitch wobbles from frame to frame: the contour is smoothed hard. On a voice that does
    /// not wobble this only drags the contour behind itself (40 ms or so), so it is not the default.
    pub fn steady() -> Self {
        Self {
            smooth: 0.8,
            range_cents: 700.0,
            ..Self::clean()
        }
    }
}

/// The tune's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct TuneParams {
    pub target: TuneTarget,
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

impl TuneParams {
    /// Retune 0 onto `scale`: the hard snap.
    pub fn hard(scale: Scale) -> Self {
        Self {
            target: TuneTarget::Scale(scale),
            retune_ms: 0.0,
            humanize_cents: 0.0,
            vibrato_hz: 0.0,
            vibrato_cents: 0.0,
            seed: 0,
        }
    }

    /// A 120 ms retune onto `scale` with a little drift: pitch-corrected, still natural.
    pub fn gentle(scale: Scale) -> Self {
        Self {
            retune_ms: 120.0,
            humanize_cents: 6.0,
            seed: 1,
            ..Self::hard(scale)
        }
    }

    /// Speech tidied by `polish`: no notes, no retune glide, no drift.
    pub fn speech(polish: Polish) -> Self {
        Self {
            target: TuneTarget::Speech(polish),
            ..Self::hard(Scale::Chromatic)
        }
    }

    /// The voice pinned to `notes` with a 25 ms retune and a light vibrato: a sung line.
    pub fn melody(notes: Vec<MelodyNote>) -> Self {
        Self {
            target: TuneTarget::Melody(notes),
            retune_ms: 25.0,
            vibrato_hz: 5.2,
            vibrato_cents: 18.0,
            ..Self::hard(Scale::Chromatic)
        }
    }
}

/// A tuned signal and its per-frame curves (frame `i` of `track`; 0 Hz where unvoiced).
#[derive(Clone, Debug, PartialEq)]
pub struct Tuned {
    pub audio: Vec<f32>,
    /// The input's track, short unvoiced gaps bridged.
    pub track: PitchTrack,
    /// The note each frame is pulled to.
    pub target_hz: Vec<f32>,
    /// The pitch the output is given.
    pub output_hz: Vec<f32>,
}

/// Humanize's drift points, seconds apart.
const DRIFT_S: f32 = 0.05;
/// A gap of fewer unvoiced frames than this is inside a word: the pull, the held note and the contour carry over it.
const GAP_FRAMES: usize = 6;
/// A note is held at least this many frames (30 ms at the 5 ms hop) and until the voice is this far to the next.
const HOLD_FRAMES: usize = 6;
const SWITCH_SHARE: f32 = 0.6;
/// A frame this far from the contour is an octave slip when an octave either way brings it within OCTAVE_NEAR.
const SLIP_CENTS: f32 = 500.0;
const OCTAVE_NEAR: f32 = 250.0;
/// The speech baseline's time constant, and the pause that starts a new phrase.
const BASELINE_S: f32 = 0.5;
const PHRASE_GAP_S: f32 = 0.25;

fn melody_note(notes: &[MelodyNote], t: f32) -> Option<f32> {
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

/// One planned frame: the input's pitch as the plan reads it (an octave slip put back), the target and the output.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Planned {
    pub(crate) in_hz: f32,
    pub(crate) target_hz: f32,
    pub(crate) out_hz: f32,
    /// True when out_hz is the point (a note snapped to, a sung note, a smoothed contour): the output takes the
    /// plan's own periods. False when the move is the point (a slow pull, a contour reshaped): the voice's own
    /// periods are kept and scaled, so nothing of the tracker's frame-to-frame reading error reaches the output.
    pub(crate) exact: bool,
}

/// The plan, one frame at a time, never looking ahead. Nothing is allocated after new.
pub(crate) struct Planner {
    params: TuneParams,
    hop_s: f32,
    alpha: f32,
    exact: bool,
    scale_notes: Vec<f32>,
    rng: Rng,
    knot: usize,
    knots: (f32, f32),
    corr: f32,
    /// Frames since the last voiced one (usize::MAX before any).
    gap: usize,
    note: f32,
    held: usize,
    // speech
    level: f32,
    trend: f32,
    baseline: f32,
    phrase_s: f32,
    run_frames: usize,
    /// How sure the tracker has been of the last few frames, 0 to 1.
    sure: f32,
}

impl Planner {
    pub(crate) fn new(params: &TuneParams, rate: u32, hop: usize) -> Self {
        let hop_s = hop as f32 / rate.max(1) as f32;
        let mut rng = Rng::new(params.seed);
        let knots = (
            rng.bipolar() * params.humanize_cents,
            rng.bipolar() * params.humanize_cents,
        );
        Self {
            hop_s,
            exact: match &params.target {
                TuneTarget::Scale(_) => params.retune_ms <= 0.0,
                TuneTarget::Melody(_) => true,
                TuneTarget::Speech(p) => p.smooth > 0.0,
            },
            alpha: if params.retune_ms <= 0.0 {
                1.0
            } else {
                1.0 - (-hop_s * 1000.0 / params.retune_ms).exp()
            },
            scale_notes: match &params.target {
                TuneTarget::Scale(s) => s.notes_hz(),
                _ => Vec::new(),
            },
            params: params.clone(),
            rng,
            knot: 0,
            knots,
            corr: 0.0,
            gap: usize::MAX,
            note: 0.0,
            held: 0,
            level: 0.0,
            trend: 0.0,
            baseline: 0.0,
            phrase_s: 0.0,
            run_frames: 0,
            sure: 0.0,
        }
    }

    /// Humanize's drift at t: a seeded random point every DRIFT_S, joined by straight lines.
    fn drift(&mut self, t: f32) -> f32 {
        let p = t / DRIFT_S;
        let k = p as usize;
        while self.knot < k {
            self.knots = (
                self.knots.1,
                self.rng.bipolar() * self.params.humanize_cents,
            );
            self.knot += 1;
        }
        self.knots.0 + (self.knots.1 - self.knots.0) * (p - k as f32)
    }

    /// The scale note for hz, held against flicker.
    fn sticky_note(&mut self, hz: f32, fresh: bool) -> f32 {
        let nearest = quantize_hz(hz, &self.scale_notes);
        if fresh || self.note <= 0.0 {
            self.note = nearest;
            self.held = 0;
            return nearest;
        }
        self.held += 1;
        if nearest != self.note && self.held >= HOLD_FRAMES {
            // the next note on the voice's side of the held one
            let k = self
                .scale_notes
                .iter()
                .position(|n| *n == self.note)
                .unwrap_or(0);
            let next = if hz > self.note {
                self.scale_notes.get(k + 1)
            } else {
                k.checked_sub(1).and_then(|k| self.scale_notes.get(k))
            };
            let share = match next {
                Some(next) => cents(hz, self.note) / cents(*next, self.note),
                None => 1.0,
            };
            if share > SWITCH_SHARE {
                self.note = nearest;
                self.held = 0;
            }
        }
        self.note
    }

    /// Speech: the frame's pitch with an octave slip put back, and the tidied contour's pitch, both in Hz.
    fn speech(&mut self, p: &Polish, hz: f32, confidence: f32, fresh: bool) -> (f32, f32) {
        let mut c = 1200.0 * hz.log2();
        if fresh {
            self.level = c;
            self.trend = 0.0;
            self.run_frames = 0;
            if self.gap as f32 * self.hop_s >= PHRASE_GAP_S || self.baseline == 0.0 {
                self.baseline = c;
                self.phrase_s = 0.0;
            }
        } else if (c - self.level).abs() > SLIP_CENTS {
            // the tracker a whole octave off for a few frames: read the frame where the contour is
            for fold in [-1200.0, 1200.0] {
                if (c + fold - self.level).abs() < OCTAVE_NEAR {
                    c += fold;
                    break;
                }
            }
        }
        self.run_frames += 1;
        self.phrase_s += self.hop_s;
        // Holt's level and trend: jitter out, a glide followed without the lag of a plain low-pass
        let a = (1.0 - p.smooth.clamp(0.0, 1.0)).powf(1.3).max(0.02);
        let b = 0.3 * a;
        let before = self.level;
        self.level = a * c + (1.0 - a) * (self.level + self.trend);
        self.trend = b * (self.level - before) + (1.0 - b) * self.trend;
        let slow = 1.0 - (-self.hop_s / BASELINE_S).exp();
        self.baseline += slow * (self.level - self.baseline);
        let range = p.range_cents.max(1.0);
        let excursion = range * ((self.level - self.baseline) * p.expression / range).tanh();
        let fall =
            (p.declination_cents_per_s * self.phrase_s).min(p.declination_max_cents.max(0.0));
        let goal = self.baseline + excursion - fall;
        // less sure of the pitch, less moved (over a few frames: one unsure frame must not switch the move off
        // and on); and a run's first frames ease in
        let sure = ((confidence - 0.3) / 0.3).clamp(0.0, 1.0);
        self.sure = if fresh {
            sure
        } else {
            self.sure + 0.25 * (sure - self.sure)
        };
        let ease = (self.run_frames as f32 / 4.0).min(1.0);
        let limit = p.max_move_cents.max(0.0);
        let shift = (goal - c).clamp(-limit, limit) * self.sure * ease;
        let in_hz = 2f32.powf(c / 1200.0);
        (in_hz, in_hz * 2f32.powf(shift / 1200.0))
    }

    /// Frame i's plan; all zeros when it is unvoiced.
    pub(crate) fn next(&mut self, i: usize, f: &PitchFrame) -> Planned {
        if !f.voiced || f.hz <= 0.0 {
            self.gap = self.gap.saturating_add(1);
            return Planned::default();
        }
        let fresh = self.gap >= GAP_FRAMES;
        let t = i as f32 * self.hop_s;
        let mut in_hz = f.hz;
        let target = match &self.params.target {
            TuneTarget::Scale(_) => self.sticky_note(f.hz, fresh),
            TuneTarget::Melody(notes) => melody_note(notes, t).unwrap_or(f.hz),
            TuneTarget::Speech(p) => {
                let p = *p;
                let (read, goal) = self.speech(&p, f.hz, f.confidence, fresh);
                in_hz = read;
                goal
            }
        };
        self.gap = 0;
        let goal = cents(target, in_hz);
        if fresh {
            self.corr = if self.alpha >= 1.0 { goal } else { 0.0 };
        }
        self.corr += self.alpha * (goal - self.corr);
        let wobble = self.drift(t)
            + self.params.vibrato_cents
                * (std::f32::consts::TAU * self.params.vibrato_hz * t).sin();
        Planned {
            in_hz,
            target_hz: target,
            out_hz: in_hz * 2f32.powf((self.corr + wobble) / 1200.0),
            exact: self.exact,
        }
    }
}

/// Marks the unvoiced gaps of fewer than GAP_FRAMES frames between voiced frames as voiced, their pitch on the
/// line (in cents) between the frames either side: a consonant flap or a tracker dropout inside a word.
pub fn bridge_gaps(track: &mut PitchTrack) {
    let n = track.frames.len();
    let mut i = 0;
    while i < n {
        if track.frames[i].voiced {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && !track.frames[i].voiced {
            i += 1;
        }
        if start == 0 || i >= n || i - start >= GAP_FRAMES {
            continue;
        }
        let (a, b) = (track.frames[start - 1].hz, track.frames[i].hz);
        if (cents(b, a)).abs() > SLIP_CENTS {
            continue;
        }
        for k in start..i {
            let u = (k + 1 - start) as f32 / (i + 1 - start) as f32;
            track.frames[k].voiced = true;
            track.frames[k].hz = a * (b / a).powf(u);
        }
    }
}

/// Moves x's pitch frame by frame from in_hz to out_hz (0 where unvoiced) by TD-PSOLA; unvoiced audio passes
/// untouched.
fn resynthesize(
    x: &[f32],
    tr: &PitchTrack,
    params: &PitchParams,
    in_hz: &[f32],
    out_hz: &[f32],
    exact: bool,
) -> Vec<f32> {
    let mut core = Psola::new(tr.rate, tr.hop, params.fmin, params.lookahead(tr.rate));
    let mut out = vec![0.0f32; x.len()];
    let (mut fed, mut got) = (0usize, 0usize);
    loop {
        let n = core.room().min(x.len() - fed);
        core.push(&x[fed..fed + n]);
        fed += n;
        if fed == x.len() {
            core.finish();
        }
        while core.frames() < in_hz.len() && core.frame_due() {
            let k = core.frames();
            let voiced = in_hz[k] > 0.0 && out_hz[k] > 0.0;
            core.push_frame(
                voiced,
                in_hz[k],
                if voiced { out_hz[k] / in_hz[k] } else { 1.0 },
                exact,
            );
        }
        core.advance();
        got += core.pull(&mut out[got..]);
        if got == x.len() {
            return out;
        }
    }
}

fn tune_track(
    x: &[f32],
    tr: PitchTrack,
    pitch: &PitchParams,
    params: &TuneParams,
    shift: impl Fn(f32) -> f32,
) -> Tuned {
    let mut planner = Planner::new(params, tr.rate, tr.hop);
    let planned: Vec<Planned> = tr
        .frames
        .iter()
        .enumerate()
        .map(|(i, f)| planner.next(i, f))
        .collect();
    let target_hz: Vec<f32> = planned
        .iter()
        .map(|p| {
            if p.target_hz > 0.0 {
                shift(p.target_hz)
            } else {
                0.0
            }
        })
        .collect();
    let output_hz: Vec<f32> = planned
        .iter()
        .zip(&target_hz)
        .map(|(p, t)| {
            if p.target_hz > 0.0 {
                p.out_hz * t / p.target_hz
            } else {
                0.0
            }
        })
        .collect();
    let in_hz: Vec<f32> = planned.iter().map(|p| p.in_hz).collect();
    let exact = planned.iter().any(|p| p.exact);
    let audio = resynthesize(x, &tr, pitch, &in_hz, &output_hz, exact);
    Tuned {
        audio,
        track: tr,
        target_hz,
        output_hz,
    }
}

/// x's track for a tune: the voice settings, short gaps bridged.
fn voice_track(x: &[f32], rate: u32) -> (PitchTrack, PitchParams) {
    let pitch = PitchParams::voice(rate).checked(rate);
    let mut tr = track(x, rate, &pitch);
    bridge_gaps(&mut tr);
    (tr, pitch)
}

/// Tunes x at rate by params. The output is as long as the input.
pub fn tune(x: &[f32], rate: u32, params: &TuneParams) -> Tuned {
    let (tr, pitch) = voice_track(x, rate);
    tune_track(x, tr, &pitch, params, |t| t)
}

/// Tunes x by the caller's own plan instead of a target: `plan(i, frame)` is the pitch frame i's output is given, in
/// Hz, asked for every voiced frame of the bridged track (the frame's own `hz` leaves it where it is). `exact`
/// says how the plan is met: true places each period at the plan's pitch, false scales the voice's own periods by
/// the plan's ratio. Both curves of the result are the plan.
pub fn tune_by(
    x: &[f32],
    rate: u32,
    exact: bool,
    mut plan: impl FnMut(usize, &PitchFrame) -> f32,
) -> Tuned {
    let (tr, pitch) = voice_track(x, rate);
    let voiced = |f: &PitchFrame| f.voiced && f.hz > 0.0;
    let in_hz: Vec<f32> = tr
        .frames
        .iter()
        .map(|f| if voiced(f) { f.hz } else { 0.0 })
        .collect();
    let output_hz: Vec<f32> = tr
        .frames
        .iter()
        .enumerate()
        .map(|(i, f)| if voiced(f) { plan(i, f).max(0.0) } else { 0.0 })
        .collect();
    let audio = resynthesize(x, &tr, &pitch, &in_hz, &output_hz, exact);
    Tuned {
        audio,
        track: tr,
        target_hz: output_hz.clone(),
        output_hz,
    }
}

/// A harmony line: x tuned by params, then each frame's note moved steps notes along scale (from the scale note
/// nearest the tuned one), with the same retune, drift and vibrato around it.
pub fn harmony(x: &[f32], rate: u32, params: &TuneParams, scale: Scale, steps: i32) -> Tuned {
    let notes = scale.notes_hz();
    let (tr, pitch) = voice_track(x, rate);
    tune_track(x, tr, &pitch, params, |t| {
        let on = quantize_hz(t, &notes);
        let k = notes.iter().position(|n| *n == on).unwrap_or(0) as i64 + steps as i64;
        notes[k.clamp(0, notes.len() as i64 - 1) as usize]
    })
}

/// One note per voiced run of `track` at least `min_s` long, from `notes_hz` in turn (cycling): a line sung
/// syllable by syllable.
pub fn notes_per_syllable(track: &PitchTrack, notes_hz: &[f32], min_s: f32) -> Vec<MelodyNote> {
    if notes_hz.is_empty() {
        return Vec::new();
    }
    let hop_s = track.hop as f32 / track.rate as f32;
    track
        .voiced_runs()
        .into_iter()
        .filter(|r| (r.end - r.start) as f32 * hop_s >= min_s)
        .enumerate()
        .map(|(k, r)| MelodyNote {
            start_s: track.time_s(r.start) as f32,
            secs: (r.end - r.start) as f32 * hop_s,
            hz: notes_hz[k % notes_hz.len()],
        })
        .collect()
}

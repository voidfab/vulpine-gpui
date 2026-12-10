//! When the lattice steps and when it rests: pure numbers, so the tests drive it without a GPU.
//!
//! - **A few generations a second.** A seed starts an episode: one step every [`STEP_S`] seconds, each asked for as a
//!   [`Wake::At`] (a timer, never a frame loop), at most [`EPISODE`] steps.
//! - **Rest it sees for itself.** Each generation's digest comes back from the GPU a step later ([`Cadence::observe`]);
//!   a digest seen again within [`MAX_PERIOD`] generations is a still life (period 1, an empty lattice included) or a
//!   cycle, and the lattice rests: [`Wake::Idle`], 0 frames, until the next seed.
//! - **Voice onsets** ([`OnsetTrack`]): a level that rises over [`ONSET_ON`] after a quiet stretch drops one seed.

use std::collections::VecDeque;

use vulpine_gpui_surface::Wake;

/// The longest cycle the lattice recognises, generations.
pub const MAX_PERIOD: u64 = 8;
/// Four generations a second.
pub const STEP_S: f64 = 0.25;
/// The most generations after a seed before the lattice rests regardless (16 s at four a second).
pub const EPISODE: u32 = 64;

/// Why the lattice rests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    /// Not seeded yet.
    Unseeded,
    /// A generation equal to the one before it (an empty lattice too).
    Still,
    /// A generation equal to one `period` generations before it.
    Cycle(u64),
    /// The episode's steps are spent.
    Spent,
}

/// The lattice's clock: when the next step is due, and whether it rests.
#[derive(Clone, Debug, PartialEq)]
pub struct Cadence {
    step_s: f64,
    episode: u32,
    left: u32,
    next: Option<f64>,
    generation: u64,
    seen: VecDeque<(u64, u64)>,
    rest: Option<Rest>,
}

impl Default for Cadence {
    fn default() -> Cadence {
        Cadence::new(STEP_S, EPISODE)
    }
}

impl Cadence {
    /// A clock stepping every `step_s` seconds, at most `episode` steps a seed; at rest until seeded.
    pub fn new(step_s: f64, episode: u32) -> Cadence {
        Cadence {
            step_s: step_s.max(1.0 / 120.0),
            episode: episode.max(1),
            left: 0,
            next: None,
            generation: 0,
            seen: VecDeque::new(),
            rest: Some(Rest::Unseeded),
        }
    }

    /// A seed landed at `now`: a new episode, its first step one interval on; what was seen before is forgotten.
    pub fn seeded(&mut self, now: f64) {
        self.left = self.episode;
        self.rest = None;
        self.seen.clear();
        self.next = Some(now + self.step_s);
    }

    /// Whether a step is due at `now`.
    pub fn due(&self, now: f64) -> bool {
        self.next.is_some_and(|t| now + 1e-9 >= t)
    }

    /// A step was taken at `now`: the generation it made. The next is due one interval after this one was (or one
    /// interval from now, when frames came late), unless the episode is spent.
    pub fn stepped(&mut self, now: f64) -> u64 {
        self.generation += 1;
        self.left = self.left.saturating_sub(1);
        if self.left == 0 {
            self.rest = Some(Rest::Spent);
            self.next = None;
        } else {
            let at = self.next.unwrap_or(now) + self.step_s;
            self.next = Some(if at <= now { now + self.step_s } else { at });
        }
        self.generation
    }

    /// Generation `generation`'s digest, read back from the GPU: a digest seen within [`MAX_PERIOD`] generations
    /// before it rests the lattice.
    pub fn observe(&mut self, generation: u64, digest: u64) {
        if self.rest.is_some() {
            return;
        }
        let repeat = self
            .seen
            .iter()
            .filter(|(g, d)| *d == digest && *g < generation && generation - *g <= MAX_PERIOD)
            .map(|(g, _)| generation - g)
            .min();
        if let Some(period) = repeat {
            self.rest = Some(if period == 1 {
                Rest::Still
            } else {
                Rest::Cycle(period)
            });
            self.next = None;
        }
        self.seen.push_back((generation, digest));
        while self.seen.len() > MAX_PERIOD as usize + 1 {
            self.seen.pop_front();
        }
    }

    /// The scene's answer: the next step's time, or rest.
    pub fn wake(&self) -> Wake {
        self.next.map_or(Wake::Idle, Wake::At)
    }

    /// Generations stepped since the lattice was made.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Why it rests (none while an episode runs).
    pub fn rest(&self) -> Option<Rest> {
        self.rest
    }

    /// Ends the episode now (Reduce Motion, a host that hides the lattice).
    pub fn stop(&mut self) {
        self.next = None;
        self.left = 0;
        self.rest.get_or_insert(Rest::Spent);
    }
}

/// A level that rises over this after a quiet stretch is an onset.
pub const ONSET_ON: f32 = 0.18;
/// Under this the voice is quiet.
pub const ONSET_OFF: f32 = 0.1;
/// The quiet stretch an onset needs before it, seconds (the dip between two syllables of a word is shorter; the
/// breath between phrases is longer).
pub const ONSET_GAP_S: f64 = 0.05;
/// The fewest seconds between two onsets.
pub const ONSET_MIN_S: f64 = 0.4;

/// Speech onsets in a level, sample by sample.
#[derive(Clone, Debug, PartialEq)]
pub struct OnsetTrack {
    quiet_since: Option<f64>,
    armed: bool,
    last: Option<f64>,
    count: u32,
}

/// Armed, as [`OnsetTrack::new`]: a host taking the default hears its first onset.
impl Default for OnsetTrack {
    fn default() -> OnsetTrack {
        OnsetTrack::new()
    }
}

impl OnsetTrack {
    pub fn new() -> OnsetTrack {
        OnsetTrack {
            quiet_since: Some(f64::NEG_INFINITY),
            armed: true,
            last: None,
            count: 0,
        }
    }

    /// The level at `now` (seconds; none is silence): whether it is an onset.
    pub fn feed(&mut self, now: f64, level: Option<f32>) -> bool {
        let level = level.unwrap_or(0.0);
        if level < ONSET_OFF {
            let since = *self.quiet_since.get_or_insert(now);
            if now - since >= ONSET_GAP_S {
                self.armed = true;
            }
            return false;
        }
        self.quiet_since = None;
        let spaced = self.last.is_none_or(|t| now - t >= ONSET_MIN_S);
        if self.armed && level >= ONSET_ON && spaced {
            self.armed = false;
            self.last = Some(now);
            self.count += 1;
            return true;
        }
        false
    }

    /// Onsets so far.
    pub fn count(&self) -> u32 {
        self.count
    }
}

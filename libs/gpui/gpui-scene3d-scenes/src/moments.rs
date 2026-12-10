//! Moments that matter: light that answers a conversation's beats instead of always glowing. A timeline of
//! [`Cue`]s (a wake, a reply landing, the voice's level, quiet) becomes three envelopes ([`Envelopes`]): the voice's
//! glow follows the level while it speaks, the wake and the landing flare at once and decay. A scene wrapped in
//! [`Steered`] reads them every frame (a bloom's intensity, an emissive scale) and asks for frames only while an
//! envelope moves, so at rest it draws nothing.
//!
//! - **Pure.** [`CueTimeline::levels_at`] is a closed form (each envelope an exponential between cues), so a replayed
//!   timeline is deterministic and testable without a device; nothing here knows a gateway, a phase name or a file.
//! - **Live or replayed.** [`MomentsControl::replay`] plays a recorded timeline from its next frame;
//!   [`MomentsControl::cue`] pushes a live cue at the control's own clock (the window's thread and the producer's read
//!   the same clock). A live push folds what came before into the envelopes' state, so a long session holds one cue.
//! - **Units.** Every level is 0..1; the caller maps it (the bloom's intensity, `1 + 3 x flare` on an emissive).

use std::sync::{Arc, Mutex};
use std::time::Instant;

use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake};

/// An envelope under this is at rest (a 1/512 step of a glow is not drawn).
pub const REST: f32 = 1.0 / 512.0;

/// One beat of a conversation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cue {
    /// The listener woke (a wake word, a press to talk).
    Wake,
    /// A reply landed (its first audible word, or a card drawn).
    Land,
    /// The voice's level now, 0..1 (a playback meter's reading).
    Voice(f32),
    /// The voice stopped.
    Quiet,
}

/// How the envelopes move, seconds and peaks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dynamics {
    /// The wake's flare, 0..1.
    pub wake_peak: f32,
    /// The landing's flare, 0..1.
    pub land_peak: f32,
    /// The flares' decay time constant.
    pub flare_tau: f32,
    /// The voice glow's rise and fall time constants.
    pub attack: f32,
    pub release: f32,
}

impl Default for Dynamics {
    fn default() -> Dynamics {
        Dynamics {
            wake_peak: 1.0,
            land_peak: 0.8,
            flare_tau: 0.45,
            attack: 0.04,
            release: 0.25,
        }
    }
}

/// The envelopes at one instant, each 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Envelopes {
    pub voice: f32,
    pub wake: f32,
    pub land: f32,
}

impl Envelopes {
    pub const REST: Envelopes = Envelopes {
        voice: 0.0,
        wake: 0.0,
        land: 0.0,
    };

    /// The glow while it speaks, and on a wake: what a bloom reads.
    pub fn glow(&self) -> f32 {
        self.voice.max(self.wake)
    }

    /// The flare on a wake and on a landing: what an emissive reads.
    pub fn flare(&self) -> f32 {
        self.wake.max(self.land)
    }

    pub fn at_rest(&self) -> bool {
        self.voice < REST && self.wake < REST && self.land < REST
    }
}

/// The envelopes' state at a time: the voice glow, its target, the two flares.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct State {
    t: f64,
    voice: f32,
    target: f32,
    wake: f32,
    land: f32,
}

impl State {
    fn advance(self, to: f64, s: Dynamics) -> State {
        let dt = (to - self.t).max(0.0) as f32;
        let tau = if self.target > self.voice {
            s.attack
        } else {
            s.release
        };
        let approach = (-dt / tau.max(1e-4)).exp();
        let decay = (-dt / s.flare_tau.max(1e-4)).exp();
        State {
            t: to.max(self.t),
            voice: self.target + (self.voice - self.target) * approach,
            target: self.target,
            wake: self.wake * decay,
            land: self.land * decay,
        }
    }

    fn apply(mut self, cue: Cue, s: Dynamics) -> State {
        match cue {
            Cue::Wake => self.wake = self.wake.max(s.wake_peak),
            Cue::Land => self.land = self.land.max(s.land_peak),
            Cue::Voice(level) => {
                self.target = if level.is_finite() {
                    level.clamp(0.0, 1.0)
                } else {
                    0.0
                }
            }
            Cue::Quiet => self.target = 0.0,
        }
        self
    }

    fn levels(&self) -> Envelopes {
        Envelopes {
            voice: self.voice,
            wake: self.wake,
            land: self.land,
        }
    }

    /// Seconds from this state until every envelope is under [`REST`] with no new cue; infinite while the voice holds
    /// a level.
    fn settles_in(&self, s: Dynamics) -> f64 {
        if self.target >= REST {
            return f64::INFINITY;
        }
        let fall = |x: f32, tau: f32| {
            if x > REST {
                f64::from(tau) * f64::from(x / REST).ln()
            } else {
                0.0
            }
        };
        fall(self.voice, s.release)
            .max(fall(self.wake, s.flare_tau))
            .max(fall(self.land, s.flare_tau))
    }
}

/// Cues in time order (seconds from the timeline's start), after a starting state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CueTimeline {
    seed: State,
    cues: Vec<(f64, Cue)>,
}

impl CueTimeline {
    /// A timeline of `cues` (sorted here; equal times keep their order), from rest at 0.
    pub fn new(mut cues: Vec<(f64, Cue)>) -> CueTimeline {
        cues.retain(|(t, _)| t.is_finite());
        cues.sort_by(|a, b| a.0.total_cmp(&b.0));
        CueTimeline {
            seed: State::default(),
            cues,
        }
    }

    /// The last cue's time (the seed's when there is none).
    pub fn end(&self) -> f64 {
        self.cues.last().map_or(self.seed.t, |c| c.0)
    }

    pub fn len(&self) -> usize {
        self.cues.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cues.is_empty()
    }

    fn state_at(&self, t: f64, s: Dynamics) -> State {
        self.cues
            .iter()
            .take_while(|(at, _)| *at <= t)
            .fold(self.seed, |state, (at, cue)| {
                state.advance(*at, s).apply(*cue, s)
            })
            .advance(t, s)
    }

    /// The envelopes at `t`.
    pub fn levels_at(&self, t: f64, s: Dynamics) -> Envelopes {
        self.state_at(t, s).levels()
    }

    /// When every envelope is at rest after the last cue (infinite if the voice is left holding a level).
    pub fn settled_at(&self, s: Dynamics) -> f64 {
        let end = self.end();
        end + self.state_at(end, s).settles_in(s)
    }

    /// `cue` at `t` (not before the last cue): what came before is folded into the seed, so the timeline holds one.
    fn push_live(&mut self, t: f64, cue: Cue, s: Dynamics) {
        let t = t.max(self.end());
        self.seed = self.state_at(t, s);
        self.cues = vec![(t, cue)];
    }
}

#[derive(Debug)]
struct Inner {
    timeline: CueTimeline,
    shape: Dynamics,
    /// The clock time the timeline's 0 sits at, once started.
    start: Option<f64>,
    /// A replay waits for its first frame to start.
    armed: bool,
}

/// The window's and the scene's handle on one timeline (main thread and producer thread), with its own clock.
#[derive(Clone, Debug)]
pub struct MomentsControl {
    inner: Arc<Mutex<Inner>>,
    epoch: Instant,
}

impl MomentsControl {
    /// A control holding `timeline`, at rest until [`Self::replay`] or a live [`Self::cue`].
    pub fn new(timeline: CueTimeline, shape: Dynamics) -> MomentsControl {
        MomentsControl {
            inner: Arc::new(Mutex::new(Inner {
                timeline,
                shape,
                start: None,
                armed: false,
            })),
            epoch: Instant::now(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().expect("moments lock poisoned")
    }

    /// The control's clock, seconds.
    pub fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }

    /// Plays the timeline again from its next frame (the caller wakes the view).
    pub fn replay(&self) {
        let mut held = self.lock();
        held.start = None;
        held.armed = true;
    }

    /// Replaces the timeline (at rest until a replay).
    pub fn set_timeline(&self, timeline: CueTimeline) {
        let mut held = self.lock();
        held.timeline = timeline;
        held.start = None;
        held.armed = false;
    }

    /// The timeline's time at clock `now`, starting an armed replay there.
    pub fn clock(&self, now: f64) -> f64 {
        let mut held = self.lock();
        if held.armed && held.start.is_none() {
            held.start = Some(now);
        }
        held.start.map_or(0.0, |start| now - start)
    }

    /// Whether an envelope moves at clock `now` (an armed replay that has not drawn yet counts).
    pub fn moving(&self, now: f64) -> bool {
        let held = self.lock();
        match held.start {
            None => held.armed,
            Some(start) => now - start <= held.timeline.settled_at(held.shape),
        }
    }

    /// The envelopes at clock `now`.
    pub fn levels(&self, now: f64) -> Envelopes {
        let held = self.lock();
        held.start.map_or(Envelopes::REST, |start| {
            held.timeline.levels_at(now - start, held.shape)
        })
    }

    /// A live cue at clock `now`.
    pub fn cue_now(&self, now: f64, cue: Cue) {
        let mut held = self.lock();
        let start = *held.start.get_or_insert(now);
        held.armed = true;
        let shape = held.shape;
        held.timeline.push_live(now - start, cue, shape);
    }

    /// A live cue now (the caller wakes the view).
    pub fn cue(&self, cue: Cue) {
        self.cue_now(self.now(), cue);
    }
}

/// Where a voice assistant's turn stands, as its face shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Phase {
    #[default]
    Idle,
    Listening,
    Thinking,
    Speaking,
}

impl Phase {
    /// The phase from its word (`armed` is listening).
    pub fn parse(word: &str) -> Option<Phase> {
        match word {
            "idle" => Some(Phase::Idle),
            "listening" | "armed" => Some(Phase::Listening),
            "thinking" => Some(Phase::Thinking),
            "speaking" => Some(Phase::Speaking),
            _ => None,
        }
    }
}

/// Turns a stream of (phase, voice level) readings into cues: a wake when it leaves idle for listening, a landing
/// when it starts speaking, the level while it speaks, quiet when it stops.
#[derive(Clone, Copy, Debug, Default)]
pub struct Follow {
    last: Phase,
}

impl Follow {
    /// The cues one reading adds (in order).
    pub fn step(&mut self, phase: Phase, level: f32) -> Vec<Cue> {
        let mut cues = Vec::new();
        if self.last == Phase::Idle && phase == Phase::Listening {
            cues.push(Cue::Wake);
        }
        if phase == Phase::Speaking {
            if self.last != Phase::Speaking {
                cues.push(Cue::Land);
            }
            cues.push(Cue::Voice(level));
        } else if self.last == Phase::Speaking {
            cues.push(Cue::Quiet);
        }
        self.last = phase;
        cues
    }
}

/// A scene whose look follows a [`MomentsControl`]: `apply` sets it from the envelopes before every frame.
pub struct Steered<S, F> {
    inner: S,
    control: MomentsControl,
    apply: F,
}

impl<S, F> Steered<S, F>
where
    S: Scene3d,
    F: FnMut(Envelopes, &mut S) + 'static,
{
    pub fn new(inner: S, control: MomentsControl, apply: F) -> Steered<S, F> {
        Steered {
            inner,
            control,
            apply,
        }
    }

    pub fn inner(&self) -> &S {
        &self.inner
    }
}

impl<S, F> Scene3d for Steered<S, F>
where
    S: Scene3d,
    F: FnMut(Envelopes, &mut S) + 'static,
{
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let now = self.control.now();
        self.control.clock(now);
        let levels = self.control.levels(now);
        (self.apply)(levels, &mut self.inner);
        let wake = self.inner.draw(f);
        if self.control.moving(now) {
            Wake::Frame
        } else {
            wake
        }
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        self.inner.rebuild(gpu, format)
    }
}

#[cfg(test)]
#[path = "moments_tests.rs"]
mod tests;

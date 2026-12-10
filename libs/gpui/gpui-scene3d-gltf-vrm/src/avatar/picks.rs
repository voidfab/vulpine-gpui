//! The typed expression picks every avatar scene takes (shared, VRM, Live2D and puppet2d draw from the same picks), and
//! the eased weights they draw from them.
//!
//! A pick is decision.v1-shaped: one `noul` answer, a value in `0..=1`, per expression question (`blink`, `happy`,
//! `aa`, ...). [`picks_from_nouls`] holds a reply's answers to the contract's own rules: an id the scene does not ask
//! is refused, so is a value outside `0..=1`. The decision model's `expression` choice becomes picks in `mood.rs`
//! ([`picks_from_answer`](super::picks_from_answer)).
//!
//! Each expression is named by its VRM 1.0 preset ([`Expression::question`]): the five emotions, blink and the five
//! lip vowels. A rig maps it onto what it has (the VRM onto its preset or ARKit channels, `vrm/presets.rs`; a Live2D
//! model and the puppet2d fox by a recipe over their parameters).
//!
//! [`stream_pick`] is the fake stream (the spike's `pick_at`): the test driver, and the showcase's stream button. A
//! [`LipTrack`] (the mouth shapes as lip weights) plays through the same ease ([`Command::Speak`]).
//!
//! The [`Ease`] also runs the face director (`Command::Face`: dwell, apex cap, onset and release, the blink schedule)
//! and the gaze (`Command::Gaze`: the split over spine, chest, neck, head and eyes), and [`Ease::face`] composes what
//! is drawn under the expression override table (`face.rs`).
//!
//! `Command::Mouth` is the mouth from the PLAYED audio, one reading at a time (the lips the host read off its player's
//! level, shaped by a vowel): the ease follows it quickly open ([`MOUTH_OPEN_TAU_S`]) and more slowly shut
//! ([`MOUTH_CLOSE_TAU_S`]), shuts it on its own once no reading came for [`MOUTH_STALE_S`], and draws it beside the lip
//! track by max.

use std::time::Duration;

use super::director::{Director, FacePick};
use super::face::{compose, Composed};
use super::gaze::{Gaze, GazePick, GazePose};
use super::lips::{LipTrack, Lips};

/// One expression a pick weighs: a VRM preset.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Expression {
    /// The eyes closed.
    Blink,
    /// A smile (a VRM's `happy` preset, `joy` in VRM 0.x).
    Happy,
    /// The mouth open on "aa" (`A` in VRM 0.x).
    Aa,
    /// The `angry` preset.
    Angry,
    /// The `sad` preset (`sorrow` in VRM 0.x).
    Sad,
    /// The `relaxed` preset (`fun` in VRM 0.x).
    Relaxed,
    /// The `surprised` preset (VRM 1.0 only: 0.x has none).
    Surprised,
    /// The lips on "ih" (`I` in VRM 0.x).
    Ih,
    /// The lips on "ou" (`U` in VRM 0.x).
    Ou,
    /// The lips on "ee" (`E` in VRM 0.x).
    Ee,
    /// The lips on "oh" (`O` in VRM 0.x).
    Oh,
}

/// How many expressions there are.
pub const EXPRESSIONS: usize = 11;

impl Expression {
    /// Every expression, in the order [`Weights`] holds them (the three first).
    pub const ALL: [Expression; EXPRESSIONS] = [
        Expression::Blink,
        Expression::Happy,
        Expression::Aa,
        Expression::Angry,
        Expression::Sad,
        Expression::Relaxed,
        Expression::Surprised,
        Expression::Ih,
        Expression::Ou,
        Expression::Ee,
        Expression::Oh,
    ];

    /// The five lip vowels, in [`Lips`] order (VRM 1.0's lip-sync presets).
    pub const VOWELS: [Expression; 5] = [
        Expression::Aa,
        Expression::Ih,
        Expression::Ou,
        Expression::Ee,
        Expression::Oh,
    ];

    /// The decision.v1 question id that asks for this expression (the VRM 1.0 preset's name).
    pub fn question(self) -> &'static str {
        match self {
            Expression::Blink => "blink",
            Expression::Happy => "happy",
            Expression::Aa => "aa",
            Expression::Angry => "angry",
            Expression::Sad => "sad",
            Expression::Relaxed => "relaxed",
            Expression::Surprised => "surprised",
            Expression::Ih => "ih",
            Expression::Ou => "ou",
            Expression::Ee => "ee",
            Expression::Oh => "oh",
        }
    }

    /// The expression a question id asks for.
    pub fn from_question(id: &str) -> Option<Expression> {
        Expression::ALL.into_iter().find(|e| e.question() == id)
    }

    /// Its place in [`Lips`] when it is a lip vowel.
    pub fn vowel(self) -> Option<usize> {
        Expression::VOWELS.iter().position(|v| *v == self)
    }

    /// Its place in [`Weights`].
    pub fn index(self) -> usize {
        self as usize
    }
}

/// The weights, in [`Expression::ALL`] order.
pub type Weights = [f32; EXPRESSIONS];

/// One typed pick: an expression's weight, held for `hold` and then eased back to 0 (`None`: held until the next pick
/// of the same expression).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Pick {
    pub expression: Expression,
    pub weight: f32,
    pub hold: Option<Duration>,
}

/// What the scene is told: a pick, or the fake stream on or off (the stream also sways the body, so the springs have
/// something to follow). `StreamFor` plays it for a while and stops it on the scene's own clock, so no thread or timer
/// of the window's has to. `Speak` plays a lip track from now; a new one replaces the one playing. `Face` offers a
/// gated face pick to the director (it may wait out the dwell), `Gaze` aims the gaze. `Mouth` is the played audio's
/// lips now (each weight clamped to `0..=1`, a NaN is 0), followed until the next reading.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Pick(Pick),
    Stream(bool),
    StreamFor(Duration),
    Speak(LipTrack),
    Face(FacePick),
    Gaze(GazePick),
    Mouth(Lips),
}

/// Why a reply's answers were refused.
#[derive(Clone, Debug, PartialEq)]
pub enum PickError {
    /// An answer for a question the scene does not ask (decision.v1's `answer_for_unasked_question`).
    Unasked(String),
    /// A `noul` outside `0..=1` or not a number.
    OutOfRange { question: String, value: f64 },
    /// The reply failed decision.v1's reply guard (`DecisionAnswer::check_reply`): the question and the guard's reason
    /// (`choice_not_in_criteria`, `probabilities_do_not_sum`, ...).
    Refused {
        question: String,
        reason: &'static str,
    },
}

impl std::fmt::Display for PickError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PickError::Unasked(id) => write!(f, "answer for an unasked question: {id}"),
            PickError::OutOfRange { question, value } => {
                write!(f, "{question}: noul {value} is outside 0..=1")
            }
            PickError::Refused { question, reason } => write!(f, "{question}: refused: {reason}"),
        }
    }
}

impl std::error::Error for PickError {}

/// A decision.v1 reply's `noul` answers (question id, value) as picks, each held for `hold`. All or nothing: one
/// refused answer refuses the reply.
pub fn picks_from_nouls(
    answers: &[(&str, f64)],
    hold: Option<Duration>,
) -> Result<Vec<Pick>, PickError> {
    answers
        .iter()
        .map(|(id, value)| {
            let expression = Expression::from_question(id)
                .ok_or_else(|| PickError::Unasked((*id).to_string()))?;
            if !(0.0..=1.0).contains(value) {
                return Err(PickError::OutOfRange {
                    question: (*id).to_string(),
                    value: *value,
                });
            }
            Ok(Pick {
                expression,
                weight: *value as f32,
                hold,
            })
        })
        .collect()
}

/// The fake stream's weights at `t` seconds (the `pick_at`): a blink every 2.4 s (closed about 160 ms), a slow smile,
/// and talk-like aa.
pub fn stream_pick(t: f64) -> Weights {
    let phase = t % 2.4;
    let blink = if phase < 0.16 {
        (phase / 0.16 * std::f64::consts::PI).sin()
    } else {
        0.0
    };
    let smile = 0.5 + 0.5 * (t * 0.7).sin();
    let aa = (0.5 + 0.5 * (t * 9.0).sin()) * (0.5 + 0.5 * (t * 1.3).sin());
    let mut w = [0.0; EXPRESSIONS];
    w[Expression::Blink.index()] = blink as f32;
    w[Expression::Happy.index()] = smile as f32;
    w[Expression::Aa.index()] = aa as f32;
    w
}

/// Within this of its target a weight is at rest (and snapped to it).
const REST: f32 = 1e-3;
/// The ease's time constant, seconds (three-rs's and the 80 ms).
const TAU_S: f64 = 0.08;
/// The played mouth's attack and release, seconds to close ~63% of the gap (Vigil's Live2D puppet's 35 / 90 ms: a
/// syllable opens at once, a pause closes it without a snap).
pub const MOUTH_OPEN_TAU_S: f64 = 0.035;
pub const MOUTH_CLOSE_TAU_S: f64 = 0.09;
/// A played mouth with no newer reading this long shuts (the player stopped, or its host went away).
pub const MOUTH_STALE_S: f64 = 0.4;

/// The weights eased toward the picks, on the surface's clock (`now`, seconds), so a scripted clock replays exactly.
#[derive(Debug, Default)]
pub struct Ease {
    /// The weights the last step left.
    pub now: Weights,
    target: Weights,
    /// When each held pick lets go, on the surface's clock.
    release: [Option<f64>; EXPRESSIONS],
    /// The fake stream runs (its weights replace the picks').
    pub streaming: bool,
    stream_from: f64,
    /// When a `StreamFor` stops the stream, on the surface's clock.
    stream_until: Option<f64>,
    last: Option<f64>,
    /// The lip track playing and when it started, on the surface's clock.
    speech: Option<(LipTrack, f64)>,
    /// The lip weights the last step left, in [`Lips`] order (0 when nothing is spoken).
    pub lips: Lips,
    /// The newest played reading and when it came, on the surface's clock.
    played: Option<(Lips, f64)>,
    /// The played mouth's lips the last step left (0 when shut).
    pub played_lips: Lips,
    /// The face director: gated face picks held, dwelt on, capped and released, and the blink schedule.
    pub director: Director,
    /// The director's and the blink schedule's weights the last step left, in [`Expression::ALL`] order.
    pub layered: Weights,
    /// The gaze, split over the body and the eyes.
    pub gaze: Gaze,
    /// The avatar lives at rest (a scene's idle life): the director keeps its blink schedule as if engaged, so a living
    /// avatar blinks with nothing said. Off by default: a resting view still draws nothing.
    pub alive: bool,
}

impl Ease {
    /// Takes one command at `now`.
    pub fn take(&mut self, command: Command, now: f64) {
        match command {
            Command::Pick(p) => {
                let i = p.expression.index();
                self.target[i] = p.weight.clamp(0.0, 1.0);
                self.release[i] = p.hold.map(|h| now + h.as_secs_f64());
            }
            Command::Stream(on) => self.stream(on, now),
            Command::StreamFor(d) => {
                self.stream(true, now);
                self.stream_until = Some(now + d.as_secs_f64());
            }
            Command::Speak(track) => self.speech = Some((track, now)),
            Command::Face(pick) => {
                self.director.offer(pick, now);
            }
            Command::Gaze(pick) => self.gaze.aim(pick),
            Command::Mouth(lips) => {
                let lips = lips.map(|w| if w.is_nan() { 0.0 } else { w.clamp(0.0, 1.0) });
                self.played = Some((lips, now));
            }
        }
    }

    fn stream(&mut self, on: bool, now: f64) {
        if on && !self.streaming {
            self.stream_from = now;
        }
        self.streaming = on;
        self.stream_until = None;
        if !on {
            self.target = [0.0; EXPRESSIONS];
        }
    }

    /// Steps to `now`: lets go of the holds that ran out, follows the stream while it runs, eases toward the targets,
    /// reads the lip track. Returns whether a weight still moves and the step's dt, seconds (0 on the first frame
    /// after rest, 0.1 at most).
    pub fn step(&mut self, now: f64) -> (bool, f64) {
        let dt = self.last.map_or(0.0, |l| (now - l).clamp(0.0, 0.1));
        self.last = Some(now);
        for (target, release) in self.target.iter_mut().zip(self.release.iter_mut()) {
            if release.is_some_and(|at| now >= at) {
                *target = 0.0;
                *release = None;
            }
        }
        if self.stream_until.is_some_and(|at| now >= at) {
            self.stream(false, now);
        }
        if self.streaming {
            self.target = stream_pick(now - self.stream_from);
        }
        let k = (1.0 - (-dt / TAU_S).exp()) as f32;
        let mut moving = false;
        for (w, target) in self.now.iter_mut().zip(self.target) {
            if (target - *w).abs() <= REST {
                *w = target;
            } else {
                *w += (target - *w) * k;
                moving = true;
            }
        }
        if let Some((track, from)) = &self.speech {
            // the track eases between its cues on its own (the 70 ms), so it is read, not eased again
            let t_ms = (now - from) * 1000.0;
            if t_ms >= track.settled_at() {
                self.lips = [0.0; 5];
                self.speech = None;
            } else {
                self.lips = track.at(t_ms);
                moving = true;
            }
        }
        // The played mouth follows its newest reading, quick to open and slower to shut; stale, it shuts
        let target = match self.played {
            Some((lips, at)) if now - at < MOUTH_STALE_S => lips,
            _ => [0.0; 5],
        };
        for (w, target) in self.played_lips.iter_mut().zip(target) {
            if (target - *w).abs() <= REST {
                *w = target;
            } else {
                let tau = if target > *w {
                    MOUTH_OPEN_TAU_S
                } else {
                    MOUTH_CLOSE_TAU_S
                };
                *w += (target - *w) * (1.0 - (-dt / tau).exp()) as f32;
                moving = true;
            }
        }
        if target == [0.0; 5] && self.played_lips == [0.0; 5] {
            self.played = None;
        }
        // The director draws its face and blinks while the avatar is engaged (a face held, a line spoken; a played
        // mouth open); once it lets go and nothing is spoken, the blinks stop too, so a resting view still draws
        // nothing
        let engaged = self.speech.is_some() || self.played.is_some() || self.alive;
        let (layered, directing) = self.director.update(now, engaged);
        self.layered = layered;
        let looking = self.gaze.step(dt as f32);
        (moving || directing || looking, dt)
    }

    /// The weight `expression` is drawn at, before the override table: the largest of its eased pick, the director's
    /// layer (its face, the blink schedule) and, for a lip vowel, the lip track's. Layers meet by max, never by sum.
    pub fn drawn(&self, expression: Expression) -> f32 {
        let w = self.now[expression.index()].max(self.layered[expression.index()]);
        expression
            .vowel()
            .map_or(w, |v| w.max(self.lips[v]).max(self.played_lips[v]))
    }

    /// What the rig draws this frame: every expression's [`drawn`](Ease::drawn) weight composed under the override
    /// table (`face.rs`: an emotion blends the blink out, surprise blocks it), with the categories' multipliers.
    pub fn face(&self) -> Composed {
        let drawn: Weights = std::array::from_fn(|i| self.drawn(Expression::ALL[i]));
        compose(&drawn)
    }

    /// The gaze as the rig draws it this frame: the body's share as smoothed, the eyes' share scaled by the face's
    /// look-at multiplier (an expression that overrides the look-at holds the eyes still).
    pub fn gaze_pose(&self) -> GazePose {
        let mut pose = self.gaze.pose();
        let look_at = self.face().look_at;
        pose.eyes = (pose.eyes.0 * look_at, pose.eyes.1 * look_at);
        pose
    }

    /// A lip track plays (the tests read it; the scene reads the step's `moving`).
    #[cfg(test)]
    pub fn speaking(&self) -> bool {
        self.speech.is_some()
    }

    /// The next hold to let go, on the surface's clock; or the director's next moment (a face waiting out its dwell, an
    /// apex easing to its sustain, a hold running out, the next blink); or when an open played mouth goes stale;
    /// whichever is first.
    pub fn next_release(&self) -> Option<f64> {
        self.release
            .iter()
            .flatten()
            .copied()
            .chain(self.director.next_event())
            .chain(self.played.map(|(_, at)| at + MOUTH_STALE_S))
            .reduce(f64::min)
    }

    /// Forgets the clock, so the first step after rest is 0 s long (a view that rested for a minute does not jump).
    pub fn rest(&mut self) {
        self.last = None;
    }
}

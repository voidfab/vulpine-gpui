//! Character: one motion character for every panel, switched in one setting. A character bundles the choices that are
//! hard to get right one widget at a time (how a thing enters and leaves, whether it overshoots, the rhythm of a
//! staggered run, how long holds last, how lively the ambient layer is, the spring a glide rides), so a host that reads
//! its entrances, exits and glides from one [`Character`] re-times every panel together.
//!
//! After takumi-motion's personality (src/personality.ts, the `Personality` fields and the snappy / smooth / playful
//! values; src/orchestrate.ts, `deceleratingStagger`; MIT, Copyright (c) 2026 elcoosp). Re-derived for a GPUI host: the
//! curves are this crate's [`Easing`] and [`SpringConfig`], an entrance is a pure function of the seconds since it
//! began (0 frames at rest: [`Entrance::done`] is the stop signal), and Reduce Motion collapses every character to one
//! plain fade with no rise, no stagger and no overshoot. No TypeScript, React or GIF code is taken.
//!
//! - [`Character::CALM`] is the default and keeps today's fade (160 ms in on the Glyph's decelerating curve, 120 ms
//!   out, no spring); [`Character::SNAPPY`] is quick with a confident overshoot; [`Character::PLAYFUL`] bounces.
//! - [`stagger_ms`]: when unit `i` of `n` starts, `Even` (a fixed gap) or `Out` (the same budget, front-loaded,
//!   each gap shorter than the last).

use crate::easing::Easing;
use crate::spring::{Spring, SpringConfig};

/// How a staggered run spaces its starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StaggerCurve {
    /// A fixed gap: unit `i` starts at `i x stagger` (mechanical).
    Even,
    /// The run's budget (`n x stagger`) spent front-loaded: the weights `2 (n - k) / (n (n + 1))` sum to one, so the
    /// gaps shrink across the run (organic).
    Out,
}

/// When unit `i` of a run of `n` starts, in ms after the run's start, with a base gap of `stagger_ms`. An index past
/// the run holds the whole budget; a run of one has no stagger.
pub fn stagger_ms(curve: StaggerCurve, i: usize, n: usize, stagger_ms: f64) -> f64 {
    if n <= 1 || i == 0 {
        return 0.0;
    }
    let i = i.min(n) as f64;
    let n = n as f64;
    match curve {
        StaggerCurve::Even => i * stagger_ms,
        // Sum over k < i of 2 (n - k) / (n (n + 1)), in closed form: i (2n - i + 1) / (n (n + 1)).
        StaggerCurve::Out => {
            let share = i * (2.0 * n - i + 1.0) / (n * (n + 1.0));
            (share * n * stagger_ms * 1000.0).round() / 1000.0
        }
    }
}

/// How long the reduced fade takes, every character alike.
pub const REDUCED_FADE_SECS: f64 = 0.12;

/// One motion character.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Character {
    /// The setting's key (`calm`, `snappy`, `playful`) and its word on a picker.
    pub key: &'static str,
    pub word: &'static str,
    /// The entrance's curve: its rise when no spring is set (it may overshoot).
    pub entrance: Easing,
    /// The entrance's opacity curve (never past 1).
    pub fade: Easing,
    /// The exit's curve: how content leaves.
    pub exit: Easing,
    /// The curve of an accent that should pop (a badge, an underline).
    pub overshoot: Easing,
    /// How long an entrance and an exit take.
    pub enter_secs: f64,
    pub exit_secs: f64,
    /// How far (in points) an entering thing rises into place.
    pub rise: f64,
    /// The base gap of a staggered run, and how the run spaces it.
    pub stagger_ms: f64,
    pub stagger_curve: StaggerCurve,
    /// A multiplier on a host's holds (above 1 is calmer).
    pub hold_bias: f64,
    /// How alive the ambient layer is, 0..1 (a breathing orb, a drifting glow).
    pub ambient: f64,
    /// The spring an entrance's rise and a glide ride; `None` uses the curves (and a critically damped glide).
    pub spring: Option<SpringConfig>,
    /// One line on its feel, for a picker's note.
    pub note: &'static str,
}

/// Where an entering thing is drawn: its opacity, how far below its place it sits (negative: past it, an overshoot),
/// and whether it has landed for good.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entrance {
    pub opacity: f64,
    pub offset: f64,
    pub done: bool,
}

impl Entrance {
    /// At rest in place.
    pub const LANDED: Entrance = Entrance {
        opacity: 1.0,
        offset: 0.0,
        done: true,
    };
}

/// The back-out curve (an overshoot of about a tenth), the CSS cubic-bezier easings.net names easeOutBack.
const BACK_OUT: Easing = Easing::CubicBezier(0.34, 1.56, 0.64, 1.0);

impl Character {
    /// Long glides, no overshoot, patient holds; today's fade.
    pub const CALM: Character = Character {
        key: "calm",
        word: "Calm",
        entrance: Easing::CubicBezier(0.2, 0.8, 0.2, 1.0),
        fade: Easing::CubicBezier(0.2, 0.8, 0.2, 1.0),
        exit: Easing::CubicBezier(0.4, 0.0, 1.0, 1.0),
        overshoot: Easing::EaseOut,
        enter_secs: 0.16,
        exit_secs: 0.12,
        rise: 6.0,
        stagger_ms: 30.0,
        stagger_curve: StaggerCurve::Out,
        hold_bias: 1.2,
        ambient: 0.6,
        spring: None,
        note: "Short fades, no overshoot.",
    };
    /// Quick in, a confident overshoot, short holds.
    pub const SNAPPY: Character = Character {
        key: "snappy",
        word: "Snappy",
        entrance: BACK_OUT,
        fade: Easing::EaseOut,
        exit: Easing::EaseIn,
        overshoot: BACK_OUT,
        enter_secs: 0.14,
        exit_secs: 0.10,
        rise: 12.0,
        stagger_ms: 28.0,
        stagger_curve: StaggerCurve::Out,
        hold_bias: 0.85,
        ambient: 0.8,
        spring: Some(SpringConfig {
            stiffness: 520.0,
            damping: 26.0,
            ..SpringConfig::DEFAULT
        }),
        note: "Quick, with a small overshoot.",
    };
    /// Bouncy springs, a lively ambient layer, a generous overshoot.
    pub const PLAYFUL: Character = Character {
        key: "playful",
        word: "Playful",
        entrance: BACK_OUT,
        fade: Easing::EaseOut,
        exit: Easing::CubicBezier(0.55, 0.0, 1.0, 0.45),
        overshoot: BACK_OUT,
        enter_secs: 0.22,
        exit_secs: 0.12,
        rise: 18.0,
        stagger_ms: 34.0,
        stagger_curve: StaggerCurve::Out,
        hold_bias: 1.0,
        ambient: 1.0,
        spring: Some(SpringConfig {
            stiffness: 300.0,
            damping: 17.0,
            ..SpringConfig::DEFAULT
        }),
        note: "Bouncy, with a lively overshoot.",
    };

    /// Every character, in a picker's order (the default first).
    pub const ALL: [Character; 3] = [Character::CALM, Character::SNAPPY, Character::PLAYFUL];

    /// The character a setting names.
    pub fn from_key(key: &str) -> Option<Character> {
        Character::ALL.into_iter().find(|c| c.key == key)
    }

    /// When unit `i` of a run of `n` starts, in seconds after the run's start.
    pub fn stagger(&self, i: usize, n: usize) -> f64 {
        stagger_ms(self.stagger_curve, i, n, self.stagger_ms) / 1000.0
    }

    /// A host's hold of `secs`, in this character's pacing.
    pub fn hold(&self, secs: f64) -> f64 {
        secs * self.hold_bias
    }

    /// The spring a glide (a card to its new cell, a panel to its new place) rides: the character's own, else a
    /// critically damped one as long as the entrance.
    pub fn glide(&self) -> SpringConfig {
        self.spring
            .unwrap_or_else(|| SpringConfig::from_response(self.enter_secs * 2.5, 1.0))
    }

    /// The rise's spring for one entrance, started at the unit's slot.
    fn rise_spring(&self, config: SpringConfig) -> Spring {
        // At rest within a twentieth of a point and a point a second: below what a frame shows, so the landing snaps.
        Spring::new(self.rise, 0.0, 0.0, config.with_rest(0.05, 1.0), 0.0)
    }

    /// Where unit `i` of `n` is drawn `since` seconds after the run started. Under `reduced`, every character is the
    /// same plain fade of [`REDUCED_FADE_SECS`] with no rise and no stagger.
    pub fn enter(&self, i: usize, n: usize, since: f64, reduced: bool) -> Entrance {
        if reduced {
            let p = ((since + 1e-9) / REDUCED_FADE_SECS).clamp(0.0, 1.0);
            return Entrance {
                opacity: if p >= 1.0 { 1.0 } else { p },
                offset: 0.0,
                done: p >= 1.0,
            };
        }
        // A nanosecond of slack, so a host reading at exactly `entrance_ends` lands however the sum rounds.
        let local = since - self.stagger(i, n) + 1e-9;
        if local < 0.0 || local.is_nan() {
            return Entrance {
                opacity: 0.0,
                offset: self.rise,
                done: false,
            };
        }
        let p = (local / self.enter_secs).clamp(0.0, 1.0);
        let opacity = if p >= 1.0 {
            1.0
        } else {
            self.fade.apply(p).clamp(0.0, 1.0)
        };
        let (offset, risen) = match self.spring {
            Some(config) => {
                let spring = self.rise_spring(config);
                if spring.is_settled(local) {
                    (0.0, true)
                } else {
                    (spring.position(local), false)
                }
            }
            None => (self.rise * (1.0 - self.entrance.apply(p)), p >= 1.0),
        };
        let done = p >= 1.0 && risen;
        Entrance {
            opacity,
            offset: if done { 0.0 } else { offset },
            done,
        }
    }

    /// When the last of `n` units has landed for good, in seconds after the run started (the host asks for frames
    /// until then and for none after).
    pub fn entrance_ends(&self, n: usize) -> f64 {
        let last = self.stagger(n.saturating_sub(1), n);
        let rise = match self.spring {
            Some(config) => {
                let spring = self.rise_spring(config);
                // The first 1 ms step at which the spring rests (the energy test: it stays at rest from then on).
                let mut t = 0.0;
                while !spring.is_settled(t) && t < 10.0 {
                    t += 0.001;
                }
                t
            }
            None => 0.0,
        };
        last + self.enter_secs.max(rise)
    }

    /// When a reduced run of any length has landed: one fade.
    pub fn entrance_ends_reduced(&self, _n: usize) -> f64 {
        REDUCED_FADE_SECS
    }

    /// How much of a leaving thing is drawn `since` seconds after it began to leave (1 whole, 0 gone).
    pub fn exit_amount(&self, since: f64, reduced: bool) -> f64 {
        let secs = if reduced {
            REDUCED_FADE_SECS
        } else {
            self.exit_secs
        };
        let p = (since / secs).clamp(0.0, 1.0);
        if p >= 1.0 {
            return 0.0;
        }
        let curve = if reduced { Easing::Linear } else { self.exit };
        (1.0 - curve.apply(p)).clamp(0.0, 1.0)
    }
}

impl Default for Character {
    fn default() -> Character {
        Character::CALM
    }
}

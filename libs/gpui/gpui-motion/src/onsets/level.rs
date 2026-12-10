//! The voice's onsets read off its level, as one envelope. Moved here from `vulpine_gpui_orb_styles::onsets`, with its
//! numbers unchanged.
//!
//! A level tells a look how loud the voice is; an onset tells it that a syllable, a word or a wake just started. A
//! host steps [`Kick`] with the voice it is following (the mic while the user speaks, the voice while the agent does),
//! read against a slow follower of itself: a rise past the follower is an onset, and the envelope jumps up and decays.
//! The wake word heard (`armed`) is an onset too. Where [`super::Onsets`] reads a spectrum's groups, this reads one
//! level, so a host with no spectrum (an orb face) still answers each syllable with a motion of its own.
//!
//! The envelope never fires more than three times a second ([`MIN_GAP`]): a look that lights on a kick stays inside
//! WCAG 2.3.1's three flashes a second whatever the voice does. It rests at 0 with no voice, and it is 0 under Reduce
//! Motion.

/// The shortest gap between two onsets, seconds: at most three a second (WCAG 2.3.1).
pub const MIN_GAP: f64 = 1.0 / 3.0;
/// The slow follower's time constant, seconds: a level above where it has been lately is an onset.
const FOLLOW: f64 = 0.12;
/// The envelope's decay time constant, seconds.
const DECAY: f64 = 0.28;
/// How far a level must rise above its follower to count as an onset.
const RISE: f64 = 0.08;
/// The longest step a frame takes, seconds (as an orb driver's).
const MAX_DT: f64 = 0.05;

/// The onset envelope's state (see the module docs): the level follower.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kick {
    follow: f64,
    kick: f64,
    since: f64,
    last: Option<f64>,
    armed: bool,
}

impl Default for Kick {
    /// At rest, ready to fire: a first onset (or a wake) kicks at once.
    fn default() -> Self {
        Kick {
            follow: 0.0,
            kick: 0.0,
            since: MIN_GAP,
            last: None,
            armed: false,
        }
    }
}

impl Kick {
    /// The envelope at `now` (seconds, the host's clock). `level` is the voice the host follows now, `None` when no
    /// voice drives it (idle, thinking, the mic off); `armed` is the wake word heard; `still` is Reduce Motion.
    pub fn step(&mut self, level: Option<f64>, armed: bool, still: bool, now: f64) -> f32 {
        let dt = match self.last {
            Some(last) if now > last => (now - last).min(MAX_DT),
            Some(_) => 0.0,
            None => 1.0 / 60.0,
        };
        self.last = Some(now);
        if still {
            *self = Kick {
                follow: level.unwrap_or(0.0),
                since: MIN_GAP,
                last: self.last,
                armed,
                kick: 0.0,
            };
            return 0.0;
        }
        self.since += dt;
        self.kick *= (-dt / DECAY).exp();
        let heard = level.filter(|l| l.is_finite()).map(|l| l.clamp(0.0, 1.0));
        let rise = heard.map_or(0.0, |l| l - self.follow);
        self.follow += (heard.unwrap_or(0.0) - self.follow) * (1.0 - (-dt / FOLLOW).exp());
        let woke = armed && !self.armed;
        self.armed = armed;
        if self.since >= MIN_GAP {
            let jump = if woke {
                1.0
            } else if rise > RISE {
                (rise * 3.0).clamp(0.4, 1.0)
            } else {
                0.0
            };
            if jump > self.kick {
                self.kick = jump;
                self.since = 0.0;
            }
        }
        if self.kick < 1e-3 {
            self.kick = 0.0;
        }
        self.kick as f32
    }

    /// Whether the envelope has come to rest at 0.
    pub fn at_rest(&self) -> bool {
        self.kick == 0.0
    }
}

#[cfg(test)]
#[path = "level_tests.rs"]
mod tests;

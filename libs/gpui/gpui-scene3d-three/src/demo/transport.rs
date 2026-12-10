//! Play, pause, restart: the demo's clock as the window drives it. Every method takes the caller's `now`, so the
//! rule is testable without sleeping. A transport that is not playing answers `Wake::Idle`: the view presents its
//! still frame once and then 0 frames. Its clock is the frames it is asked for, not the wall: while nothing draws it
//! (a hidden window parks the producer) it does not run, so it picks up where it was last seen. It knows a length and a card time, not a piece: any scripted scene can use it.

use std::sync::Mutex;
use std::time::Instant;

pub use vulpine_gpui_surface::surface3d::Wake;

#[derive(Clone, Copy, Debug, Default)]
struct State {
    playing: bool,
    /// The position when it last stopped, or when `since` was taken.
    position: f64,
    since: Option<Instant>,
    /// The last reading while it played (or the play itself): a gap past [`PARK_S`] since then was not drawn.
    seen: Option<Instant>,
    reduced: bool,
    /// It rests on the title card and has not played: play starts at the top.
    poster: bool,
}

/// The longest gap between two readings that still counts as playing, s: a late frame or a hitch runs the clock, a
/// parked producer (a hidden or occluded window draws nothing) does not.
pub const PARK_S: f64 = 0.25;

impl State {
    /// A playing transport nobody read for longer than [`PARK_S`] was not drawn: it resumes at `now` from where it
    /// was last seen.
    fn settle(&mut self, now: Instant) {
        if !self.playing {
            return;
        }
        if let Some(seen) = self.seen
            && now.saturating_duration_since(seen).as_secs_f64() > PARK_S
        {
            self.position = self.at(seen);
            self.since = Some(now);
        }
        self.seen = Some(now);
    }

    fn at(&self, now: Instant) -> f64 {
        match (self.playing, self.since) {
            (true, Some(since)) => {
                self.position + now.saturating_duration_since(since).as_secs_f64()
            }
            _ => self.position,
        }
    }
}

/// The transport, shared by the window (any thread) and the scene (its producer).
#[derive(Debug)]
pub struct Transport {
    /// The piece's length, s.
    length: f64,
    /// The still card's time, s: where it rests under Reduce Motion and as a poster.
    card: f64,
    state: Mutex<State>,
}

/// One reading of the transport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// The demo's time, s.
    pub t: f64,
    pub playing: bool,
}

impl Shot {
    /// The rest rule: frames only while it plays.
    pub fn wake(&self) -> Wake {
        if self.playing {
            Wake::Frame
        } else {
            Wake::Idle
        }
    }
}

impl Transport {
    /// A stopped transport at 0 for a piece `length` seconds long whose still card is at `card`.
    pub fn new(length: f64, card: f64) -> Transport {
        let length = length.max(0.0);
        Transport {
            length,
            card: card.clamp(0.0, length),
            state: Mutex::new(State::default()),
        }
    }

    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// Plays from where it stopped (from the top after the end). Reduce Motion holds the card instead.
    pub fn play(&self, now: Instant) {
        self.with(|s| {
            if s.reduced || s.playing {
                return;
            }
            if s.poster || s.position >= self.length {
                s.poster = false;
                s.position = 0.0;
            }
            s.playing = true;
            s.since = Some(now);
            s.seen = Some(now);
        });
    }

    pub fn pause(&self, now: Instant) {
        self.with(|s| {
            s.settle(now);
            s.position = s.at(now).min(self.length);
            s.playing = false;
            s.since = None;
        });
    }

    /// Play when stopped, pause when playing; true when it now plays.
    pub fn toggle(&self, now: Instant) -> bool {
        let playing = self.with(|s| s.playing);
        if playing {
            self.pause(now);
        } else {
            self.play(now);
        }
        self.with(|s| s.playing)
    }

    pub fn restart(&self, now: Instant) {
        self.with(|s| {
            if s.reduced {
                s.position = self.card;
                return;
            }
            s.position = 0.0;
            s.poster = false;
            s.playing = true;
            s.since = Some(now);
            s.seen = Some(now);
        });
    }

    /// Rests on the title card until it is played: what a tile shows when it opens.
    pub fn poster(&self) {
        self.with(|s| {
            s.playing = false;
            s.since = None;
            s.position = self.card;
            s.poster = true;
        });
    }

    /// Moves to `t`; a playing transport plays on from there. Reduce Motion holds the card.
    pub fn seek(&self, t: f64, now: Instant) {
        self.with(|s| {
            if s.reduced {
                return;
            }
            s.position = t.clamp(0.0, self.length);
            s.poster = false;
            if s.playing {
                s.since = Some(now);
                s.seen = Some(now);
            }
        });
    }

    /// Reduce Motion: the still title card, and play does nothing.
    pub fn set_reduced(&self, reduced: bool) {
        self.with(|s| {
            s.reduced = reduced;
            if reduced {
                s.playing = false;
                s.since = None;
                s.position = self.card;
            }
        });
    }

    pub fn reduced(&self) -> bool {
        self.with(|s| s.reduced)
    }

    /// The time now. Reaching the end stops it there.
    pub fn shot(&self, now: Instant) -> Shot {
        self.with(|s| {
            s.settle(now);
            let t = s.at(now);
            if s.playing && t >= self.length {
                s.playing = false;
                s.since = None;
                s.position = self.length;
            }
            Shot {
                t: if s.playing { t } else { s.position },
                playing: s.playing,
            }
        })
    }
}

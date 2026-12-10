//! The face director ("The director"): gated face picks become eased emotion weights that never flicker, and the eyes
//! blink on a schedule while the avatar is engaged.
//!
//! The constants are [open-annie](https://github.com/rehan-remade/open-annie)'s FaceDirector's (Apache-2.0,
//! `packages/core/src/faces.js`): only the numbers are taken, the code is this crate's: a face holds for at least
//! [`DWELL_S`] before another may replace it (an `alert` face, surprise, cuts in at once); an emotion preset is never
//! driven past [`APEX_CAP`]; each face family has its own onset and release ([`timing`]); a face rises over its onset
//! (the old face blends out under it), holds its apex, settles to a sustain, and lets go [`HOLD_S`] after its last
//! renewal (a renewal of the face on show extends the hold, never restarts it, up to [`RENEW_MAX_S`]). The variation
//! (apex length, sustain, gain) comes from a seeded generator, so a scripted pick stream replays exactly.
//!
//! The blink schedule is this contract's: a blink every 2.4 to 6 s (closing 60 ms, shut 30 ms, opening 90 ms), one
//! in seven a double, only while the director holds a face or a line is spoken: at rest the eyes stay open and the
//! view draws nothing. The override table (`face.rs`) then thins a blink under an emotion.

use super::picks::{Expression, Weights, EXPRESSIONS};

/// The least time a face shows before another may replace it, seconds.
pub const DWELL_S: f64 = 1.1;
/// No emotion preset is driven past this.
pub const APEX_CAP: f32 = 0.85;
/// A face with no renewal lets go after this long, seconds.
pub const HOLD_S: f64 = 4.5;
/// Renewals extend a face's hold to at most this long after it started, seconds.
pub const RENEW_MAX_S: f64 = 3.0 * HOLD_S;
/// How long the apex takes to settle to the sustain, seconds.
const SETTLE_S: f64 = 0.5;
/// Within this a weight is still (the director answers it does not move).
const STILL: f32 = 1e-4;

/// Blink timing, seconds.
pub const BLINK_CLOSE_S: f64 = 0.06;
pub const BLINK_SHUT_S: f64 = 0.03;
pub const BLINK_OPEN_S: f64 = 0.09;
/// The gap between blinks, seconds (uniform in the range).
pub const BLINK_EVERY_S: (f64, f64) = (2.4, 6.0);
/// One blink in this many is a double.
pub const BLINK_DOUBLE_ONE_IN: u64 = 7;
/// The gap inside a double blink, seconds.
const BLINK_DOUBLE_GAP_S: f64 = 0.12;

/// A face family: how fast its faces rise and fall.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Family {
    Calm,
    Warm,
    Down,
    Hot,
    /// Cuts in through the dwell.
    Alert,
}

/// A family's onset and release, seconds.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Timing {
    pub onset_s: f64,
    pub release_s: f64,
}

/// The onset and release of `family`'s faces.
pub const fn timing(family: Family) -> Timing {
    let (onset_s, release_s) = match family {
        Family::Alert => (0.12, 0.30),
        Family::Warm => (0.30, 0.42),
        Family::Down => (0.45, 0.60),
        Family::Hot | Family::Calm => (0.25, 0.42),
    };
    Timing { onset_s, release_s }
}

/// One face to show: its name (two picks of the same name are one face), its family, its mix of emotion presets
/// (each weight before the cap), and how strongly to show it, `0..=1`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct FacePick {
    pub name: &'static str,
    pub family: Family,
    pub mix: &'static [(Expression, f32)],
    pub intensity: f32,
}

/// What became of an offer.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Uptake {
    /// The face started now.
    Started,
    /// The face on show was renewed (its hold extended).
    Renewed,
    /// Another face is inside its dwell: this one waits and starts when the dwell ends (a later offer replaces it).
    Deferred,
}

/// What the director counted, for a window's words and a receipt.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectorCounts {
    pub started: u64,
    pub renewed: u64,
    pub deferred: u64,
    pub blinks: u64,
}

#[derive(Copy, Clone, Debug)]
struct Current {
    pick: FacePick,
    t0: f64,
    timing: Timing,
    apex_end: f64,
    sustain: f32,
    gain: f32,
    hold_until: f64,
}

/// A small seeded generator (splitmix64), so a scripted stream replays exactly.
#[derive(Copy, Clone, Debug)]
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `0..1`.
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn ease_in_out_cubic(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
    }
}

/// The blink schedule.
#[derive(Copy, Clone, Debug, Default)]
struct Blinker {
    /// When the next blink starts (`None`: not scheduled: the avatar is not engaged).
    next_at: Option<f64>,
    /// When the blink under way started.
    started: Option<f64>,
    /// A second blink follows this one.
    double: bool,
}

const BLINK_S: f64 = BLINK_CLOSE_S + BLINK_SHUT_S + BLINK_OPEN_S;

/// The lid's weight `t` seconds into a blink.
fn blink_shape(t: f64) -> f32 {
    let w = if t < BLINK_CLOSE_S {
        t / BLINK_CLOSE_S
    } else if t < BLINK_CLOSE_S + BLINK_SHUT_S {
        1.0
    } else {
        1.0 - (t - BLINK_CLOSE_S - BLINK_SHUT_S) / BLINK_OPEN_S
    };
    w.clamp(0.0, 1.0) as f32
}

/// The director: one face at a time, and the blinks.
#[derive(Clone, Debug)]
pub struct Director {
    rng: Rng,
    cur: Option<Current>,
    pending: Option<FacePick>,
    last_change: f64,
    /// The weights on show when the current face started (it blends them out over its onset).
    from: Weights,
    /// The weights the last update left.
    shown: Weights,
    blinker: Blinker,
    pub counts: DirectorCounts,
}

impl Default for Director {
    fn default() -> Director {
        Director::seeded(7)
    }
}

impl Director {
    /// A director whose variation comes from `seed`.
    pub fn seeded(seed: u64) -> Director {
        Director {
            rng: Rng(seed),
            cur: None,
            pending: None,
            last_change: f64::NEG_INFINITY,
            from: [0.0; EXPRESSIONS],
            shown: [0.0; EXPRESSIONS],
            blinker: Blinker::default(),
            counts: DirectorCounts::default(),
        }
    }

    /// Offers `pick` at `now`.
    pub fn offer(&mut self, pick: FacePick, now: f64) -> Uptake {
        if let Some(cur) = self.cur.as_mut()
            && cur.pick.name == pick.name
        {
            if !cur.pick.mix.is_empty() {
                cur.hold_until = (now + HOLD_S).min(cur.t0 + RENEW_MAX_S);
            }
            cur.pick.intensity = cur.pick.intensity.max(pick.intensity);
            self.pending = None;
            self.counts.renewed += 1;
            return Uptake::Renewed;
        }
        if pick.family != Family::Alert && now - self.last_change < DWELL_S {
            self.pending = Some(pick);
            self.counts.deferred += 1;
            return Uptake::Deferred;
        }
        self.start(pick, now);
        Uptake::Started
    }

    fn start(&mut self, pick: FacePick, now: f64) {
        self.from = self.shown;
        let timing = timing(pick.family);
        let apex_end = now + timing.onset_s + 0.6 + 0.6 * self.rng.unit();
        let sustain = (0.55 + 0.3 * self.rng.unit()) as f32;
        let gain = (0.88 + 0.24 * self.rng.unit()) as f32;
        // a face with no mix (neutral) only lets the last one go: it is over once its onset has blended that out, so
        // the director lets go (and the blinks stop) instead of holding an empty face
        let (apex_end, hold_until) = if pick.mix.is_empty() {
            let end = now + timing.onset_s;
            (end, end)
        } else {
            (apex_end, now + HOLD_S)
        };
        self.cur = Some(Current {
            pick,
            t0: now,
            timing,
            apex_end,
            sustain,
            gain,
            hold_until,
        });
        self.last_change = now;
        self.pending = None;
        self.counts.started += 1;
    }

    /// The face on show (`None`: none held).
    pub fn current(&self) -> Option<&'static str> {
        self.cur.map(|c| c.pick.name)
    }

    /// The face waiting out the dwell.
    pub fn pending(&self) -> Option<&'static str> {
        self.pending.map(|p| p.name)
    }

    /// Steps to `now`: starts a pending face whose dwell has passed, draws the current face's envelope and the blink
    /// schedule (which runs while a face is held or `engaged`). Returns the director's weights and whether they still
    /// move.
    pub fn update(&mut self, now: f64, engaged: bool) -> (Weights, bool) {
        if let Some(pick) = self.pending
            && now - self.last_change >= DWELL_S
        {
            self.start(pick, now);
        }
        let mut target = [0.0f32; EXPRESSIONS];
        let mut blend_from = 0.0f64;
        let mut moving = false;
        if let Some(c) = self.cur {
            let t = now - c.t0;
            let env = if t < c.timing.onset_s {
                blend_from = 1.0 - ease_in_out_cubic(t / c.timing.onset_s);
                moving = true;
                1.0
            } else if now < c.apex_end {
                1.0
            } else if now < c.hold_until {
                let x = (now - c.apex_end) / SETTLE_S;
                moving |= x < 1.0;
                1.0 + (f64::from(c.sustain) - 1.0) * ease_in_out_cubic(x)
            } else {
                moving = true;
                f64::from(c.sustain)
                    * (1.0 - ease_in_out_cubic((now - c.hold_until) / c.timing.release_s))
            };
            if now >= c.hold_until + c.timing.release_s {
                self.cur = None;
            }
            for (e, w) in c.pick.mix {
                target[e.index()] =
                    (w * env as f32 * c.gain * c.pick.intensity * APEX_CAP).clamp(0.0, APEX_CAP);
            }
        }
        let k = blend_from as f32;
        let mut shown: Weights =
            std::array::from_fn(|i| target[i] + (self.from[i] - target[i]) * k);
        let (blink, blinking) = self.blink(now, engaged || self.cur.is_some());
        shown[Expression::Blink.index()] = shown[Expression::Blink.index()].max(blink);
        moving |= blinking;
        moving |= shown
            .iter()
            .zip(self.shown)
            .any(|(a, b)| (a - b).abs() > STILL);
        self.shown = shown;
        (shown, moving)
    }

    /// The blink's weight at `now` and whether a blink is under way.
    fn blink(&mut self, now: f64, engaged: bool) -> (f32, bool) {
        if let Some(started) = self.blinker.started {
            let t = now - started;
            if t < BLINK_S {
                return (blink_shape(t), true);
            }
            self.blinker.started = None;
            if self.blinker.double {
                self.blinker.double = false;
                self.blinker.next_at = Some(started + BLINK_S + BLINK_DOUBLE_GAP_S);
            }
        }
        if !engaged {
            self.blinker.next_at = None;
            return (0.0, false);
        }
        let Some(next_at) = self.blinker.next_at else {
            let (lo, hi) = BLINK_EVERY_S;
            self.blinker.next_at = Some(now + lo + (hi - lo) * self.rng.unit());
            return (0.0, false);
        };
        if now < next_at {
            return (0.0, false);
        }
        self.blinker.started = Some(now);
        self.counts.blinks += 1;
        let (lo, hi) = BLINK_EVERY_S;
        self.blinker.double = self.rng.next_u64().is_multiple_of(BLINK_DOUBLE_ONE_IN);
        self.blinker.next_at = Some(now + BLINK_S + lo + (hi - lo) * self.rng.unit());
        (blink_shape(0.0), true)
    }

    /// The next moment the director's weights change on their own: a pending face's start, the apex's settling, the
    /// hold's end, the next blink (`None` when nothing is held or scheduled).
    pub fn next_event(&self) -> Option<f64> {
        let face = self.cur.map(|c| {
            if c.apex_end > c.t0 + c.timing.onset_s && self.shown_settled_before(c) {
                c.hold_until
            } else {
                c.apex_end.min(c.hold_until)
            }
        });
        let pending = self.pending.map(|_| self.last_change + DWELL_S);
        [face, pending, self.blinker.next_at]
            .into_iter()
            .flatten()
            .reduce(f64::min)
    }

    /// Whether the current face has already settled to its sustain (its apex passed), so its next change is the hold's
    /// end.
    fn shown_settled_before(&self, c: Current) -> bool {
        c.pick.mix.iter().all(|(e, w)| {
            let sustain =
                (w * c.sustain * c.gain * c.pick.intensity * APEX_CAP).clamp(0.0, APEX_CAP);
            (self.shown[e.index()] - sustain).abs() <= STILL
        })
    }
}

//! The thinking lattice's rules (here rather than in vulpine-gpui-scene3d-scenes, so a host without the 3D view draws
//! the same lattice): what the model's work looks like over time, as plain numbers.
//!
//! - **Fed from what a host already observes.** A host reduces what it sees of a turn to a [`Reading`] (what the newest
//!   turn is doing, its tool calls so far, how much reply text has arrived) and hands each one to
//!   [`Observations::observe`]. [`Observations::drive`] answers what to draw ([`Drive`]) and whether it still moves; it
//!   is pure, so the tests drive it with numbers.
//! - **Two painters, one lattice.** vulpine-gpui-scene3d-scenes draws a [`Drive`] in one WGSL pass on the 3D view (the
//!   Mac's conversation window); [`dots`] samples the same nodes, edges, pulses, rings and sweep as round dots a host
//!   paints as GPUI quads (the phone's Talk), with the same integer hash, so both put a node in the same place.
//! - **At rest it moves nothing.** Once the fade is done, or a turn seems to work with no new reading for
//!   [`STALE_S`] (a dropped link, a turn whose end never came), [`Observations::drive`] says it is still: a host draws
//!   the dim lattice once and asks for no frame. [`Animating::Still`] (Reduce Motion) draws one still frame per change;
//!   [`Animating::Canary`] never rests, for an idle test that must catch it.
//!
//! No vulpine type.

/// The fade from working to rest, seconds.
pub const REST_FADE_S: f64 = 1.2;
/// A turn that seems to work with no new reading for this long rests (seconds).
pub const STALE_S: f64 = 30.0;
/// How long a tool call's rings run, seconds.
pub const TOOL_RING_S: f64 = 2.4;
/// How long a burst of tokens keeps running after the last text arrived, seconds.
pub const TOKEN_TAIL_S: f64 = 0.7;
/// Reply bytes a second that light every token lane (a fast stream).
pub const FULL_RATE: f64 = 400.0;
/// A lattice cell, points.
pub const CELL_PT: f32 = 18.0;
/// How far a node sits from its cell's center, a share of the cell (each way).
pub const JITTER: f32 = 0.62;

/// What the newest turn is doing, as the host last observed it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Work {
    /// No turn, or the newest one is done: at rest.
    #[default]
    Rest,
    /// Dispatched to the model, no reply text yet: the provider is waited on.
    Wait,
    /// A tool call runs.
    Tool,
    /// The reply streams.
    Reply,
}

impl Work {
    /// The state in a word (a label beside the picture, a log line).
    pub fn word(self) -> &'static str {
        match self {
            Work::Rest => "at rest",
            Work::Wait => "waiting on the model",
            Work::Tool => "calling a tool",
            Work::Reply => "replying",
        }
    }
}

/// One observation: what the newest turn does, its tool calls so far, the reply's bytes so far, and which turn it is
/// (a new `turn` starts the counts again).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub work: Work,
    pub tools: u32,
    pub reply_bytes: u64,
    pub turn: u64,
}

/// What one frame draws: each 0..1 except `tool` (the newest call's rings' age in seconds, below 0 for none) and
/// `time` (the pulses' clock, seconds).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drive {
    pub time: f32,
    pub activity: f32,
    pub tool: f32,
    pub tokens: f32,
    pub glow: f32,
    pub wait: f32,
}

impl Drive {
    /// The still lattice at rest.
    pub const REST: Drive = Drive {
        time: 0.0,
        activity: 0.0,
        tool: -1.0,
        tokens: 0.0,
        glow: 0.0,
        wait: 0.0,
    };
}

/// How a lattice moves: `Live` pulses while the model works, fades to rest, then moves nothing; `Still` (Reduce Motion)
/// draws one still frame per change (lit while the model works, dim at rest); `Canary` never rests (an idle test's
/// canary, which must be caught).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Animating {
    #[default]
    Live,
    Still,
    Canary,
}

/// The observations over time: when the work changed, the newest tool call, the reply's bytes and rate.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Observations {
    reading: Reading,
    /// When the newest observation that changed something came (seconds on the host's clock).
    last_change: f64,
    /// When the turn started working (a pulses' phase that does not jump between states).
    working_since: Option<f64>,
    /// When the newest tool call started.
    tool_at: Option<f64>,
    /// When reply text last arrived, and the rate it arrived at (bytes a second, smoothed).
    text_at: Option<f64>,
    rate: f64,
    /// When the work last went to rest (the fade's start).
    rest_at: Option<f64>,
}

impl Observations {
    /// The reading now.
    pub fn reading(&self) -> Reading {
        self.reading
    }

    /// Takes one observation at `now` (seconds). True when it changes what is drawn (the host wakes).
    pub fn observe(&mut self, r: Reading, now: f64) -> bool {
        let was = self.reading;
        if r == was {
            return false;
        }
        let new_turn = r.turn != was.turn;
        if r.work != Work::Rest {
            if was.work == Work::Rest || new_turn || self.working_since.is_none() {
                self.working_since = Some(now);
                self.rate = 0.0;
                self.text_at = None;
                self.tool_at = None;
            }
            self.rest_at = None;
        } else if was.work != Work::Rest {
            self.rest_at = Some(now);
        }
        // a reading at rest starts no rings and no token lanes (a window opened after a turn shows a still lattice)
        let working = r.work != Work::Rest;
        if working && r.tools > if new_turn { 0 } else { was.tools } {
            self.tool_at = Some(now);
        }
        let before = if new_turn { 0 } else { was.reply_bytes };
        if working && r.reply_bytes > before {
            let grown = (r.reply_bytes - before) as f64;
            let dt = self.text_at.map_or(0.25, |at| (now - at).max(0.05));
            let rate = grown / dt;
            self.rate = if self.rate == 0.0 {
                rate
            } else {
                self.rate * 0.6 + rate * 0.4
            };
            self.text_at = Some(now);
        }
        self.reading = r;
        self.last_change = now;
        true
    }

    /// When the work rests at `now`: the fade's start, `None` while it works. A turn that seems to work but has seen
    /// no reading for [`STALE_S`] rests from then.
    fn rested_at(&self, now: f64) -> Option<f64> {
        match self.reading.work {
            Work::Rest => Some(self.rest_at.unwrap_or(f64::NEG_INFINITY)),
            _ if now - self.last_change >= STALE_S => Some(self.last_change + STALE_S),
            _ => None,
        }
    }

    /// What to draw at `now`, and whether it still moves (a host asks for another frame only then).
    pub fn drive(&self, now: f64, animating: Animating) -> (Drive, bool) {
        let rested = self.rested_at(now);
        let work = if rested.is_some() {
            Work::Rest
        } else {
            self.reading.work
        };
        if animating == Animating::Still {
            let glow = if work == Work::Rest { 0.0 } else { 1.0 };
            let activity = match work {
                Work::Rest => 0.0,
                Work::Wait => 0.3,
                Work::Tool => 0.5,
                Work::Reply => 0.7,
            };
            return (
                Drive {
                    activity,
                    glow,
                    ..Drive::REST
                },
                false,
            );
        }
        let since = self.working_since.unwrap_or(now);
        let time = ((now - since).max(0.0) % 600.0) as f32;
        let ring = |at: Option<f64>| {
            at.map(|at| now - at)
                .filter(|age| (0.0..TOOL_RING_S).contains(age))
                .map_or(-1.0, |age| age as f32)
        };
        let (look, moving) = match rested {
            Some(at) => {
                let faded = settled((now - at) / REST_FADE_S);
                let glow = (1.0 - faded) as f32;
                (
                    Drive {
                        time,
                        activity: 0.25 * glow,
                        // a ring still running when the fade ends goes with it: the still lattice has none
                        tool: if faded < 1.0 {
                            ring(self.tool_at)
                        } else {
                            -1.0
                        },
                        glow,
                        ..Drive::REST
                    },
                    faded < 1.0,
                )
            }
            None => {
                let tail = self
                    .text_at
                    .map_or(0.0, |at| 1.0 - settled((now - at) / TOKEN_TAIL_S));
                let tokens = ((self.rate / FULL_RATE).clamp(0.15, 1.0) * tail) as f32;
                let (activity, wait) = match work {
                    Work::Wait => {
                        // the longer the wait, the busier the lattice (up to 0.45 at 3 s)
                        let waited = ((now - since) / 3.0).clamp(0.0, 1.0) as f32;
                        (0.25 + 0.2 * waited, 1.0)
                    }
                    Work::Tool => (0.5, 0.0),
                    _ => (0.55 + 0.35 * tokens, 0.0),
                };
                (
                    Drive {
                        time,
                        activity,
                        tool: ring(self.tool_at),
                        tokens,
                        glow: 1.0,
                        wait,
                    },
                    true,
                )
            }
        };
        (look, moving || animating == Animating::Canary)
    }
}

/// How far a ramp has run, 0..1, where a hair under 1 (a float's rounding) is done: a fade that ends at `now` rests.
fn settled(x: f64) -> f64 {
    if x >= 1.0 - 1e-9 {
        1.0
    } else {
        x.clamp(0.0, 1.0)
    }
}

/// The colors a lattice draws with, as display bytes (0..1, alpha 1): the host's look, never the painter's choice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LatticeColors {
    /// The picture's ground (the host's, so the band sits in it).
    pub ground: [f32; 4],
    /// The edges and the nodes at rest.
    pub edge: [f32; 4],
    /// The pulses and the lit nodes.
    pub pulse: [f32; 4],
    /// A tool call's rings.
    pub tool: [f32; 4],
    /// The reply's tokens.
    pub token: [f32; 4],
    /// The provider wait's sweep.
    pub wait: [f32; 4],
}

impl LatticeColors {
    /// A color from `0xRRGGBB`.
    pub fn rgb(hex: u32) -> [f32; 4] {
        let channel = |shift: u32| ((hex >> shift) & 0xff) as f32 / 255.0;
        [channel(16), channel(8), channel(0), 1.0]
    }

    /// The inks (after the reference board): near-black ground, signal blue, acid green, white, amber.
    pub fn signal() -> LatticeColors {
        LatticeColors {
            ground: LatticeColors::rgb(0x03040a),
            edge: LatticeColors::rgb(0x0a1452),
            pulse: LatticeColors::rgb(0x1a3dff),
            tool: LatticeColors::rgb(0x38ff87),
            token: LatticeColors::rgb(0xebf7ff),
            wait: LatticeColors::rgb(0xfcd34d),
        }
    }
}

/// What the lattice draws in each kind of work, at a fixed clock (the gates' and the benches' states).
pub fn states() -> [(&'static str, Drive); 4] {
    [
        ("rest", Drive::REST),
        (
            "wait",
            Drive {
                time: 1.3,
                activity: 0.4,
                glow: 1.0,
                wait: 1.0,
                ..Drive::REST
            },
        ),
        (
            "tool",
            Drive {
                time: 2.1,
                activity: 0.5,
                tool: 0.7,
                glow: 1.0,
                ..Drive::REST
            },
        ),
        (
            "reply",
            Drive {
                time: 3.4,
                activity: 0.85,
                tokens: 0.9,
                glow: 1.0,
                ..Drive::REST
            },
        ),
    ]
}

// The lattice as round dots, for a host that paints GPUI quads (a phone).
pub mod dots;

#[cfg(test)]
#[path = "lattice_tests.rs"]
mod tests;

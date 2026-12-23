//! The Iris's thinking reticle as a target lock. The pure motion the face uploads and the fragment mirrors:
//!
//! - **the sweep head** glides round the sixty fibres on a continuous clock ([`head`]): its place is a real number of
//!   fibres, never a step, and it moves under one fibre between two 60 Hz frames ([`MAX_FIBRES_PER_S`]);
//! - **the laps accelerate into a lock**: the first lap takes [`LAP_START_S`], each after it is quicker, closing on
//!   [`LAP_LOCK_S`] with the time constant [`ACCEL_TAU_S`] ([`speed`], [`acquire`]);
//! - **the comet tail**: every fibre flares as the head passes and cools behind it, an exponential over the fibres
//!   behind the head whose length grows as the laps tighten ([`tail`], [`heat`]);
//! - **the lock flash** ([`FLASH_RISE_S`], [`FLASH_FALL_S`]): one bloom when the search hands off to the speaking lock;
//! - **the flash bound** (WCAG 2.3.1): no element lights more than three times a second. A fibre flares once a lap and
//!   a lap is never shorter than a second; the lock flash, the tightening ring and the speaking pulse keep
//!   [`FLASH_GAP_S`] between starts; the search and the lock change direction at most every [`FLASH_GAP_S`] / 2.

/// The fibres round the core (the fragment's sixty).
pub const FIBRES: f64 = 60.0;
/// The first lap of a search, seconds: slow, acquiring.
pub const LAP_START_S: f64 = 1.8;
/// The lap the search closes on, seconds: 57 fibres a second, 0.95 of a fibre a frame at 60 Hz.
pub const LAP_LOCK_S: f64 = 60.0 / 57.0;
/// How fast the laps tighten, seconds (the speed is within 5 % of the lock lap after three of these).
pub const ACCEL_TAU_S: f64 = 1.6;
/// The fastest the head may travel: one fibre a 60 Hz frame.
pub const MAX_FIBRES_PER_S: f64 = 60.0;
/// The comet tail's length, fibres to fall to 1/e: short while acquiring, long when nearly locked.
pub const TAIL_START: f64 = 3.0;
pub const TAIL_LOCK: f64 = 9.0;
/// The lock flash: a quick bloom, then the speaking lock alone.
pub const FLASH_RISE_S: f64 = 0.12;
pub const FLASH_FALL_S: f64 = 0.28;
/// The least time between two starts of one light (a lock flash, a tightening ring, a speaking pulse), seconds: three
/// a second at most, the WCAG 2.3.1 general flash bound.
pub const FLASH_GAP_S: f64 = 0.34;

/// Cumulative counters for a single search. A host can combine multiple
/// updates before a draw without dropping a lap. No call text or identifiers.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ToolLaps {
    /// Local generation, changed when a different search starts.
    pub turn: u64,
    pub started: u32,
    pub finished: u32,
}

/// Work is counted, not sampled from an on/off flag. The first call
/// catches the existing search in flight. Each start buys exactly one
/// revolution, even if the next redraw sees several starts together.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Sweep {
    seen: ToolLaps,
    origin: f64,
    travel: f64,
    returned: Option<f64>,
    reply: Option<f64>,
    power: f64,
}

impl Sweep {
    pub fn active(self) -> bool {
        self.seen.started != 0
    }

    pub fn position(self, clock: f64) -> f64 {
        if self.active() {
            self.origin + self.travel
        } else {
            head(clock)
        }
    }

    pub fn light(self) -> f64 {
        self.power
    }

    pub fn range(self) -> f64 {
        f64::from(self.seen.finished.min(3))
    }

    pub fn pull(self, at: f64) -> f64 {
        self.reply.map_or(0., |start| {
            let p = (at - start) / 0.46;
            if p < 1. {
                p
            } else {
                0.
            }
        })
    }

    /// Consume muted or reduced updates without replaying them on resume.
    pub fn park(&mut self, tools: ToolLaps) {
        *self = Self {
            seen: tools,
            travel: FIBRES * f64::from(tools.started),
            ..Self::default()
        };
    }

    /// Return the strength of a single lock, never one per overlapping
    /// result. A short quiet interval joins runs of back-to-back calls.
    pub fn step(
        &mut self,
        tools: ToolLaps,
        clock: f64,
        at: f64,
        dt: f64,
        speaking: bool,
    ) -> Option<f64> {
        if tools.started == 0 {
            *self = Self::default();
            return None;
        }
        if !self.active() || tools.turn != self.seen.turn || tools.started < self.seen.started {
            *self = Self {
                origin: self.position(clock),
                ..Self::default()
            };
        } else if !speaking {
            let target = FIBRES * f64::from(tools.started);
            let distance = (target - self.travel).max(0.);
            // Brake through the last four fibres without asymptotically
            // crawling to a stop. Never borrow time from a hidden window.
            let brake = (distance / 4.).clamp(0.04, 1.).sqrt();
            self.travel += distance.min(speed(clock) * brake * dt);
        }
        self.power = (self.power + dt / 0.18).min(1.);
        if tools.finished < tools.started {
            self.returned = None;
            if tools.finished > self.seen.finished && self.pull(at) == 0. {
                self.reply = Some(at);
            }
        } else if tools.finished != self.seen.finished {
            self.returned = Some(at);
        }
        self.seen = tools;
        if self
            .returned
            .is_some_and(|t| speaking || at - t >= FLASH_GAP_S / 2.)
        {
            self.returned = None;
            Some(0.40 + 0.20 * self.range())
        } else {
            None
        }
    }
}

/// The three arcs' search: a third of a turn every [`ARCS_BEAT_S`] on average, as the beats were, but on a speed that
/// surges and eases once every [`ARCS_SURGE_S`] between `1 - ARCS_SURGE` and `1 + ARCS_SURGE` of that mean, never
/// stopping. The 240 ms sweep then 120 ms hold read as "the second hand on a watch".
pub const ARCS_BEAT_S: f64 = 0.36;
pub const ARCS_SURGE_S: f64 = 0.72;
pub const ARCS_SURGE: f64 = 0.55;

/// The acquiring brackets: four marks at the quarters slide in from behind the blades and turn into line as the laps
/// tighten, so that at the lock they lie where the speaking lock's four ticks snap in (the ticks span 0.70 to 0.92 of
/// the aperture's radius, at the quarters). Radii are fractions of that radius, the twist in radians.
pub const BRACKET_FAR: f64 = 0.98;
pub const BRACKET_LOCK: f64 = 0.81;
pub const BRACKET_HALF: f64 = 0.11;
pub const BRACKET_TWIST: f64 = std::f64::consts::FRAC_PI_4;

// The flash bound, held when the crate compiles: the head never passes more than a fibre a 60 Hz frame, so the fastest
// lap is at least a second and a fibre flares at most once a second; the other lights start at most three times a
// second.
const _: () = assert!(
    FIBRES / LAP_LOCK_S <= MAX_FIBRES_PER_S
        && LAP_LOCK_S >= 1.0
        && LAP_START_S > LAP_LOCK_S
        && 1.0 / FLASH_GAP_S <= 3.0
);

fn rate(lap: f64) -> f64 {
    FIBRES / lap
}

/// How far the search has closed on its lock, 0 at its start to 1: `1 - e^(-t / tau)`.
pub fn acquire(t: f64) -> f64 {
    1.0 - (-t.max(0.0) / ACCEL_TAU_S).exp()
}

/// The head's speed `t` seconds into a search, fibres a second.
pub fn speed(t: f64) -> f64 {
    let (w0, w1) = (rate(LAP_START_S), rate(LAP_LOCK_S));
    w0 + (w1 - w0) * acquire(t)
}

/// The head's place `t` seconds into a search, fibres from the first (not wrapped): the integral of [`speed`].
pub fn head(t: f64) -> f64 {
    let t = t.max(0.0);
    let (w0, w1) = (rate(LAP_START_S), rate(LAP_LOCK_S));
    w1 * t - (w1 - w0) * ACCEL_TAU_S * (1.0 - (-t / ACCEL_TAU_S).exp())
}

/// The three arcs' place `t` seconds into a search, turns (not wrapped): the integral of a speed of
/// `(1 - ARCS_SURGE * cos(2 pi t / ARCS_SURGE_S)) / (3 ARCS_BEAT_S)` turns a second, so the arcs set off slowly, surge
/// and ease, and never hold.
pub fn arcs(t: f64) -> f64 {
    let t = t.max(0.0);
    let w = 1.0 / (3.0 * ARCS_BEAT_S);
    let k = std::f64::consts::TAU / ARCS_SURGE_S;
    w * (t - ARCS_SURGE / k * (k * t).sin())
}

/// The acquiring brackets at `acquire` (0 at a search's start, 1 at the lock): the centre of each mark as a fraction of
/// the aperture's radius, and how far it is turned off the quarters, radians.
pub fn bracket(acquire: f64) -> (f64, f64) {
    let a = acquire.clamp(0.0, 1.0);
    (
        BRACKET_FAR + (BRACKET_LOCK - BRACKET_FAR) * a,
        BRACKET_TWIST * (1.0 - a),
    )
}

/// The comet tail's length `t` seconds into a search, fibres.
pub fn tail(t: f64) -> f64 {
    TAIL_START + (TAIL_LOCK - TAIL_START) * acquire(t)
}

/// How hot fibre `fibre` (its place round the core, fibres) is with the head at `head` and a tail `tail` long: 1 under
/// the head, cooling exponentially over the fibres behind it, and warming over the one fibre ahead as the head comes
/// (so a fibre brightens before it is reached, never at once). The fragment computes the same.
pub fn heat(fibre: f64, head: f64, tail: f64) -> f64 {
    let behind = (head - fibre).rem_euclid(FIBRES);
    let ahead = FIBRES - behind;
    let warm = if ahead < 1.0 { 1.0 - ahead } else { 0.0 };
    // The tail fades out over its last third of the ring, so it never wraps into the warming edge.
    let reach = 1.0 - smooth(FIBRES * 0.66, FIBRES - 1.0, behind);
    ((-behind / tail.max(0.5)).exp() * reach).max(warm * warm)
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
#[path = "iris_reticle_tests.rs"]
mod tests;

//! Ours: the turn an orb answers. A host hands the orb two signals ([`TurnState`]: the voice level and whether the
//! model is inside a tool call) and names the state of each leg; [`Flow`] eases everything between: the level rises
//! fast and falls slowly, a tool call launches a spark that lands with a ring of heat, a new leg is wagged in (the tail
//! sweeps across, the other way each time), the first leg blooms from the centre and the last one folds back into it,
//! and the clock itself breathes so no loop is ever quite even.

/// What the turn is doing, as a host knows it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TurnState {
    /// The voice heard or spoken, 0..=1 (the mic while listening, the reply while speaking).
    pub level: f32,
    /// The model is inside a tool call.
    pub tool: bool,
}

/// Seconds a hand-off between two legs takes.
pub const HAND_OFF_SECONDS: f32 = 0.52;
/// Seconds the first leg takes to bloom, and the last to fold away.
pub(crate) const REVEAL_SECONDS: f32 = 0.36;
pub(crate) const LEAVE_SECONDS: f32 = 0.24;
/// The longest a styled orb draws after its last state is taken away (the fold, then the lattice's last light): a
/// host that hides something behind the orb meanwhile brings it back after this.
pub const FOLD_SECONDS: f32 = 0.6;

/// A hand-off in progress: how far (0..1) and which way the tail sweeps (+1 left to right).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Wag {
    pub m: f32,
    pub dir: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct Flow {
    /// Seconds this orb has been drawn for (wrapped, so an orb left running for days keeps its precision).
    pub wall: f64,
    pub level: f32,
    /// The spark's reach: 0 at the core, 1 in orbit.
    pub spark: f32,
    /// The landing, 1 falling to 0: how far its ring has run and cooled.
    pub glow: f32,
    /// How much of the orb is out: 0 nothing, 1 all of it.
    pub reveal: f32,
    pub wag: Option<Wag>,
    next_dir: f32,
}

impl Default for Flow {
    fn default() -> Self {
        Self {
            wall: 0.0,
            level: 0.0,
            spark: 0.0,
            glow: 0.0,
            reveal: 0.0,
            wag: None,
            next_dir: 1.0,
        }
    }
}

/// The wall clock wraps here: a whole number of turns of every phase read from it would be best, but none exists for
/// incommensurate tempi; an hour is long enough that the one hitch is never seen twice in a sitting.
const WALL_WRAP: f64 = 3600.0;

pub(crate) fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

pub(crate) fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

pub(crate) fn ease_in_out(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
    }
}

fn toward(value: &mut f32, target: f32, dt: f32, seconds: f32) {
    *value += (target - *value) * (1.0 - (-dt / seconds).exp());
}

impl Flow {
    /// A new leg is wagged in; the next one sweeps the other way.
    pub(crate) fn begin_wag(&mut self) {
        self.wag = Some(Wag {
            m: 0.0,
            dir: self.next_dir,
        });
        self.next_dir = -self.next_dir;
    }

    /// One step of `dt` seconds toward what the signals say; `shown`: a state is up.
    pub(crate) fn advance(&mut self, dt: f32, signals: TurnState, shown: bool) {
        self.wall = (self.wall + f64::from(dt)) % WALL_WRAP;
        let level = if signals.level.is_finite() {
            signals.level.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let level = if shown { level } else { 0.0 };
        let seconds = if level > self.level { 0.07 } else { 0.24 };
        toward(&mut self.level, level, dt, seconds);
        if self.level < 0.002 && level == 0.0 {
            self.level = 0.0;
        }
        let out = if signals.tool && shown { 1.0 } else { 0.0 };
        let was = self.spark;
        toward(&mut self.spark, out, dt, if out > was { 0.3 } else { 0.2 });
        if out == 0.0 {
            // the landing: as the spark reaches the core a ring of heat leaves it (stage.rs draws it from `glow`)
            if was >= 0.12 && self.spark < 0.12 {
                self.glow = 1.0;
            }
            if self.spark < 0.01 {
                self.spark = 0.0;
            }
        }
        self.glow *= (-dt / 0.38).exp();
        if self.glow < 0.01 {
            self.glow = 0.0;
        }
        self.reveal = if shown {
            (self.reveal + dt / REVEAL_SECONDS).min(1.0)
        } else {
            (self.reveal - dt / LEAVE_SECONDS).max(0.0)
        };
        if let Some(wag) = &mut self.wag {
            wag.m += dt / HAND_OFF_SECONDS;
            if wag.m >= 1.0 {
                self.wag = None;
            }
        }
    }

    /// The animation clock's speed: two slow tempi that never line up, quicker with the voice and inside a tool call,
    /// held back through a hand-off so the new leg settles in before it runs.
    pub(crate) fn tempo(&self) -> f32 {
        let w = self.wall as f32;
        let drift = 0.1 * (w * 0.41).sin() + 0.06 * (w * 0.27 + 1.9).sin();
        let held = self
            .wag
            .map_or(1.0, |wag| 1.0 - 0.4 * (std::f32::consts::PI * wag.m).sin());
        (1.0 + drift + 0.2 * self.spark + 0.16 * self.level) * held
    }

    /// The orb's breath: a scale about its centre.
    pub(crate) fn breath(&self) -> f32 {
        let w = self.wall as f32;
        1.0 + 0.016 * (w * 1.05).sin() + 0.008 * (w * 0.37 + 0.7).sin()
    }

    /// Nothing shown and nothing left to ease.
    pub(crate) fn rest(&mut self) {
        self.level = 0.0;
        self.spark = 0.0;
        self.glow = 0.0;
        self.reveal = 0.0;
        self.wag = None;
    }
}

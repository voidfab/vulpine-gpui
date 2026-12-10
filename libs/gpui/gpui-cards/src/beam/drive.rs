//! The beam's clock: what a host steps once a frame and reads the turn, the hue drift and the fade from. Upstream fades
//! a beam in over 0.6 s and out over 0.5 s on CSS `ease` (`BeamFade`) and turns it for ever; here a beam travels its
//! laps, then slows to a still glow (a long tool run asks for no frame), and under Reduce Motion it is a still glow
//! from the start, fading at once. Plain numbers; nothing here draws.

use super::maths::{css_ease, fract};

/// The beam's motion state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circuit {
    on: bool,
    /// The fade: from, to, seconds run and seconds it takes.
    from: f32,
    target: f32,
    run: f32,
    span: f32,
    /// Laps turned (its fraction is the turn) and laps since it was last switched on.
    phase: f32,
    laps: f32,
    /// 1 while travelling, falling to exactly 0 once the laps are done.
    speed: f32,
    /// Seconds of hue drift.
    hue_clock: f32,
    reduced: bool,
    /// Seconds a lap, and the laps before the beam slows to a still glow (`None`: it travels while on).
    pub lap_seconds: f32,
    pub max_laps: Option<f32>,
    pub fade_in: f32,
    pub fade_out: f32,
}

impl Circuit {
    /// The time constant of the slow stop once the laps are done, seconds.
    pub const STOP: f32 = 0.5;
    /// Under this the slowing beam stands still (exact rest).
    const STILL: f32 = 2e-3;
    /// Where a still beam (Reduce Motion) stands: upstream's snapshot frame, a quarter turn.
    pub const STILL_TURN: f32 = 0.25;

    /// A beam at rest: `lap_seconds` a lap, upstream's fades (0.6 s in, 0.5 s out).
    pub fn new(lap_seconds: f32, reduced: bool) -> Circuit {
        Circuit {
            on: false,
            from: 0.0,
            target: 0.0,
            run: 0.0,
            span: 0.0,
            phase: Circuit::STILL_TURN,
            laps: 0.0,
            speed: 0.0,
            hue_clock: 0.0,
            reduced,
            lap_seconds: lap_seconds.max(0.05),
            max_laps: None,
            fade_in: 0.6,
            fade_out: 0.5,
        }
    }

    /// Travel at most `laps` laps a time it is switched on, then slow to a still glow.
    pub fn with_max_laps(mut self, laps: Option<f32>) -> Circuit {
        self.max_laps = laps;
        self
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    pub fn reduced(&self) -> bool {
        self.reduced
    }

    /// Switched on (it fades in and travels) or off (it fades out where it stands, still turning).
    pub fn set_on(&mut self, on: bool) {
        if on == self.on {
            return;
        }
        let now = self.fade();
        self.on = on;
        self.from = now;
        self.target = if on { 1.0 } else { 0.0 };
        self.run = 0.0;
        self.span = if on { self.fade_in } else { self.fade_out };
        if on {
            self.laps = 0.0;
            self.speed = if self.reduced { 0.0 } else { 1.0 };
        }
        if self.reduced {
            self.span = 0.0;
        }
    }

    /// Travel its laps again from where it stands (on; a host's replay), the fade untouched.
    pub fn restart(&mut self) {
        if self.on {
            self.laps = 0.0;
            self.speed = if self.reduced { 0.0 } else { 1.0 };
        }
    }

    /// Reduce Motion on or off: on, the beam stands still and fades at once.
    pub fn set_reduced(&mut self, reduced: bool) {
        if reduced == self.reduced {
            return;
        }
        self.reduced = reduced;
        if reduced {
            self.speed = 0.0;
            self.span = 0.0;
            self.phase = Circuit::STILL_TURN;
        } else if self.on && self.max_laps.is_none_or(|max| self.laps < max) {
            self.speed = 1.0;
        }
    }

    /// The fade now, eased (0..1).
    pub fn fade(&self) -> f32 {
        if self.span <= 0.0 || self.run >= self.span {
            return self.target;
        }
        self.from + (self.target - self.from) * css_ease(self.run / self.span)
    }

    fn fading(&self) -> bool {
        self.span > 0.0 && self.run < self.span
    }

    /// The window's turn, 0..1.
    pub fn turn(&self) -> f32 {
        fract(self.phase)
    }

    /// Seconds of hue drift (it drifts only while the beam travels).
    pub fn hue_seconds(&self) -> f32 {
        self.hue_clock
    }

    /// Off and faded out: nothing to paint, no frame to ask for.
    pub fn at_rest(&self) -> bool {
        !self.on && self.fade() <= 0.0
    }

    /// On, done travelling and standing still: drawn once, no frame asked.
    pub fn held(&self) -> bool {
        self.on && self.speed <= 0.0 && !self.fading()
    }

    /// Something moves: the fade, or the travel (never under Reduce Motion).
    pub fn needs_frame(&self) -> bool {
        if self.at_rest() {
            return false;
        }
        self.fading() || (!self.reduced && self.speed > 0.0)
    }

    /// One step of `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        let dt = dt.max(0.0);
        if self.fading() {
            self.run = (self.run + dt).min(self.span);
        }
        if self.reduced || self.at_rest() {
            if self.at_rest() {
                self.speed = 0.0;
            }
            return;
        }
        if self.speed > 0.0 {
            let turn = dt / self.lap_seconds * self.speed;
            self.phase = fract(self.phase + turn);
            self.hue_clock += dt * self.speed;
            if self.on {
                self.laps += turn;
            }
            let done = self.on && self.max_laps.is_some_and(|max| self.laps >= max);
            if done || (!self.on && !self.fading()) {
                self.speed *= (-dt / Circuit::STOP).exp();
                if self.speed < Circuit::STILL {
                    self.speed = 0.0;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "drive_tests.rs"]
mod tests;

//! The stepped spring: a value eased toward a target in small fixed substeps, for a host that moves the target every
//! frame and reads the value and its speed as plain fields. Critically damped at `zeta` 1, a wobble below.
//!
//! It is not the closed form ([`crate::Spring`]): semi-implicit Euler in substeps of at most [`SteppedSpring::SUBSTEP`]
//! seconds, the speed held to [`SteppedSpring::SPEED_LIMIT`] either way. Over a grid of ω 1.1 to 26, ζ 0.3 to 1.5 and
//! frames of 4 to 250 ms it stays within 5 % of a move's size of the closed form (the tests), close in feel but a
//! different picture, so a host whose motion is already tuned on the steps keeps them.

/// A spring toward a target, stepped in substeps (critically damped at `zeta` 1, a wobble below).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SteppedSpring {
    pub x: f32,
    pub v: f32,
    pub target: f32,
    omega: f32,
    zeta: f32,
}

impl SteppedSpring {
    /// The longest substep, seconds: a frame is cut into as many equal substeps as it takes to stay at or under it.
    pub const SUBSTEP: f32 = 0.004;
    /// The fastest the value moves, units a second either way (the speed itself may run past it; the move does not).
    pub const SPEED_LIMIT: f32 = 50.0;

    /// At rest on `x`, its undamped angular frequency `omega` (radians a second) and damping ratio `zeta`.
    pub const fn new(x: f32, omega: f32, zeta: f32) -> SteppedSpring {
        SteppedSpring {
            x,
            v: 0.0,
            target: x,
            omega,
            zeta,
        }
    }

    /// The closed-form constants of the same spring (mass 1): stiffness ω², damping 2ζω.
    pub fn config(&self) -> crate::SpringConfig {
        let (omega, zeta) = (f64::from(self.omega), f64::from(self.zeta));
        crate::SpringConfig::new(omega * omega, 2.0 * zeta * omega)
    }

    /// Advance `dt` seconds toward the target.
    pub fn step(&mut self, dt: f32) {
        let steps = (dt / Self::SUBSTEP).ceil().max(1.0) as u32;
        let h = dt / steps as f32;
        for _ in 0..steps {
            let a = self.omega * self.omega * (self.target - self.x)
                - 2.0 * self.zeta * self.omega * self.v;
            self.v += a * h;
            self.x += self.v.clamp(-Self::SPEED_LIMIT, Self::SPEED_LIMIT) * h;
        }
    }

    /// At its target and still: snapped there, true.
    pub fn settle(&mut self) -> bool {
        if (self.x - self.target).abs() < 1e-3 && self.v.abs() < 1e-2 {
            self.snap();
            true
        } else {
            false
        }
    }

    /// On its target, at rest.
    pub fn snap(&mut self) {
        self.x = self.target;
        self.v = 0.0;
    }
}

#[cfg(test)]
#[path = "spring_step_tests.rs"]
mod tests;

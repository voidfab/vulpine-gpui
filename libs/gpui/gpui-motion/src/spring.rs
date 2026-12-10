//! The analytic damped spring: `m x'' + c x' + k x = 0` solved in closed form, so a value at any time is one
//! evaluation (no Euler steps, no substeps, no drift with the frame rate) and a spring started at time `t0` gives the
//! same curve at 60 Hz, 120 Hz or one frame after a long stall.

/// A spring's constants and its rest thresholds. `stiffness` (k), `damping` (c) and `mass` (m) are kept positive
/// (a value at or below zero, or not finite, is raised to [`SpringConfig::MIN`]), so every spring settles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringConfig {
    pub stiffness: f64,
    pub damping: f64,
    pub mass: f64,
    /// At rest means the value will never again be farther than this from its target...
    pub rest_delta: f64,
    /// ...nor faster than this (units per second). See [`Spring::is_settled`].
    pub rest_speed: f64,
}

impl SpringConfig {
    /// The floor for stiffness, damping and mass.
    pub const MIN: f64 = 1e-6;

    /// A spring of `stiffness` and `damping` with mass 1, at rest within a hundredth of a unit (a pixel, say) and
    /// under a tenth of a unit per second.
    pub fn new(stiffness: f64, damping: f64) -> Self {
        Self {
            stiffness: positive(stiffness),
            damping: positive(damping),
            mass: 1.0,
            rest_delta: 0.01,
            rest_speed: 0.1,
        }
    }

    /// A spring by feel, as SwiftUI and the CSS `spring()` proposals give it: `response` is the period of the
    /// undamped oscillation in seconds and `damping_ratio` is ζ (1 is critical, below 1 bounces).
    pub fn from_response(response: f64, damping_ratio: f64) -> Self {
        let omega = std::f64::consts::TAU / positive(response);
        Self::new(omega * omega, 2.0 * positive(damping_ratio) * omega)
    }

    /// The same spring with a different mass.
    pub fn with_mass(mut self, mass: f64) -> Self {
        self.mass = positive(mass);
        self
    }

    /// The same spring with different rest thresholds (both kept at or above zero).
    pub fn with_rest(mut self, delta: f64, speed: f64) -> Self {
        self.rest_delta = delta.max(0.0);
        self.rest_speed = speed.max(0.0);
        self
    }

    /// The undamped angular frequency ω0 = √(k/m).
    pub fn omega(&self) -> f64 {
        (self.stiffness / self.mass).sqrt()
    }

    /// The damping ratio ζ = c / (2√(km)).
    pub fn damping_ratio(&self) -> f64 {
        self.damping / (2.0 * (self.stiffness * self.mass).sqrt())
    }

    /// The default (react-spring's): stiffness 170, damping 26, ζ ≈ 1.0, a slight overshoot-free glide.
    pub const DEFAULT: Self = Self {
        stiffness: 170.0,
        damping: 26.0,
        mass: 1.0,
        rest_delta: 0.01,
        rest_speed: 0.1,
    };
    /// Stiffness 120, damping 14: soft, a small bounce.
    pub const GENTLE: Self = Self {
        stiffness: 120.0,
        damping: 14.0,
        ..Self::DEFAULT
    };
    /// Stiffness 180, damping 12: a visible wobble.
    pub const WOBBLY: Self = Self {
        stiffness: 180.0,
        damping: 12.0,
        ..Self::DEFAULT
    };
    /// Stiffness 210, damping 20: quick and nearly still on arrival.
    pub const STIFF: Self = Self {
        stiffness: 210.0,
        damping: 20.0,
        ..Self::DEFAULT
    };
    /// Stiffness 900, damping 36 (ζ = 0.6): the snappy spring a stick-to-bottom scroll or a status pill uses.
    pub const SNAPPY: Self = Self {
        stiffness: 900.0,
        damping: 36.0,
        ..Self::DEFAULT
    };
}

impl Default for SpringConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

fn positive(value: f64) -> f64 {
    if value.is_finite() && value > SpringConfig::MIN {
        value
    } else {
        SpringConfig::MIN
    }
}

/// Within this distance of ζ = 1 the critical form is used: the under- and over-damped forms divide by a
/// frequency that goes to zero there.
const CRITICAL_BAND: f64 = 1e-6;

/// One spring segment: it left `from` with `velocity` at `start` and heads for `target`. Times are seconds on the
/// caller's clock (any origin); a time before `start` reads as `start`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    config: SpringConfig,
    target: f64,
    /// The displacement from the target at `start`.
    x0: f64,
    /// The velocity at `start`.
    v0: f64,
    start: f64,
}

impl Spring {
    pub fn new(from: f64, target: f64, velocity: f64, config: SpringConfig, start: f64) -> Self {
        let config = SpringConfig {
            stiffness: positive(config.stiffness),
            damping: positive(config.damping),
            mass: positive(config.mass),
            ..config
        };
        Self {
            config,
            target,
            x0: from - target,
            v0: velocity,
            start,
        }
    }

    pub fn config(&self) -> SpringConfig {
        self.config
    }

    pub fn target(&self) -> f64 {
        self.target
    }

    pub fn start(&self) -> f64 {
        self.start
    }

    /// The value at time `t`.
    pub fn position(&self, t: f64) -> f64 {
        self.target + self.state(t).0
    }

    /// The velocity at time `t` (units per second).
    pub fn velocity(&self, t: f64) -> f64 {
        self.state(t).1
    }

    /// At rest at time `t`, for good: the spring's energy `k x² + m v²` (twice it) is small enough that it can
    /// never again carry the value farther than `rest_delta` from the target or faster than `rest_speed`. Damping
    /// only ever takes energy out (dE/dt = -c v²), so once this is true it stays true, and the stepper can snap the
    /// value to its target and stop asking for frames without the spring having anywhere left to go. (A test of
    /// |x| and |v| alone can pass while a stiff spring sweeps slowly through its target, and wake again.)
    pub fn is_settled(&self, t: f64) -> bool {
        let (x, v) = self.state(t);
        let SpringConfig {
            stiffness: k,
            mass: m,
            rest_delta,
            rest_speed,
            ..
        } = self.config;
        k * x * x + m * v * v <= (k * rest_delta * rest_delta).min(m * rest_speed * rest_speed)
    }

    /// Point the spring at a new target at time `t`. The new segment starts where this one is at `t` with the
    /// velocity it has at `t`, so neither the value nor its speed jumps (the hand-off a scroll or a drag needs).
    pub fn retarget(&mut self, target: f64, t: f64) {
        self.retarget_with(target, self.config, t);
    }

    /// [`Spring::retarget`] with new constants: the value and the velocity still carry over.
    pub fn retarget_with(&mut self, target: f64, config: SpringConfig, t: f64) {
        let t = t.max(self.start);
        let (position, velocity) = (self.position(t), self.velocity(t));
        *self = Spring::new(position, target, velocity, config, t);
    }

    /// The displacement from the target and the velocity at time `t`, in closed form.
    fn state(&self, t: f64) -> (f64, f64) {
        let dt = (t - self.start).max(0.0);
        let (x0, v0) = (self.x0, self.v0);
        if dt == 0.0 {
            return (x0, v0);
        }
        let omega = self.config.omega();
        let zeta = self.config.damping_ratio();
        if (zeta - 1.0).abs() < CRITICAL_BAND {
            // x(t) = e^(-ω t) (x0 + (v0 + ω x0) t)
            let b = v0 + omega * x0;
            let decay = (-omega * dt).exp();
            let x = decay * (x0 + b * dt);
            let v = decay * (b - omega * (x0 + b * dt));
            (x, v)
        } else if zeta < 1.0 {
            // x(t) = e^(-ζω t) (x0 cos ωd t + (v0 + ζω x0)/ωd sin ωd t)
            let alpha = zeta * omega;
            let omega_d = omega * (1.0 - zeta * zeta).sqrt();
            let b = (v0 + alpha * x0) / omega_d;
            let decay = (-alpha * dt).exp();
            let (sin, cos) = (omega_d * dt).sin_cos();
            let x = decay * (x0 * cos + b * sin);
            let v = decay * ((b * omega_d - alpha * x0) * cos - (x0 * omega_d + alpha * b) * sin);
            (x, v)
        } else {
            // x(t) = c1 e^(r1 t) + c2 e^(r2 t), r = -ω (ζ ∓ √(ζ²-1)); r1 is the slow root.
            let root = (zeta * zeta - 1.0).sqrt();
            let r1 = -omega * (zeta - root);
            let r2 = -omega * (zeta + root);
            let c2 = (v0 - r1 * x0) / (r2 - r1);
            let c1 = x0 - c2;
            let (e1, e2) = ((r1 * dt).exp(), (r2 * dt).exp());
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// m x'' + c x' + k x = 0 holds at sampled times, by a central difference of the closed-form velocity.
    fn obeys_the_equation(config: SpringConfig, x0: f64, v0: f64) {
        let spring = Spring::new(x0, 0.0, v0, config, 0.0);
        let h = 1e-6;
        for i in 1..40 {
            let t = i as f64 * 0.013;
            let x = spring.position(t);
            let v = spring.velocity(t);
            let a = (spring.velocity(t + h) - spring.velocity(t - h)) / (2.0 * h);
            let residual = config.mass * a + config.damping * v + config.stiffness * x;
            let scale = config.stiffness * x0.abs() + config.damping * v0.abs() + 1.0;
            assert!(
                residual.abs() / scale < 1e-4,
                "{config:?} t={t} residual={residual}"
            );
            let dx = (spring.position(t + h) - spring.position(t - h)) / (2.0 * h);
            assert!(
                (dx - v).abs() / (v.abs() + 1.0) < 1e-4,
                "velocity is dx/dt at t={t}"
            );
        }
    }

    #[test]
    fn closed_forms_solve_the_spring_equation() {
        obeys_the_equation(SpringConfig::new(170.0, 10.0), 100.0, 0.0); // under
        obeys_the_equation(SpringConfig::new(100.0, 20.0), -50.0, 300.0); // critical
        obeys_the_equation(SpringConfig::new(100.0, 60.0), 80.0, -40.0); // over
        obeys_the_equation(SpringConfig::new(300.0, 26.0).with_mass(2.5), 10.0, 5.0);
    }

    #[test]
    fn the_three_forms_agree_at_the_critical_boundary() {
        let k: f64 = 400.0;
        let critical = 2.0 * k.sqrt();
        let at = |c: f64| Spring::new(100.0, 0.0, -30.0, SpringConfig::new(k, c), 0.0);
        let (under, exact, over) = (
            at(critical * (1.0 - 1e-5)),
            at(critical),
            at(critical * (1.0 + 1e-5)),
        );
        for i in 0..50 {
            let t = i as f64 * 0.01;
            assert!((under.position(t) - exact.position(t)).abs() < 1e-2);
            assert!((over.position(t) - exact.position(t)).abs() < 1e-2);
        }
    }

    #[test]
    fn near_the_target_is_not_settled_while_the_spring_still_holds_energy() {
        // A stiff, light spring 0.005 from its target at 0.05 units/s: inside both thresholds, yet the stored
        // energy will push it to over 2 units/s. The energy test does not call that rest.
        let config = SpringConfig::new(10_000.0, 1.0).with_mass(0.05);
        let spring = Spring::new(0.005, 0.0, 0.05, config, 0.0);
        assert!(!spring.is_settled(0.0));
        let fastest = (1..200)
            .map(|i| spring.velocity(i as f64 * 1e-4).abs())
            .fold(0.0, f64::max);
        assert!(fastest > 2.0, "{fastest}");
    }

    #[test]
    fn a_time_before_the_start_reads_as_the_start() {
        let spring = Spring::new(5.0, 10.0, 2.0, SpringConfig::default(), 3.0);
        assert_eq!(spring.position(1.0), 5.0);
        assert_eq!(spring.velocity(1.0), 2.0);
    }

    #[test]
    fn bad_constants_are_raised_to_the_floor() {
        let config = SpringConfig::new(-1.0, f64::NAN);
        assert_eq!(config.stiffness, SpringConfig::MIN);
        assert_eq!(config.damping, SpringConfig::MIN);
        let response = SpringConfig::from_response(0.5, 1.0);
        assert!((response.damping_ratio() - 1.0).abs() < 1e-12);
        assert!((response.omega() - std::f64::consts::TAU / 0.5).abs() < 1e-9);
    }
}

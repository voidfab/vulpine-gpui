//! Property tests over seeded random springs (a SplitMix64 sweep, so the crate keeps no dependency and every failure
//! names its seed and case): any positive stiffness and damping settles and then stays settled; a critically or
//! over-damped spring released from rest never crosses its target; a retarget never jumps.

use vulpine_gpui_motion::{Easing, Spring, SpringConfig, Stepper, Wake};

const CASES: u64 = 2_000;

struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }

    /// Log-uniform in [lo, hi]: as many soft springs as stiff ones.
    fn log_range(&mut self, lo: f64, hi: f64) -> f64 {
        (lo.ln() + (hi.ln() - lo.ln()) * self.unit()).exp()
    }
}

/// The slowest decay rate of the envelope: ζω0 at or under critical, the slow root's ω0(ζ - √(ζ²-1)) over it.
fn decay_rate(config: SpringConfig) -> f64 {
    let (omega, zeta) = (config.omega(), config.damping_ratio());
    if zeta <= 1.0 {
        zeta * omega
    } else {
        omega * (zeta - (zeta * zeta - 1.0).sqrt())
    }
}

fn random_config(rng: &mut SplitMix) -> SpringConfig {
    SpringConfig::new(rng.log_range(1.0, 10_000.0), rng.log_range(0.1, 2_000.0))
        .with_mass(rng.log_range(0.05, 20.0))
}

#[test]
fn any_positive_spring_settles_and_stays_settled() {
    let mut rng = SplitMix(0x5EED_0001);
    for case in 0..CASES {
        let config = random_config(&mut rng);
        let from = rng.range(-2_000.0, 2_000.0);
        let target = rng.range(-2_000.0, 2_000.0);
        let velocity = rng.range(-5_000.0, 5_000.0);
        let spring = Spring::new(from, target, velocity, config, 0.0);

        // A horizon well past the envelope's decay (the slowest root of a heavily over-damped spring can take
        // minutes), sampled on at most 20,000 steps, never coarser than a 120 Hz frame where it matters.
        let horizon = 60.0 / decay_rate(config) + 5.0;
        let dt = (horizon / 20_000.0).max(1.0 / 120.0);
        let mut t = 0.0;
        let mut settled_at = None;
        while t <= horizon {
            if spring.is_settled(t) {
                settled_at = Some(t);
                break;
            }
            t += dt;
        }
        let settled_at = settled_at.unwrap_or_else(|| {
            panic!("case {case}: {config:?} from {from} to {target} at {velocity} never settled by {horizon} s")
        });
        // Settled for good: the envelope only shrinks, so later samples stay inside the thresholds.
        for k in 1..=200 {
            let later = settled_at + k as f64 * dt * 10.0;
            assert!(
                spring.is_settled(later),
                "case {case}: {config:?} woke at {later} s"
            );
        }

        // The same spring under the stepper ends exactly on target and asks for nothing more.
        let mut stepper = Stepper::new(false);
        stepper.set(0u8, from);
        stepper.spring_to(0u8, target, config, 0.0);
        let mut now = 0.0;
        while stepper.step(now) {
            now += dt;
            assert!(now <= horizon + dt, "case {case}: the stepper never let go");
        }
        assert_eq!(stepper.value(&0u8), Some(target), "case {case}");
        assert_eq!(stepper.next_wake(), Wake::Idle, "case {case}");
    }
}

#[test]
fn critically_and_over_damped_springs_from_rest_never_overshoot() {
    let mut rng = SplitMix(0x5EED_0002);
    for case in 0..CASES {
        let stiffness = rng.log_range(1.0, 10_000.0);
        let mass = rng.log_range(0.05, 20.0);
        // ζ from exactly 1 (every fourth case) up to 50.
        let zeta = if case % 4 == 0 {
            1.0
        } else {
            rng.log_range(1.0, 50.0)
        };
        let damping = 2.0 * zeta * (stiffness * mass).sqrt();
        let config = SpringConfig::new(stiffness, damping).with_mass(mass);
        let from = rng.range(-2_000.0, 2_000.0);
        let target = rng.range(-2_000.0, 2_000.0);
        // From rest, or moving away from the target: both stay on their side of it.
        let away = if case % 3 == 0 {
            0.0
        } else {
            (from - target).signum() * rng.range(0.0, 3_000.0)
        };
        let spring = Spring::new(from, target, away, config, 0.0);
        let side = (from - target).signum();
        let horizon = 30.0 / decay_rate(config) + 1.0;
        let dt = horizon / 4_000.0;
        for i in 0..=4_000 {
            let t = i as f64 * dt;
            let past = (spring.position(t) - target) * side;
            assert!(
                past >= -1e-9 * (from - target).abs().max(1.0),
                "case {case}: ζ={zeta} {config:?} from {from} to {target} at {away} crossed by {past} at {t} s",
            );
        }
    }
}

#[test]
fn random_springs_solve_the_spring_equation() {
    // m x'' + c x' + k x = 0 at random times, x'' by a central difference of the closed-form velocity on a step
    // far below the spring's own timescale, and the velocity is dx/dt.
    let mut rng = SplitMix(0x5EED_0005);
    for case in 0..CASES {
        let config = random_config(&mut rng);
        let SpringConfig {
            stiffness: k,
            damping: c,
            mass: m,
            ..
        } = config;
        let spring = Spring::new(
            rng.range(-2_000.0, 2_000.0),
            rng.range(-2_000.0, 2_000.0),
            rng.range(-5_000.0, 5_000.0),
            config,
            0.0,
        );
        let fastest = config.omega().max(c / m);
        let h = 1e-5 / fastest;
        let t = rng.range(0.0, 3.0) / decay_rate(config) + 2.0 * h;
        let x = spring.position(t) - spring.target();
        let v = spring.velocity(t);
        let a = (spring.velocity(t + h) - spring.velocity(t - h)) / (2.0 * h);
        let dx = (spring.position(t + h) - spring.position(t - h)) / (2.0 * h);
        let scale = k * x.abs() + c * v.abs() + m * a.abs() + 1e-300;
        let residual = (m * a + c * v + k * x).abs() / scale;
        assert!(
            residual < 1e-3,
            "case {case}: {config:?} t={t} residual {residual}"
        );
        assert!(
            // The difference of two positions near the target loses a few ulps of the target itself.
            (dx - v).abs()
                <= 1e-3 * (v.abs() + fastest * x.abs())
                    + 8.0 * f64::EPSILON * spring.target().abs() / h,
            "case {case}: {config:?} t={t} v={v} dx/dt={dx}"
        );
    }
}

#[test]
fn retargets_never_jump_and_keep_their_speed() {
    let mut rng = SplitMix(0x5EED_0003);
    for case in 0..CASES {
        let config = random_config(&mut rng);
        let mut spring = Spring::new(
            rng.range(-500.0, 500.0),
            rng.range(-500.0, 500.0),
            0.0,
            config,
            0.0,
        );
        let mut t = 0.0;
        for _ in 0..5 {
            t += rng.range(0.0, 0.5);
            let (x, v) = (spring.position(t), spring.velocity(t));
            spring.retarget_with(rng.range(-500.0, 500.0), random_config(&mut rng), t);
            let scale = x.abs().max(v.abs()).max(1.0);
            assert!(
                (spring.position(t) - x).abs() <= 1e-9 * scale,
                "case {case}: position jumped"
            );
            assert!(
                (spring.velocity(t) - v).abs() <= 1e-9 * scale,
                "case {case}: velocity jumped"
            );
        }
    }
}

#[test]
fn reduce_motion_never_asks_for_a_frame() {
    let mut rng = SplitMix(0x5EED_0004);
    let mut stepper = Stepper::new(true);
    for case in 0..CASES {
        let key = (case % 7) as u8;
        let now = case as f64 * 0.01;
        match case % 3 {
            0 => stepper.spring_to(key, rng.range(-100.0, 100.0), random_config(&mut rng), now),
            1 => stepper.tween_to(
                key,
                rng.range(-100.0, 100.0),
                rng.range(0.0, 2.0),
                Easing::Ease,
                now,
            ),
            _ => stepper.set(key, rng.range(-100.0, 100.0)),
        }
        assert!(!stepper.step(now), "case {case}");
        assert_eq!(stepper.next_wake(), Wake::Idle);
    }
}

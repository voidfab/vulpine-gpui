//! The stepped spring: it moves as the Field's spring did, to the bit, and it stays close to the closed form without
//! being it.

use super::SteppedSpring;
use crate::spring::Spring;

#[derive(Clone, Copy)]
struct Field {
    x: f32,
    v: f32,
    target: f32,
    omega: f32,
    zeta: f32,
}

impl Field {
    fn step(&mut self, dt: f32) {
        let steps = (dt / 0.004).ceil().max(1.0) as u32;
        let h = dt / steps as f32;
        for _ in 0..steps {
            let a = self.omega * self.omega * (self.target - self.x)
                - 2.0 * self.zeta * self.omega * self.v;
            self.v += a * h;
            self.x += self.v.clamp(-50.0, 50.0) * h;
        }
    }
}

/// The Field's own constants span ω 1.1 to 26 and ζ 0.3 to 1; the grid reaches past both.
const OMEGAS: [f32; 6] = [1.1, 2.4, 5.0, 9.0, 17.5, 26.0];
const ZETAS: [f32; 6] = [0.3, 0.45, 0.62, 0.8, 1.0, 1.5];
const DTS: [f32; 6] = [1.0 / 240.0, 1.0 / 120.0, 1.0 / 60.0, 1.0 / 30.0, 0.1, 0.25];

#[test]
fn the_stepped_spring_moves_as_the_fields_spring_did_to_the_bit() {
    for omega in OMEGAS {
        for zeta in ZETAS {
            for dt in DTS {
                let mut lib = SteppedSpring::new(0.25, omega, zeta);
                let mut field = Field {
                    x: 0.25,
                    v: 0.0,
                    target: 0.25,
                    omega,
                    zeta,
                };
                for frame in 0..240u16 {
                    // The target moves as the Field's life moves it: a jump, a drift every frame, a far jump that
                    // meets the speed limit, and back.
                    let target = match frame {
                        0..=59 => 1.0,
                        60..=119 => -3.0 + f32::from(frame) * 0.01,
                        120..=179 => 400.0,
                        _ => 0.5,
                    };
                    lib.target = target;
                    field.target = target;
                    lib.step(dt);
                    field.step(dt);
                    assert_eq!(
                        (lib.x.to_bits(), lib.v.to_bits()),
                        (field.x.to_bits(), field.v.to_bits()),
                        "omega {omega} zeta {zeta} dt {dt} frame {frame}"
                    );
                }
            }
        }
    }
}

/// Why the Field keeps a stepped spring and does not ride the closed form: over the grid the steps stay within 5 %
/// of the move's size of the analytic [`Spring`] of the same ω and ζ, close in feel, but a few percent is a picture
/// that moves (the worst, about 4.3 %, is the stiffest wobbly spring at 30 Hz).
#[test]
fn the_stepped_spring_stays_within_five_percent_of_the_closed_form() {
    let mut worst = 0.0f64;
    for omega in OMEGAS {
        for zeta in ZETAS {
            for dt in DTS {
                let mut stepped = SteppedSpring::new(1.0, omega, zeta);
                stepped.target = 0.0;
                let exact = Spring::new(1.0, 0.0, 0.0, stepped.config(), 0.0);
                let mut t = 0.0f64;
                while t < 4.0 {
                    stepped.step(dt);
                    t += f64::from(dt);
                    worst = worst.max((f64::from(stepped.x) - exact.position(t)).abs());
                }
            }
        }
    }
    assert!(worst < 0.05, "worst {worst}");
    assert!(
        worst > 0.01,
        "the steps are not the closed form: worst {worst}"
    );
}

#[test]
fn a_far_target_is_chased_at_the_speed_limit() {
    let mut spring = SteppedSpring::new(0.0, 26.0, 1.0);
    spring.target = 1000.0;
    for _ in 0..60 {
        let before = spring.x;
        spring.step(1.0 / 60.0);
        assert!(spring.x - before <= SteppedSpring::SPEED_LIMIT / 60.0 + 1e-3);
    }
    assert!(spring.x > 40.0, "{}", spring.x);
}

#[test]
fn critically_damped_never_overshoots_and_below_one_wobbles() {
    for (zeta, overshoots) in [(1.0, false), (0.3, true)] {
        for dt in DTS {
            let mut spring = SteppedSpring::new(0.0, 9.0, zeta);
            spring.target = 1.0;
            let mut peak = 0.0f32;
            for _ in 0..(10.0 / dt) as u32 {
                spring.step(dt);
                peak = peak.max(spring.x);
            }
            assert_eq!(
                peak > 1.0 + 1e-4,
                overshoots,
                "zeta {zeta} dt {dt}: peak {peak}"
            );
        }
    }
}

#[test]
fn settle_snaps_only_a_spring_near_its_target_and_still() {
    let mut spring = SteppedSpring::new(0.0, 9.0, 1.0);
    spring.target = 1.0;
    assert!(!spring.settle(), "far from its target");
    for _ in 0..600 {
        spring.step(1.0 / 60.0);
    }
    assert!(spring.settle());
    assert_eq!((spring.x, spring.v), (1.0, 0.0));
    let mut moving = SteppedSpring::new(1.0, 9.0, 1.0);
    moving.v = 1.0;
    assert!(!moving.settle(), "at its target but moving");
    moving.snap();
    assert_eq!((moving.x, moving.v), (1.0, 0.0));
}

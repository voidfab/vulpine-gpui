//! HADAL. The sea and the creature share a stage measured in picture heights.
//! Increasing depth coordinates run from the horizon toward the viewer.

use std::f32::consts::TAU;

pub const PERIOD: f64 = 24.;
pub const POSTER: f64 = 17.;
pub(crate) const BODY: f32 = 0.31;
pub(crate) const NEAR: f32 = 0.68;

pub(crate) use vulpine_gpui_motion::easing::smoothstep as ramp;

/// Seconds of peak illumination. The sound of each strike arrives later.
pub const STRIKES: [f32; 4] = [3.4, 9.1, 13.6, 19.05];

/// One absolute clock for seeking, the title still and the seamless loop.
#[derive(Clone, Copy)]
pub struct StormTide {
    pub t: f32,
    pub height: f32,
    pub eye: f32,
    pub flash: f32,
    phase: f32,
    pub breaker: f32,
    force: f32,
}

impl StormTide {
    pub fn at(seconds: f64) -> Self {
        let t = seconds.rem_euclid(PERIOD) as f32;
        let flash = |at| ramp(at - 0.18, at, t) * ramp(at + 0.96, at, t);
        Self {
            t,
            height: ramp(4.2, 14.2, t) * ramp(21.7, 20.6, t),
            eye: ramp(15.25, 16.72, t) * ramp(20.5, 19., t),
            flash: flash(STRIKES[0]) * 0.65
                + flash(STRIKES[1])
                + flash(STRIKES[2]) * 0.74
                + flash(STRIKES[3]),
            phase: t * TAU / PERIOD as f32,
            breaker: ramp(18.7, 21., t) * ramp(23.7, 21.7, t),
            // The incoming wall overtakes the last outward ripple.
            force: (ramp(2.25, 4., t) * 0.46 + ramp(5., 9., t) * 0.54) * ramp(20.75, 19.6, t),
        }
    }

    /// Project a moving wave ridge. For the clean plate keep the camera,
    /// rain and all three trains of waves; remove only the displaced water.
    pub fn surface(self, x: f32, z: f32, rise: bool) -> f32 {
        let a = self.phase;
        let swell = (7. * x + 27. * z - 5. * a).sin();
        let chop = (16. * x - 38. * z + 9. * a + swell).sin();
        let spray = (49. * x + 88. * z - 14. * a + 2. * chop).sin();
        let mut y =
            0.566 + 0.56 * z * z - (0.009 + z * 0.066) * (swell + 0.56 * chop + 0.21 * spray);
        if rise && self.force > 0. {
            let d = ((x * 0.78).powi(2) + (z - BODY).powi(2)).sqrt();
            // Draw in a ring of water before anything breaches the surface.
            // Its phase velocity reverses as the creature exhales.
            let flow = self.t - 6.;
            let wake = (d * 32. - 4.1 * flow.hypot(0.7)).sin() * ramp(0.82, 0.12, d);
            // Trough at each arm's waterline, followed by a steep lip.
            let r = (x.abs() - self.arm(z, x.signum())).abs();
            let drag = ramp(0.23, 0., (z - 0.41).abs())
                * (ramp(0.10, 0., r) - ramp(0.09, 0., (r - 0.105).abs()));
            y += self.force * (0.064 * wake + 0.068 * drag);
            if z > NEAR - 0.085 && z < NEAR + 0.085 {
                let reach = self.reach();
                let across = x - reach;
                y += 0.101
                    * self.grip()
                    * ramp(0.085, 0., (z - NEAR).abs())
                    * (ramp(0.182, 0., across.abs()) - ramp(0.11, 0., (across - 0.17).abs()));
            }
        }
        // Tilt and curl the lip independently of the wind. The bottom
        // edge stays submerged even when an ordinary swell reaches it.
        let lip = (1. - 0.055 * (9. * x + 2. * a).sin()) * (1.65 + x * 0.25);
        y + ramp(0.94, 1., z) * 0.13 - self.breaker * ramp(0.12, 0., (z - 0.88).abs()) * lip
    }

    pub fn arm(self, z: f32, side: f32) -> f32 {
        0.42 + 0.075 * (self.t * 1.18 - 8. * z + side).sin()
    }

    pub(crate) fn grip(self) -> f32 {
        ramp(11.4, 15.5, self.t) * ramp(20.7, 18.3, self.t)
    }

    pub(crate) fn reach(self) -> f32 {
        -0.61 + 0.107 * (self.t * 1.07).sin()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hadal_horizon_moves_water_in_front_of_the_silhouette() {
        // Render only the depth pass. An opaque cutout cannot satisfy this.
        let mut lift = 0f32;
        let mut trough = 0f32;
        for frame in 270..540 {
            let sea = StormTide::at(frame as f64 / 30.);
            for i in -80..80 {
                let x = i as f32 / 100.;
                let delta = sea.surface(x, BODY + 0.1, true) - sea.surface(x, BODY + 0.1, false);
                lift = lift.min(delta);
                trough = trough.max(delta);
            }
        }
        assert!(
            lift < -0.05 && trough > 0.04,
            "lift {lift}, trough {trough}"
        );
    }

    #[test]
    fn hadal_horizon_a_hand_pulls_water_past_the_buoy() {
        let sea = StormTide::at(17.);
        let x = sea.reach();
        let draw = |x| sea.surface(x, NEAR, true) - sea.surface(x, NEAR, false);
        assert!(draw(x) > 0.06 && draw(x + 0.17) < -0.055);
    }

    #[test]
    fn hadal_horizon_preserves_the_opening_take_and_wraps() {
        for z in [0., BODY, 0.55, 1.] {
            for x in [-0.81, -0.12, 0., 0.25, 0.64] {
                let start = StormTide::at(0.).surface(x, z, false);
                assert_eq!(StormTide::at(PERIOD).surface(x, z, true), start);
                assert!((StormTide::at(PERIOD - 0.001).surface(x, z, true) - start).abs() < 0.002);
            }
        }
    }

    #[test]
    fn hadal_horizon_occludes_the_reset_with_a_near_breaker() {
        for i in -100..=100 {
            let x = i as f32 * 0.01;
            assert!(StormTide::at(21.4).surface(x, 0.88, true) <= 0.);
        }
        assert_eq!(StormTide::at(POSTER).eye, 1.);
        assert_eq!(StormTide::at(POSTER).flash, 0.);
    }
}

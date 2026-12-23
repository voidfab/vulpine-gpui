//! SiriWave's `src/ios9-curve.ts` (MIT, Copyright (c) 2020 Flavio Maria De Stefano;
//! see LICENSE-siriwave), adapted for a frame clock instead of a canvas.
//! [`Siri9::spawn`] seeds `spawnSingle`'s draws, [`Siri9::step`] advances `draw`'s
//! envelopes and `index.ts`'s lerp, and [`Siri9::y`] gives the positive `yPos`
//! in units of the canvas half-height. Mirror it about the support line.

/// An inline bank: the original `[2, 5)` count is floored. No allocations
/// on the animation thread and no container dependency for the motion crate.
#[derive(Clone, Debug)]
pub struct Siri9 {
    curves: [Curve; 5],
    count: usize,
    seed: u32,
    age: u32,
    carry: f64,
    level: f64,
    previous_peak: f64,
    respawn: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct Curve {
    deadline: f64,
    center: f64,
    speed: f64,
    limit: f64,
    scale: f64,
    slope: f64,
    phase: f64,
    amplitude: f64,
}

fn attenuation(x: f64) -> f64 {
    (4. / (4. + x * x)).powi(4)
}

impl Siri9 {
    /// A repeatable quiet start. A second instance with the same seed
    /// follows the same syllables, independent of the display refresh rate.
    pub fn spawn(seed: u32) -> Self {
        Self {
            seed,
            curves: [Curve::default(); 5],
            count: 0,
            age: 0,
            carry: 0.,
            level: 0.,
            previous_peak: 0.,
            respawn: true,
        }
    }

    fn grow(&mut self) {
        let mut draw = || {
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            f64::from(self.seed) / 4_294_967_296.
        };
        let n = (2. + 3. * draw()).floor();
        self.count = n as usize;
        for (i, c) in self.curves[..self.count].iter_mut().enumerate() {
            *c = Curve {
                deadline: 0.5 + 1.5 * draw(),
                center: 4. * (-1. + 2. * i as f64 / (n - 1.)) + (6. * draw() - 3.),
                speed: 0.5 + 0.5 * draw(),
                limit: 0.3 + 0.7 * draw(),
                scale: 1. / (1. + 2. * draw()),
                slope: 2. * draw() - 1.,
                ..Curve::default()
            };
        }
        self.age = 0;
        self.respawn = false;
    }

    /// Seconds and a unit voice envelope. Do not charge a hidden view's
    /// backlog to the first visible frame. Preserve the original 60 Hz steps.
    pub fn step(&mut self, dt: f64, level: f64) {
        if !dt.is_finite() || dt <= 0. {
            return;
        }
        let target = if level.is_finite() {
            level.clamp(0., 1.)
        } else {
            0.
        };
        if self.asleep() && target == 0. {
            return;
        }
        self.carry += dt.min(0.1) * 60.;
        while self.carry >= 1. - 1e-9 {
            self.carry -= 1.;
            self.level += 0.1 * (target - self.level);
            if target == 0. && self.level < 0.001 {
                self.level = 0.;
                self.carry = 0.;
                self.previous_peak = 0.;
                self.respawn = true;
                return;
            }
            if self.respawn {
                self.grow();
            }
            for curve in &mut self.curves[..self.count] {
                let delta = if f64::from(self.age) / 60. < curve.deadline {
                    0.02
                } else {
                    -0.02
                };
                curve.amplitude = (curve.amplitude + delta).clamp(0., curve.limit);
                curve.phase = (curve.phase + 0.2 * curve.speed) % std::f64::consts::TAU;
            }
            self.age += 1;
            // The same two-pixel death test on a 256 px reference canvas.
            let peak = (-100..=100)
                .map(|x| self.y(f64::from(x) / 4.))
                .fold(0., f64::max);
            self.respawn = (peak < 2. / 128. && peak < self.previous_peak)
                || self.curves[..self.count].iter().all(|c| c.amplitude == 0.);
            self.previous_peak = peak;
        }
    }

    pub fn asleep(&self) -> bool {
        self.level == 0.
    }

    /// The normalized trace at x in -25..25. No residual support line.
    pub fn y(&self, x: f64) -> f64 {
        if self.asleep() || !x.is_finite() {
            return 0.;
        }
        let sum = self
            .partials()
            .map(|[scale, center, slope, phase, amplitude]| {
                let p = x * scale - center;
                amplitude * (p * slope - phase).sin().abs() * attenuation(p)
            })
            .sum::<f64>();
        sum * attenuation(x * 2. / 25.)
    }

    /// For a GPU drawing the same curve: reciprocal width, center, signed
    /// frequency, phase and level-weighted amplitude. Empty at rest.
    pub fn partials(&self) -> impl Iterator<Item = [f64; 5]> + '_ {
        let n = if self.asleep() { 0 } else { self.count };
        let gain = 0.8 * self.level / n.max(1) as f64;
        self.curves[..n]
            .iter()
            .map(move |c| [c.scale, c.center, c.slope, c.phase, c.amplitude * gain])
    }
}

#[cfg(test)]
#[path = "siri9_tests.rs"]
mod tests;

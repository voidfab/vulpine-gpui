//! Inlaid instruments. Endpoints, buckets and samples are measurements, not
//! animation channels. A moving highlight can never change a reading.

use super::*;

#[path = "plot_cloud.rs"]
mod cloud;
pub use cloud::{Cloud, CloudGuide, ReadingSample};

pub const STACK: u32 = 8;
pub const TALLY: usize = 24;
pub const ROW_H: f32 = 56.;

/// Positions on continuous tracks are shares of the adapter's scale, 0..1.
pub enum MeterStrip {
    Hours {
        bins: [u32; 24],
        peak: usize,
        night: [usize; 8],
        ink: Rgba,
    },
    Steps([bool; 4]),
    Tally(u64),
    Split {
        floor: Option<f32>,
        level: Option<f32>,
        focus: bool,
    },
    Pair {
        first: f32,
        second: f32,
        ink: Rgba,
    },
}

impl MeterStrip {
    fn values(&self) -> Vec<f32> {
        match *self {
            Self::Hours { bins, peak, .. } => bins
                .into_iter()
                .map(|n| n as f32)
                .chain([peak as f32])
                .collect(),
            Self::Steps(done) => done.map(|b| u8::from(b) as f32).to_vec(),
            Self::Tally(n) => vec![n.min(TALLY as u64) as f32],
            Self::Split {
                floor,
                level,
                focus,
            } => vec![
                floor.unwrap_or(-1.),
                level.unwrap_or(-1.),
                u8::from(focus) as f32,
            ],
            Self::Pair { first, second, .. } => vec![first, second],
        }
    }

    pub fn draw(
        self,
        id: &str,
        t: Tones,
        now: Option<f64>,
        window: &mut Window,
        app: &mut App,
    ) -> impl IntoElement + Styled + use<> {
        let h = match self {
            Self::Hours { .. } => ROW_H,
            Self::Steps(_) => 38.,
            Self::Tally(_) => 22.,
            _ => 36.,
        };
        let values = self.values();
        let active = !matches!(self, Self::Split { level: None, .. } | Self::Tally(0));
        let m = travel(id, &values, now.filter(|_| active), window, app);
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let mut face = Face::new(b, w, t);
                if face.width < 20. {
                    return;
                }
                match self {
                    Self::Hours {
                        bins,
                        peak,
                        night,
                        ink,
                    } => face.hours(bins, peak, night, ink, m.phase),
                    Self::Steps(done) => face.steps(done, m.phase),
                    Self::Tally(n) => face.tally(n.min(TALLY as u64) as usize, m.phase),
                    Self::Pair { first, second, ink } => face.pair(first, second, ink, &m),
                    Self::Split {
                        floor,
                        level,
                        focus,
                    } => face.split(floor, level, focus, &m),
                }
            },
        )
        .h(px(h))
    }
}

struct Face<'a> {
    o: Point<Pixels>,
    width: f32,
    mid: f32,
    w: &'a mut Window,
    t: Tones,
}

fn pulse(phase: f32, delay: f32) -> f32 {
    let u = ((phase - delay) / (1. - delay)).clamp(0., 1.);
    4. * u * (1. - u)
}

fn stack(n: u32, ink: Rgba, quiet: Rgba) -> impl Iterator<Item = (f32, Rgba)> {
    let count = n.clamp(1, STACK);
    let c = if n == 0 { quiet } else { ink };
    (0..count).map(move |i| (ROW_H / 2. + (i as f32 - (count - 1) as f32 / 2.) * 6., c))
}

// Open the two settings of a near tie vertically, never along the data axis.
fn separation(dx: f32) -> f32 {
    (14. - dx.abs() * 0.5).max(0.) * 0.5
}

impl<'a> Face<'a> {
    fn new(b: Bounds<Pixels>, w: &'a mut Window, t: Tones) -> Self {
        Self {
            o: b.origin,
            width: b.size.width.into(),
            mid: f32::from(b.size.height) * 0.5,
            w,
            t,
        }
    }

    fn rect(&mut self, x: f32, y: f32, width: f32, h: f32, r: f32, c: Rgba) {
        if width > 0. && h > 0. {
            self.w.paint_quad(
                fill(Bounds::new(at(self.o, x, y), size(px(width), px(h))), c)
                    .corner_radii(px(r.min(width * 0.5).min(h * 0.5))),
            );
        }
    }

    fn orb(&mut self, x: f32, y: f32, r: f32, c: Rgba) {
        dot(self.w, at(self.o, x, y), r, c);
    }

    fn halo(&mut self, x: f32, y: f32, r: f32, c: Rgba, gain: f32) {
        for (k, a) in [(2.6, 0.06), (1.8, 0.11), (1.3, 0.2)] {
            self.orb(x, y, r * k, alpha(c, a * gain));
        }
    }

    fn jewel(&mut self, x: f32, y: f32, r: f32, c: Rgba) {
        self.orb(x, y, r, c);
        if r >= 3. {
            self.orb(
                x - r * 0.24,
                y - r * 0.3,
                r * 0.36,
                mix(c, self.t.strong, 0.84),
            );
        }
    }

    // A four-point reflection blooms around the measured position. The lens
    // is drawn last, so even the brightest frame preserves its category.
    fn glint(&mut self, x: f32, y: f32, c: Rgba, gain: f32) {
        if gain <= 0. {
            return;
        }
        let c = alpha(mix(c, self.t.strong, 0.42), gain * 0.75);
        let dx = (5. + gain * 10.).min(x).min(self.width - x);
        let dy = (5. + gain * 13.).min(y).min(2. * self.mid - y);
        self.rect(x - dx, y - 0.6, dx * 2., 1.2, 0.6, c);
        self.rect(x - 0.6, y - dy, 1.2, dy * 2., 0.6, c);
    }

    fn rail(&mut self, pad: f32, divisions: usize) {
        let width = self.width - pad * 2.;
        self.rect(pad, self.mid - 1., width, 2., 1., self.t.line);
        for i in 0..=divisions {
            let x = pad + width * i as f32 / divisions as f32;
            let h = if i % 5 == 0 { 6. } else { 2. };
            self.rect(x - 0.5, self.mid - h, 1., 2. * h, 0., self.t.edge);
        }
    }

    fn hours(&mut self, bins: [u32; 24], peak: usize, night: [usize; 8], ink: Rgba, phase: f32) {
        let col = self.width / 24.;
        for (i, n) in bins.into_iter().enumerate() {
            let x = (i as f32 + 0.5) * col;
            if night.contains(&i) {
                self.rect(x - 0.5 * col, 0., col, ROW_H, 0., alpha(self.t.info, 0.075));
            }
            if i % 6 == 0 {
                self.rect(x - 0.5 * col, 4., 1., ROW_H - 8., 0., self.t.line);
            }
            let gain = pulse(phase, i as f32 * 0.017);
            if i == peak && n > 0 {
                self.rect(
                    x - 8.,
                    0.,
                    16.,
                    ROW_H,
                    8.,
                    alpha(self.t.accent, 0.14 + 0.16 * gain),
                );
                self.rect(x - 0.5, 0., 1., ROW_H, 0., alpha(self.t.accent, 0.52));
                // Catch the whole stack, including tied observations.
                self.glint(x, self.mid, ink, gain);
            }
            for (y, c) in stack(n, ink, self.t.edge) {
                if n == 0 {
                    self.orb(x, y, 1.7, c);
                } else {
                    self.halo(x, y, 3.2 + gain, ink, 0.52 + gain);
                    self.jewel(x, y, 3., c);
                }
            }
            if n > STACK {
                // A small + at the foot of a full column means more were counted.
                self.rect(x - 2.5, 52., 5., 1., 0., ink);
                self.rect(x - 0.5, 50., 1., 5., 0., ink);
            }
        }
    }

    fn steps(&mut self, done: [bool; 4], phase: f32) {
        let t = self.t;
        let col = self.width / 4.;
        let next = done.iter().position(|d| !*d);
        let y = self.mid;
        for i in 1..4 {
            let x = col * (i as f32 - 0.5);
            self.rect(x, y - 2., col, 4., 0., t.edge);
            if done[i - 1] && done[i] {
                self.rect(x, y - 2., col, 4., 0., alpha(t.good, 0.5));
                let front = (phase * 4. - (i - 1) as f32).clamp(0., 1.);
                self.rect(x, y - 1., col * front, 2., 0., t.good);
            }
        }
        for (i, on) in done.into_iter().enumerate() {
            let x = col * (i as f32 + 0.5);
            let gain = pulse(phase, i as f32 * 0.17);
            self.orb(x, y, 11., t.sunken);
            if on {
                self.halo(x, y, 7., t.good, 0.5 + gain);
                self.orb(x, y, 9., t.good);
                beam(
                    self.w,
                    [
                        at(self.o, x - 4., y),
                        at(self.o, x - 1., y + 3.),
                        at(self.o, x + 4., y - 3.),
                    ],
                    2.,
                    t.sunken,
                );
            } else if next == Some(i) {
                self.halo(x, y, 7. + gain, t.warn, 0.7 + gain);
                self.glint(x, y, t.warn, gain);
                self.orb(x, y, 10., t.warn);
                self.orb(x, y, 7.5, t.sunken);
                self.jewel(x, y, 3. + gain * 2., t.warn);
            } else {
                self.orb(x, y, 7., t.edge);
                self.orb(x, y, 5., t.ground);
            }
        }
    }

    fn tally(&mut self, n: usize, phase: f32) {
        for i in 0..n {
            let x = 10. + i as f32 * 12. + (i / 5) as f32 * 4.;
            let gain = pulse(phase, i as f32 * 0.024);
            let c = self.t.accent;
            self.halo(x, self.mid, 4., c, 0.45 + gain);
            self.jewel(x, self.mid, 4. + gain, c);
        }
    }

    fn pair(&mut self, a: f32, b: f32, c: Rgba, m: &MotionSample) {
        let t = self.t;
        self.rail(10., 20);
        let span = self.width - 20.;
        let x = |v: f32| 10. + span * v.clamp(0., 1.);
        let dy = separation(x(a) - x(b));
        let from = at(self.o, x(a), self.mid - dy);
        let to = at(self.o, x(b), self.mid + dy);
        for (width, gain) in [(11., 0.1), (6., 0.32), (3., 1.)] {
            beam(self.w, [from, to], width, alpha(c, gain));
        }
        if m.opening || m.phase >= 1. {
            let u = m.phase * (2. - m.phase);
            beam(
                self.w,
                [from, from + (to - from) * u],
                1.5,
                mix(c, t.strong, 0.55),
            );
        } else {
            for (index, end) in [from, to].into_iter().enumerate() {
                let trail = at(self.o, x(m.levels[index]), self.mid);
                beam(self.w, [trail, end], 5., alpha(c, 0.23 * (1. - m.phase)));
            }
        }
        self.halo(x(b), self.mid + dy, 6., c, 0.65 + pulse(m.phase, 0.17));
        self.glint(x(b), self.mid + dy, c, pulse(m.phase, 0.17));
        dot(self.w, from, 6., t.soft);
        dot(self.w, from, 3.8, t.sunken);
        self.jewel(x(b), self.mid + dy, 5.5, c);
    }

    fn split(&mut self, floor: Option<f32>, level: Option<f32>, focus: bool, m: &MotionSample) {
        self.rail(8., 30);
        let Some(l) = level else { return };
        let t = self.t;
        let span = self.width - 16.;
        let x = |v: f32| 8. + span * v.clamp(0., 1.);
        let y = self.mid;
        let gain = pulse(m.phase, 0.);
        if let Some(f) = floor {
            self.rect(8., y - 8., x(f) - 8., 16., 3., alpha(t.muted, 0.35));
            let mut left = 8.;
            while left < x(f) {
                self.rect(
                    left,
                    y - 7.,
                    (x(f) - left).min(3.),
                    14.,
                    1.,
                    alpha(t.soft, 0.38),
                );
                left += 6.;
            }
            let c = t.accent;
            let lo = x(f).min(x(l));
            let width = (x(l) - x(f)).abs();
            self.rect(lo, y - 7., width, 14., 3., alpha(c, 0.15));
            self.rect(lo, y - 4., width, 8., 2., alpha(c, 0.55));
            let front = if m.opening {
                x(f) + (x(l) - x(f)) * m.phase
            } else {
                x(m.levels[1]).clamp(lo, lo + width)
            };
            self.rect(
                front.min(x(f)),
                y - 1.,
                (front - x(f)).abs(),
                2.,
                1.,
                mix(c, t.strong, 0.5),
            );
            self.rect(x(f) - 1., y - 9., 2., 18., 1., t.soft);
        }
        if focus {
            self.halo(x(l), y, 7., t.accent, 0.85 + gain);
        }
        self.rect(x(l) - 3., y - 13., 6., 26., 3., t.sunken);
        self.rect(x(l) - 1.5, y - 12., 3., 24., 1.5, t.strong);
        if focus {
            spark(
                self.w,
                at(self.o, x(l), y),
                3.5 + gain,
                t.accent,
                t.strong,
                1.,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_hours_sounds_stack_about_its_line() {
        let t = Tones::slate();
        let mut hours = [0; 24];
        hours[7] = 3;
        let dots: Vec<_> = hours
            .into_iter()
            .flat_map(|n| stack(n, t.accent, t.edge))
            .collect();
        assert_eq!(dots.len(), 23 + 3, "one faint dot for each quiet hour");
        let lit: Vec<_> = dots.iter().filter(|(_, c)| *c == t.accent).collect();
        assert_eq!(lit.len(), 3);
        assert!(
            (lit[1].0 - ROW_H / 2.).abs() < 1e-3,
            "the middle dot on the line"
        );
        assert_eq!(
            stack(40, t.accent, t.edge)
                .filter(|(_, c)| *c == t.accent)
                .count(),
            STACK as usize,
            "a busy hour stacks at most {STACK}"
        );
    }

    #[test]
    fn an_unreported_floor_is_not_silence_and_tallies_are_bounded() {
        let split = |floor| {
            MeterStrip::Split {
                floor,
                level: Some(0.7),
                focus: true,
            }
            .values()
        };
        assert_ne!(split(None), split(Some(0.)));
        assert_eq!(MeterStrip::Tally(u64::MAX).values(), [24.]);
        assert_eq!(
            MeterStrip::Steps([false, true, false, true]).values(),
            [0., 1., 0., 1.]
        );
    }

    #[test]
    fn near_ties_never_obscure_either_model() {
        for dx in -40..=40 {
            let x = dx as f32;
            assert!(x.hypot(2. * separation(x)) > 11.5);
        }
    }
}

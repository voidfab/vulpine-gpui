//! Semicircular faces leave the lower center clear for the host's readout.
use super::*;

fn zone(f: f32, t: Tones) -> Rgba {
    if f < 1. / 3. {
        t.bad
    } else if f < 2. / 3. {
        t.warn
    } else {
        t.good
    }
}

fn station(i: usize, n: usize) -> f32 {
    half(if n <= 1 {
        0.5
    } else {
        i as f32 / (n - 1) as f32
    })
}

fn split_at(i: usize) -> f32 {
    (i as f32 / 39. - 0.5) * 2. / 3.
}

impl Face<'_> {
    pub(super) fn needle(&mut self) {
        let t = self.t;
        let r = self.r - 14.;
        let value = self.pose.pins[0].value;
        let end = half(value);
        let pulse = self.pulse();
        self.rail(r, -0.25, 0.25, 16., t.sunken);
        self.rail(r + 8., -0.25, 0.25, 1., t.edge);
        self.rail(r - 8., -0.25, 0.25, 1., t.line);
        // Etched track and the ghost of the unused high-water interval.
        if let Some(&high) = self.pose.pins.get(1) {
            self.rail(r, end, half(high.value), 12., alpha(t.accent, 0.17));
        }
        for i in 0..64 {
            let a = i as f32 / 64.;
            let b = ((i + 1) as f32 / 64.).min(value);
            let ink = mix(
                mix(t.good, t.info, ease(a / 0.38)),
                t.accent,
                ease((a - 0.25) / 0.42),
            );
            self.rail(r, half(a), half(b), 12., ink);
            self.rail(r + 4., half(a), half(b), 1.5, mix(ink, t.strong, 0.55));
        }
        for i in 0..=50 {
            let f = i as f32 / 50.;
            let major = i % 5 == 0;
            self.ray(
                half(f),
                r - if major { 23. } else { 16. },
                r - 11.,
                if major { 1.7 } else { 1. },
                if major { t.soft } else { t.edge },
            );
        }
        if let Some(&high) = self.pose.pins.get(1) {
            self.ray(half(high.value), r - 10., r + 12., 4., t.sunken);
            self.ray(half(high.value), r - 10., r + 12., 2., t.warn);
        }
        // The hand is tapered; its reflection stays inside the glass.
        let trail = (self.pose.trailing - value).clamp(-0.18, 0.18);
        if trail.abs() > 0.001 {
            for i in 1..=18 {
                let u = i as f32 / 18.;
                self.ray(
                    half(value + trail * u),
                    10.,
                    r - 15.,
                    4.,
                    alpha(t.accent, (1. - u).powi(2) * pulse * 0.19),
                );
            }
        }
        self.ray(end, 0., r - 14., 9., alpha(t.accent, 0.1 + pulse * 0.14));
        for i in 0..5 {
            self.ray(
                end,
                0.,
                (r - 12.) * (i + 1) as f32 / 5.,
                6. - i as f32,
                mix(t.accent, t.strong, i as f32 * 0.24),
            );
        }
        self.light(end, r - 12., 3.4, t.accent, 0.75 + 0.25 * pulse);
        dot(self.w, self.c, 9., t.edge);
        dot(self.w, self.c, 7., t.sunken);
        dot(self.w, self.c, 4., t.accent);
        dot(self.w, at(self.c, -1., -1.), 1.8, t.strong);
    }

    pub(super) fn reserve(&mut self) {
        let r = self.r - 12.;
        let t = self.t;
        let value = self.pose.pins[0].value;
        let end = half(value);
        let pulse = self.pulse();
        self.rail(r - 14., -0.25, 0.25, 35., t.sunken);
        // Three concentric banks share one threshold. The continuous outer
        // cursor resolves changes smaller than a single cell.
        for (j, n) in [31, 27, 23].into_iter().enumerate() {
            let radius = r - 14. * j as f32;
            for i in 0..n {
                let x = i as f32 / (n - 1) as f32;
                let a = half(x);
                let p = self.point(a, radius);
                let ink = zone(x, t);
                let lit = x <= value + 0.0001;
                let hot = (1. - (x - value).abs() * 8.).max(0.) * pulse;
                let core = if lit {
                    mix(ink, t.strong, hot * 0.7)
                } else {
                    mix(t.line, ink, 0.15)
                };
                if lit {
                    dot(self.w, p, 7.5, alpha(ink, 0.1 + 0.2 * hot));
                }
                self.ray(a, radius - 4., radius + 4., 6.5, core);
                if lit {
                    self.ray(a, radius + 2., radius + 3.5, 6.5, mix(core, t.strong, 0.55));
                }
            }
        }
        for i in 0..3 {
            let f = i as f32 / 3.;
            self.rail(
                r + 8.,
                half(f) + 0.002,
                half(f + 1. / 3.) - 0.002,
                1.5,
                alpha(zone(f, t), 0.45),
            );
        }
        self.rail(r + 8., -0.25, end, 2., zone(value, t));
        self.ray(end, r - 34., r + 9., 4., alpha(t.sunken, 0.8));
        self.ray(end, r - 34., r + 9., 1.5, t.strong);
        self.light(end, r, 4.5, zone(value, t), 1.);
    }

    pub(super) fn split(&mut self, known: bool) {
        let r = self.r - 10.;
        let t = self.t;
        let n = self.pose.pins[0].value * 40.;
        for i in 0..40 {
            let a = split_at(i);
            let color = if known {
                mix(t.info, t.accent, (n - i as f32).clamp(0., 1.))
            } else {
                t.line
            };
            let k = self.reveal(i as f32 / 39.);
            let ink = mix(t.line, color, k);
            let energy = (1. - (n - i as f32).abs() / 5.).max(0.) * self.pulse();
            if known && energy > 0. {
                self.ray(a, r - 10., r + 8., 10., alpha(color, 0.33 * energy));
            }
            self.ray(a, r - 10., r + 6., 5., t.sunken);
            self.ray(a, r - 8. * k, r + 6., 4.5, mix(ink, t.strong, 0.6 * energy));
            self.ray(
                a,
                r + 4.,
                r + 6.,
                4.5,
                mix(ink, t.strong, if known { 0.48 * k } else { 0. }),
            );
        }
        if known {
            let cursor = (n / 40. - 0.5) * 2. / 3.;
            self.rail(r - 14., -1. / 3., cursor, 2., t.accent);
            self.rail(r - 14., cursor, 1. / 3., 2., t.info);
            self.light(cursor, r - 14., 2.8 + 1.4 * self.pulse(), t.accent, 1.);
        }
    }

    pub(super) fn stations(&mut self) {
        let t = self.t;
        let r = self.r - 10.;
        let n = self.pose.pins.len();
        let size = (90. / n.max(1) as f32).clamp(3.5, 8.);
        self.rail(r, -0.25, 0.25, 5., t.sunken);
        self.rail(r, -0.25, 0.25, 1., t.edge);
        for i in 0..48 {
            let a = station(i, 48);
            self.ray(a, r - 13., r - 9., 1., t.edge);
        }
        for i in 0..n {
            let pin = self.pose.pins[i];
            let a = half(pin.position);
            let gain = self.reveal(pin.position);
            let size = if self.pose.opening {
                size
            } else {
                size * pin.value
            };
            if size < 0.5 {
                continue;
            }
            let p = self.point(a, r);
            if i > 0 {
                self.rail(
                    r,
                    half(self.pose.pins[i - 1].position),
                    a,
                    2.,
                    alpha(pin.ink, 0.65 * gain),
                );
            }
            dot(self.w, p, size + 2., t.sunken);
            dot(self.w, p, size, mix(t.line, pin.ink, gain));
            dot(self.w, p, size * 0.71, t.sunken);
            self.light(a, r, size * 0.47, pin.ink, gain);
        }
        self.light(half(ease(self.pose.phase)), r, 3.6, t.strong, self.pulse());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stations_and_split_keep_their_endpoints() {
        assert_eq!(station(0, 1), 0.);
        assert_eq!(
            [station(0, 3), station(1, 3), station(2, 3)],
            [-0.25, 0., 0.25]
        );
        assert_eq!(split_at(0), -1. / 3.);
        assert_eq!(split_at(39), 1. / 3.);
        for i in 0..40 {
            let a = angle(split_at(i));
            let (x, y) = (116. + a.cos() * 86., 96. + a.sin() * 86.);
            assert!((0.0..232.).contains(&x) && (0.0..150.).contains(&y));
        }
    }

    #[test]
    fn reserve_thresholds() {
        let t = Tones::slate();
        assert_eq!(zone(0., t), t.bad);
        assert_eq!(zone(0.5, t), t.warn);
        assert_eq!(zone(1., t), t.good);
    }
}

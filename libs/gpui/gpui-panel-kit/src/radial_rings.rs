//! Three encodings: discrete index marks, continuous shares and equal sectors.
use super::*;

fn band_gap(part: f32, multiple: bool) -> f32 {
    if multiple {
        0.012_f32.min(part * 0.25)
    } else {
        0.
    }
}

fn sector(i: usize, n: usize) -> (f32, f32) {
    let stride = 1. / n.max(1) as f32;
    ((i as f32 + 0.06) * stride, (i as f32 + 0.94) * stride)
}

impl Face<'_> {
    pub(super) fn ticks(&mut self) {
        let r = self.r - 5.;
        let t = self.t;
        let n = self.pose.pins.len();
        let width = if n > 40 { 3. } else { 4. };
        self.rail(r - 9., 0., 1., 21., t.sunken);
        self.rail(r - 21., 0., 1., 1., t.edge);
        for i in 0..n {
            let pin = self.pose.pins[i];
            let f = pin.position;
            let width = if self.pose.opening {
                width
            } else {
                width * pin.value
            };
            if width < 0.3 {
                continue;
            }
            let gain = self.reveal(f);
            let color = mix(t.line, pin.ink, gain);
            let next = self.pose.pins.get(i + 1).map_or(1., |p| p.position);
            self.rail(r + 3., f, next, 1.5, alpha(color, 0.6));
            self.ray(f, r - 17., r, width + 3., alpha(color, 0.11));
            self.ray(f, r - 17., r - 14. + 14. * gain, width, color);
            self.ray(f, r - 3., r, width, mix(color, t.strong, 0.5 * gain));
        }
        self.light(ease(self.pose.phase), r - 6., 3., t.accent, self.pulse());
    }

    pub(super) fn bands(&mut self) {
        let t = self.t;
        let r = self.r - 10.;
        self.rail(r, 0., 1., 15., t.sunken);
        let mut start = 0.;
        let multiple = self.pose.pins.iter().filter(|p| p.value > 0.).count() > 1;
        for i in 0..self.pose.pins.len() {
            let pin = self.pose.pins[i];
            let gap = band_gap(pin.value, multiple);
            let a = start + gap;
            start += pin.value;
            let b = start - gap;
            if a >= b {
                continue;
            }
            // Optical cross-section: a translucent shoulder outside the
            // enamel, a hard reflection above, a dark return on the inside.
            self.rail(r, a, b, 19., alpha(pin.ink, 0.14));
            self.rail(r, a, b, 12., mix(pin.ink, t.sunken, 0.35));
            self.rail(r + 1., a, b, 9., pin.ink);
            self.rail(r + 4., a, b, 1.5, mix(pin.ink, t.strong, 0.55));
            self.rail(r - 9., a, b, 1., alpha(pin.ink, 0.6));
            let head = a + (b - a) * ease(self.pose.phase);
            self.rail(
                r + 1.,
                (head - 0.065).max(a),
                head,
                6.,
                alpha(t.strong, self.pulse() * 0.45),
            );
            self.light(head, r, 2.8, pin.ink, self.pulse());
        }
    }

    pub(super) fn sectors(&mut self) {
        let t = self.t;
        let n = self.pose.pins.len();
        let r = self.r - 10.;
        for i in 0..n {
            let (a, b) = sector(i, n);
            let ink = self.pose.pins[i].ink;
            let p = self.reveal(a);
            let end = a + (b - a) * p;
            self.rail(r - 14., a, b, 36., t.sunken);
            self.rail(r - 14., a, end, 34., alpha(ink, 0.13));
            self.rail(r + 7., a, end, 2., ink);
            for j in 0..3 {
                let radius = r - j as f32 * 14.;
                let count = ((b - a) * TAU * radius / 12.).floor().max(1.) as usize;
                let pitch = (b - a) / count as f32;
                for k in 0..count {
                    let f = a + (k as f32 + 0.5) * pitch;
                    let q = self.point(f, radius);
                    let gain = ease((end - f) / pitch + 0.5);
                    let size = (pitch * TAU * radius * 0.34).min(4.);
                    let color = mix(t.line, ink, gain);
                    dot(self.w, q, size, color);
                    dot(
                        self.w,
                        at(q, 0., -size * 0.28),
                        size * 0.52,
                        mix(color, t.strong, 0.38 * gain),
                    );
                }
            }
            let head = a + (end - a) * ease(self.pose.phase);
            self.light(head, r, 3.5, ink, p * self.pulse());
        }
    }

    pub(super) fn contact(&mut self) {
        let t = self.t;
        let pin = self.pose.pins[0];
        let r = self.r - 3.;
        dot(self.w, self.c, r + 2., t.sunken);
        self.rail(r, 0., 1., 2., t.line);
        self.rail(r, 0., pin.value, 3., pin.ink);
        self.rail(r + 1., 0., pin.value, 0.8, mix(pin.ink, t.strong, 0.5));
        dot(self.w, self.c, r * 0.67, alpha(pin.ink, 0.2));
        dot(self.w, self.c, r * 0.34, pin.ink);
        self.light(pin.value, r, 1.7, pin.ink, self.pulse());
    }

    pub(super) fn hours(&mut self) {
        let t = self.t;
        let r = self.r - 18.;
        let step = r / 14.5;
        let base = step * 5.;
        dot(self.w, self.c, r, t.sunken);
        for i in [0, 3, 6, 9] {
            self.rail(
                base + step * (i as f32 - 0.5),
                0.,
                1.,
                0.8,
                alpha(t.soft, 0.24),
            );
        }
        for h in 0..24 {
            let f = h as f32 / 24.;
            let pin = self.pose.pins[h];
            let peak = pin.ink == t.accent;
            let from = if peak {
                t.warn
            } else {
                mix(t.info, t.good, 0.66)
            };
            let lo = f - 0.017;
            let hi = f + 0.017;
            self.rail(r - 2., lo, hi, 2., if peak { t.accent } else { t.edge });
            for j in 0..9 {
                let radius = base + j as f32 * step;
                let lit = (pin.value * 9. - j as f32).clamp(0., 1.);
                let tone = mix(from, pin.ink, j as f32 / 8.);
                let ink = mix(t.line, tone, lit);
                self.rail(radius, lo, hi, step * 0.68, ink);
                if lit > 0. {
                    self.rail(
                        radius + step * 0.24,
                        lo,
                        hi,
                        1.,
                        alpha(t.strong, lit * 0.46),
                    );
                }
            }
            let end = base + (pin.value * 9. - 1.) * step;
            if pin.value > 0. {
                self.light(f, end, 2.6, pin.ink, self.pulse());
            }
        }
        // A sweep only during acquisition. A stationary hand would be
        // mistaken for the local time on a histogram of several days.
        let head = ease(self.pose.phase);
        let gain = self.pulse();
        self.ray(head, 0., r - 3., 1.5, alpha(t.strong, gain));
        self.light(head, r - 3., 3., t.accent, gain);
        self.rail(base - 11., 0., 1., 1., t.edge);
        for i in 0..24 {
            self.ray(
                i as f32 / 24.,
                base - 17.,
                base - 12.,
                1.,
                if i % 6 == 0 { t.strong } else { t.muted },
            );
        }
        dot(self.w, self.c, 5., t.edge);
        dot(self.w, self.c, 2.5, t.strong);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_bands_and_many_connections_retain_gaps() {
        assert_eq!(band_gap(1., false), 0.);
        assert_eq!(band_gap(0.002, true), 0.0005);
        for n in [1, 3, 128] {
            let mut end = 0.;
            for i in 0..n {
                let (a, b) = sector(i, n);
                assert!(end < a && a < b && b < 1.);
                assert!(((b - a) * n as f32 - 0.88).abs() < 1e-5);
                end = b;
            }
        }
    }
}

//! A contact, its reflection in the rim and its meter share a single clock.
//! No interpolated numbers: the moving part is the reflection, not the reading.
use super::*;

#[derive(Clone, Copy)]
pub struct ScopeEcho {
    pub(super) score: f32,
    pub(super) ink: Rgba,
    pub(super) age: f32,
}

pub(super) const ARRIVAL: f32 = 0.68;

impl ScopeEcho {
    fn flight(self) -> f32 {
        (self.age / ARRIVAL).clamp(0., 1.)
    }

    /// A linear scale for the same reading, with the same threshold notches.
    /// The caller supplies the name and exact reading beside it.
    pub fn strip(self, thresholds: [f64; 2], t: Tones) -> impl IntoElement + Styled {
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let width = f32::from(b.size.width) - 10.;
                if width < 12. {
                    return;
                }
                let y = f32::from(b.size.height) * 0.5;
                let at_x = |x, dy| at(b.origin, 5. + width * x, y + dy);
                let ink = self.ink;
                let tip = self.score * self.flight();
                for i in 0..48 {
                    let x = (i as f32 + 0.5) / 48.;
                    let major = i % 4 == 0;
                    let h = if major { 3.5 } else { 2.2 };
                    let light = if (0.0..ARRIVAL).contains(&self.age) {
                        (1. - (tip - x).abs() * 9.).max(0.).powi(2)
                    } else {
                        0.
                    };
                    let c = if x < self.score {
                        mix(t.sunken, ink, 0.33 + 0.48 * x)
                    } else {
                        t.line
                    };
                    let dx = (width / 48. * 0.59).clamp(0.5, 3.);
                    w.paint_quad(fill(
                        Bounds::new(
                            at_x(x, -h) - point(px(dx * 0.5), px(0.)),
                            size(px(dx), px(2. * h)),
                        ),
                        mix(c, t.strong, light),
                    ));
                }
                for cut in thresholds {
                    let x = cut.clamp(0., 1.) as f32;
                    beam(w, [at_x(x, -4.5), at_x(x, 4.5)], 1., t.soft);
                }
                if self.score > 0. {
                    beam(w, [at_x(0., 0.), at_x(self.score, 0.)], 1., ink);
                }
                if (0.0..ARRIVAL).contains(&self.age) {
                    spark(w, at_x(tip, 0.), 1.7, ink, t.strong, 1.);
                }
                let head = at_x(self.score, 0.);
                dot(w, head, 3.4, t.sunken);
                dot(w, head, 2.4, ink);
                dot(w, head, 1., t.strong);
                spark(w, head, 2.9, ink, t.strong, landing(self.age));
            },
        )
    }

    pub(super) fn reflect(self, w: &mut Window, dial: &Lens, angle: f32, gap: f32, r: f32) {
        if !(0.0..1.).contains(&self.age) {
            return;
        }
        let ink = self.ink;
        let t = dial.tones;
        let distance = dial.radius + 4. - r;
        let u = self.flight();
        let density = (gap / 0.38).clamp(0., 1.);
        if u < 1. {
            // Taper the wake behind the outbound pulse. The outer tip and
            // the highlight on the score strip reach their stops together.
            let p = |q| polar(dial.center, angle, r + distance * q);
            let length = u.min(0.42);
            for j in 0..8 {
                let a = j as f32 / 8.;
                dot(
                    w,
                    p(u - length * (1. - a)),
                    0.7 + a * density,
                    alpha(ink, a * a * 0.7),
                );
            }
            spark(w, p(u), 1. + 1.35 * density, ink, t.strong, 0.9);
        }
        let glow = landing(self.age);
        if glow > 0. {
            let spread = (0.015 + (self.age - ARRIVAL).max(0.) * 0.94).min(gap * 0.46);
            for (width, color) in [
                (9., alpha(ink, 0.35 * glow)),
                (3., alpha(ink, glow)),
                (1.6, alpha(t.strong, glow)),
            ] {
                beam(
                    w,
                    arc(
                        dial.center,
                        dial.radius + 4.,
                        angle - spread,
                        angle + spread,
                    ),
                    width,
                    color,
                );
            }
        }
    }
}

//! A sector scope, unlike a spider plot: independent samples live on
//! confidence radii. A watched sample gets a second, unbroken outline.

use super::*;
use std::f32::consts::{FRAC_PI_2, TAU};

#[derive(Clone, PartialEq)]
pub struct Return {
    pub key: String,
    pub sector: usize,
    pub confidence: f64,
    pub watched: bool,
}

#[derive(Clone, PartialEq)]
pub struct RadarScope {
    pub sectors: Vec<(String, bool)>,
    pub returns: Vec<Return>,
    pub thresholds: [f64; 2],
}

/// The inner twelve percent is the instrument's hub.
pub fn reach(score: f64) -> f32 {
    (0.12 + 0.88 * (1. - score.clamp(0., 1.))) as f32
}

pub(super) fn polar(c: Point<Pixels>, angle: f32, r: f32) -> Point<Pixels> {
    at(c, r * angle.cos(), r * angle.sin())
}

pub(super) fn arc(c: Point<Pixels>, r: f32, a: f32, z: f32) -> impl Iterator<Item = Point<Pixels>> {
    let n = ((z - a).abs() * 20.).ceil().max(3.) as usize;
    (0..=n).map(move |i| polar(c, a + (z - a) * i as f32 / n as f32, r))
}

#[path = "scope_echo.rs"]
mod echo;
#[path = "scope_lens.rs"]
mod lens;
pub use echo::ScopeEcho;
use lens::Lens;

const TOP: f32 = -FRAC_PI_2;

fn core(score: f64, pitch: f32) -> f32 {
    (3. + 3. * score.clamp(0., 1.) as f32).min((pitch * 0.30).max(0.8))
}

fn landing(age: f32) -> f32 {
    let span = if age < echo::ARRIVAL {
        0.10
    } else {
        1. - echo::ARRIVAL
    };
    (1. - ((age - echo::ARRIVAL) / span).abs()).max(0.).powi(2)
}

struct Contact {
    angle: f32,
    gap: f32,
    radius: f32,
    pitch: f32,
    watched: bool,
    echo: ScopeEcho,
}

impl Contact {
    fn paint(&self, w: &mut Window, lens: &Lens) {
        let t = lens.tones;
        let ScopeEcho { age, ink, score } = self.echo;
        let r = lens.radius * self.radius;
        let p = polar(lens.center, self.angle, r);
        let pitch = lens.radius * self.pitch;
        let size = core(score.into(), pitch);
        let room = (lens.radius + 9. - r).min(pitch * 0.48).max(size);
        let pulse = (1. - age.abs() * 3.).max(0.).powi(2);
        if room > size + 2. {
            for (scale, opacity) in [(3.2, 0.09), (1.85, 0.24)] {
                dot(
                    w,
                    p,
                    room.min(size * scale),
                    alpha(ink, opacity + pulse * 0.18),
                );
            }
            for delay in [0., 0.18] {
                let u = (age - delay) / 0.74;
                if (0.0..1.).contains(&u) {
                    let outer = size + u * (room - size).min(22.);
                    beam(w, arc(p, outer, 0., TAU), 1.3, alpha(ink, (1. - u).powi(2)));
                }
            }
        }
        let hot = (size * (1. + 0.28 * pulse)).min(room);
        dot(w, p, hot + 0.8, t.sunken);
        dot(w, p, hot, ink);
        dot(w, p, hot * (0.46 + 0.32 * pulse), t.strong);
        if self.watched {
            beam(w, arc(p, (size + 5.).min(room), 0., TAU), 1.35, t.strong);
        }
    }
}

impl RadarScope {
    fn contacts(&self, head: f32, palette: &[Rgba; 6]) -> (Vec<Contact>, Vec<Option<ScopeEcho>>) {
        let mut grouped = vec![Vec::new(); self.sectors.len()];
        let mut echoes = vec![None; self.returns.len()];
        for (index, hit) in self.returns.iter().enumerate() {
            if hit.confidence.is_finite()
                && let Some(group) = grouped.get_mut(hit.sector)
            {
                group.push((index, hit));
            }
        }
        let slice = TAU / self.sectors.len().max(1) as f32;
        let mut contacts = Vec::with_capacity(self.returns.len());
        for (i, group) in grouped.into_iter().enumerate() {
            let gap = slice / (group.len() + 1) as f32;
            for (j, (index, hit)) in group.into_iter().enumerate() {
                let angle = TOP + slice * i as f32 + gap * (j + 1) as f32;
                let radius = reach(hit.confidence);
                let echo = ScopeEcho {
                    score: hit.confidence.clamp(0., 1.) as f32,
                    age: (head - angle) / 1.35,
                    ink: palette[i % palette.len()],
                };
                echoes[index] = Some(echo);
                contacts.push(Contact {
                    angle,
                    gap,
                    radius,
                    pitch: radius * gap.sin().abs(),
                    watched: hit.watched,
                    echo,
                });
            }
        }
        // Use actual distances across sector boundaries. Bound work for
        // untrusted feeds; above the limit use conservative angular spacing.
        if contacts.len() <= 256 {
            let points: Vec<_> = contacts
                .iter()
                .map(|c| {
                    let (s, x) = c.angle.sin_cos();
                    (c.radius * x, c.radius * s)
                })
                .collect();
            for (i, c) in contacts.iter_mut().enumerate() {
                let (x, y) = points[i];
                let mut nearest = 4.0_f32;
                for (j, &(a, b)) in points.iter().enumerate() {
                    if i != j {
                        nearest = nearest.min((x - a).powi(2) + (y - b).powi(2));
                    }
                }
                c.pitch = nearest.sqrt();
            }
        }
        (contacts, echoes)
    }

    /// One clockwise acquisition per new set of readings.
    pub fn draw(
        self,
        id: &'static str,
        palette: [Rgba; 6],
        t: Tones,
        now: Option<f64>,
        window: &mut Window,
        app: &mut App,
    ) -> impl IntoElement + Styled + use<> {
        self.with_echoes(id, palette, t, now, window, app).0
    }

    /// Echoes stay in input order even when the legend ranks readings
    /// differently. Invalid sectors and nonfinite readings have no echo.
    pub fn with_echoes(
        self,
        id: &'static str,
        palette: [Rgba; 6],
        t: Tones,
        now: Option<f64>,
        window: &mut Window,
        app: &mut App,
    ) -> (impl IntoElement + Styled + use<>, Vec<Option<ScopeEcho>>) {
        let mut key = self.clone();
        key.returns
            .retain(|hit| hit.confidence.is_finite() && hit.sector < self.sectors.len());
        let time = phase(id, key, now, window, app);
        let head = TOP + time * TAU * 1.24;
        let (contacts, echoes) = self.contacts(head, &palette);
        let dial = canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let center = b.origin + point(b.size.width * 0.5, b.size.height * 0.5);
                let radius = f32::from(b.size.width.min(b.size.height)) * 0.5 - 10.;
                if radius < 12. {
                    return;
                }
                let lens = Lens {
                    center,
                    radius,
                    tones: t,
                };
                lens.glass(w, &self, &palette);
                if time < 1. {
                    lens.sweep(w, head, &palette, self.sectors.len().max(1));
                }
                for hit in &contacts {
                    let r = radius * hit.radius;
                    if radius * hit.gap > 24. && r < radius - 8. {
                        beam(
                            w,
                            [
                                polar(center, hit.angle, r),
                                polar(center, hit.angle, radius - 7.),
                            ],
                            0.9,
                            alpha(hit.echo.ink, 0.48),
                        );
                    }
                    hit.echo.reflect(w, &lens, hit.angle, hit.gap, r);
                }
                for hit in &contacts {
                    hit.paint(w, &lens);
                }
                dot(w, center, 4., t.sunken);
                dot(w, center, 2., t.strong);
            },
        );
        (dial, echoes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_marks_leave_a_dark_seam() {
        for pitch in [3., 6., 12., 24.] {
            assert!(core(1., pitch) * 2. < pitch, "pitch {pitch}");
        }
    }

    #[test]
    fn bezel_lights_at_arrival_not_at_launch() {
        assert_eq!(landing(0.), 0.);
        assert!(landing(0.7) > 0.8);
        assert_eq!(landing(1.), 0.);
    }

    #[test]
    fn echoes_follow_input_identity_not_sector_order() {
        let hit = |sector, confidence| Return {
            key: "same".into(),
            sector,
            confidence,
            watched: false,
        };
        let scope = RadarScope {
            sectors: vec![("a".into(), true), ("b".into(), true)],
            returns: vec![hit(1, 0.91), hit(0, 0.2), hit(2, 0.7), hit(0, f64::NAN)],
            thresholds: [0.7, 0.4],
        };
        let colors = [gpui::rgb(0xffcc33); 6];
        let (marks, echoes) = scope.contacts(TOP + TAU * 0.25, &colors);
        assert_eq!(marks.len(), 2);
        assert_eq!(echoes[0].unwrap().score, 0.91);
        assert!(echoes[0].unwrap().age < 0.);
        assert_eq!(echoes[1].unwrap().age, 0.);
        assert!(echoes[2..].iter().all(Option::is_none));
        let (_, parked) = scope.contacts(TOP + TAU * 1.24, &colors);
        assert!(parked.iter().flatten().all(|e| e.age >= 1.));
    }
}

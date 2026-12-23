//! Data-driven instruments. Angles turn clockwise from twelve. Inputs carry
//! fractions and legend inks, never a host's model or refresh timestamp.
use super::polar::{arc, polar};
use super::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

#[path = "radial_gauges.rs"]
mod gauges;
#[path = "radial_rings.rs"]
mod rings;

/// One square lamp per contact. The test light crosses the bank once
/// per change; the lamp colors always reflect the current totals.
pub fn signal_cells(
    id: &'static str,
    ready: usize,
    total: usize,
    t: Tones,
    now: Option<f64>,
    window: &mut Window,
    app: &mut App,
) -> impl IntoElement + use<> {
    use gpui::{div, ParentElement};
    let phase = phase(id, (ready, total), now, window, app);
    let side = if total <= 16 { 23. } else { 12. };
    div()
        .flex()
        .flex_wrap()
        .gap(px(4.))
        .children((0..total).map(move |i| {
            let ink = if i < ready { t.good } else { t.bad };
            let offset = (i as f32 + 0.5) / total as f32;
            let hit = (1. - (phase - (0.16 + offset * 0.68)).abs() / 0.16).max(0.);
            canvas(
                |_, _, _| (),
                move |b, (), w, _| {
                    let c = at(b.origin, side * 0.5, side * 0.5);
                    w.paint_quad(fill(b, mix(t.edge, ink, 0.24 + hit * 0.76)).corner_radii(px(4.)));
                    let inset = |d| {
                        Bounds::new(
                            at(b.origin, d, d),
                            size(px(side - 2. * d), px(side - 2. * d)),
                        )
                    };
                    w.paint_quad(fill(inset(1.), t.sunken).corner_radii(px(3.)));
                    let d = side * 0.18;
                    w.paint_quad(
                        fill(inset(d), mix(ink, t.strong, hit * 0.7)).corner_radii(px(2.)),
                    );
                    beam(
                        w,
                        [
                            at(b.origin, d + 1., d + 1.),
                            at(b.origin, side - d - 1., d + 1.),
                        ],
                        1.,
                        alpha(t.strong, 0.75),
                    );
                    spark(w, c, side * 0.23, ink, t.strong, hit);
                },
            )
            .flex_none()
            .size(px(side))
        }))
}

/// Full-scale readings are 1. Keep zero-size bands in a fixed category
/// order so boundaries travel between readings instead of trading colors.
pub enum Radial {
    Needle {
        value: f32,
        peak: Option<f32>,
    },
    Reserve(f32),
    Split(Option<f32>),
    Ticks(Vec<Rgba>),
    Stations(Vec<Rgba>),
    Bands(Vec<(f32, Rgba)>),
    Contact(bool),
    Sectors(Vec<Rgba>),
    Hours {
        bins: [u64; 24],
        start: usize,
        span: usize,
    },
}

#[derive(Clone, Copy, PartialEq)]
struct Pin {
    value: f32,
    ink: Rgba,
    position: f32,
}

impl Pin {
    fn new(value: f32, ink: Rgba) -> Self {
        Self {
            value: if value.is_finite() {
                value.clamp(0., 1.)
            } else {
                0.
            },
            ink,
            position: 0.,
        }
    }

    fn toward(self, end: Self, t: f32) -> Self {
        if t >= 1. {
            return end;
        }
        Self {
            value: self.value + (end.value - self.value) * t,
            ink: mix(self.ink, end.ink, t),
            position: self.position + (end.position - self.position) * t,
        }
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Default)]
struct Movement {
    from: Vec<Pin>,
    goal: Vec<Pin>,
    start: Option<f64>,
    opening: bool,
}

struct Pose {
    pins: Vec<Pin>,
    // The first hand, 140 ms ago on this stroke. No independent trail timer.
    trailing: f32,
    phase: f32,
    opening: bool,
}

impl Movement {
    fn sample(&self, now: Option<f64>) -> Pose {
        let phase = self.start.zip(now).map_or(1., |(start, time)| {
            let d = time - start;
            if (0.0..1.04).contains(&d) {
                (d / 1.04) as f32
            } else {
                1.
            }
        });
        let pins = self
            .from
            .iter()
            .zip(&self.goal)
            .map(|(&a, &b)| a.toward(b, ease(phase / 0.84)))
            .collect();
        Pose {
            pins,
            trailing: self
                .from
                .first()
                .zip(self.goal.first())
                .map_or(0., |(&from, &to)| {
                    from.toward(to, ease((phase - 0.135) / 0.84)).value
                }),
            phase,
            opening: self.opening,
        }
    }

    fn tick(&mut self, goal: Vec<Pin>, now: Option<f64>) -> Pose {
        if self.goal != goal {
            self.opening = self.goal.is_empty();
            let mut from = self.sample(now).pins;
            from.truncate(goal.len());
            for p in &goal[from.len()..] {
                // On a count change make room along the old track. New
                // contacts enter at its far end as the old ones spread.
                from.push(Pin {
                    position: if self.opening { p.position } else { 1. },
                    ..Pin::new(0., p.ink)
                });
            }
            self.from = from;
            self.goal = goal;
            self.start = now;
        }
        let pose = self.sample(now);
        if pose.phase >= 1. {
            self.start = None;
        }
        pose
    }
}

impl Radial {
    fn pins(&self, t: Tones) -> Vec<Pin> {
        match self {
            Self::Needle { value, peak } => {
                let mut pins = vec![Pin::new(*value, t.accent)];
                if let Some(high) = peak {
                    pins.push(Pin::new(*high, t.warn));
                }
                pins
            }
            Self::Reserve(f) => vec![Pin::new(*f, t.accent)],
            Self::Split(f) => vec![Pin::new(
                f.unwrap_or_default(),
                if f.is_some() { t.accent } else { t.line },
            )],
            Self::Ticks(inks) | Self::Stations(inks) | Self::Sectors(inks) => inks
                .iter()
                .enumerate()
                .map(|(i, &ink)| Pin {
                    position: match self {
                        Self::Stations(_) if inks.len() == 1 => 0.5,
                        Self::Stations(_) => i as f32 / (inks.len() - 1) as f32,
                        _ => i as f32 / inks.len() as f32,
                    },
                    ..Pin::new(1., ink)
                })
                .collect(),
            Self::Bands(parts) => parts.iter().map(|&(f, c)| Pin::new(f, c)).collect(),
            Self::Contact(ok) => vec![if *ok {
                Pin::new(1., t.good)
            } else {
                Pin::new(0.66, t.bad)
            }],
            Self::Hours { bins, start, span } => {
                let max = bins.iter().copied().max().unwrap_or_default().max(1) as f32;
                bins.iter()
                    .enumerate()
                    .map(|(h, &n)| {
                        let busy = (h + 24 - start % 24) % 24 < *span;
                        let level = if n == 0 {
                            0.
                        } else {
                            (n as f32 / max * 9.).round().max(1.) / 9.
                        };
                        Pin::new(level, if busy { t.accent } else { t.info })
                    })
                    .collect()
            }
        }
    }

    /// Fill a positioned parent. Use a stable id per reading, not the row
    /// number. A missing clock parks the mechanism at its final reading.
    pub fn draw(
        self,
        id: &str,
        t: Tones,
        now: Option<f64>,
        window: &mut Window,
        app: &mut App,
    ) -> impl IntoElement + Styled + use<> {
        let key = ElementId::Name(format!("{id}-radial").into());
        let held =
            window.use_keyed_state(
                key,
                app,
                |_, _| std::cell::RefCell::new(Movement::default()),
            );
        let pose = held.read(app).borrow_mut().tick(self.pins(t), now);
        if pose.phase < 1. {
            window.request_animation_frame();
        }
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let width = f32::from(b.size.width);
                let height = f32::from(b.size.height);
                if width.min(height) < 12. {
                    return;
                }
                let mut face = Face {
                    w,
                    t,
                    pose,
                    c: at(b.origin, width * 0.5, height * 0.5),
                    r: width.min(height) * 0.5,
                };
                match self {
                    Self::Needle { .. } | Self::Reserve(_) | Self::Stations(_) => {
                        face.c = at(b.origin, width * 0.5, height - 10.);
                        face.r = (width * 0.5).min(height - 10.);
                        match self {
                            Self::Needle { .. } => face.needle(),
                            Self::Reserve(_) => face.reserve(),
                            _ => face.stations(),
                        }
                    }
                    Self::Split(share) => {
                        face.c = at(b.origin, width * 0.5, height * 0.64);
                        face.r = (width * 0.5).min(height * 0.64);
                        face.split(share.is_some());
                    }
                    Self::Ticks(_) => face.ticks(),
                    Self::Bands(_) => face.bands(),
                    Self::Contact(_) => face.contact(),
                    Self::Sectors(_) => face.sectors(),
                    Self::Hours { .. } => face.hours(),
                }
            },
        )
    }
}

struct Face<'a> {
    w: &'a mut Window,
    t: Tones,
    pose: Pose,
    c: Point<Pixels>,
    r: f32,
}

fn angle(turn: f32) -> f32 {
    TAU * turn - FRAC_PI_2
}

fn half(f: f32) -> f32 {
    -0.25 + f * 0.5
}

impl Face<'_> {
    fn point(&self, f: f32, r: f32) -> Point<Pixels> {
        polar(self.c, angle(f), r)
    }

    fn rail(&mut self, r: f32, a: f32, b: f32, width: f32, ink: Rgba) {
        if b - a > 0.00001 && r > 0. && width > 0. && ink.a > 0. {
            beam(self.w, arc(self.c, r, angle(a), angle(b)), width, ink);
        }
    }

    fn ray(&mut self, f: f32, a: f32, b: f32, width: f32, ink: Rgba) {
        let ends = [self.point(f, a), self.point(f, b)];
        beam(self.w, ends, width, ink);
    }

    fn light(&mut self, f: f32, r: f32, size: f32, color: Rgba, gain: f32) {
        let p = self.point(f, r);
        spark(self.w, p, size, color, self.t.strong, gain);
    }

    fn pulse(&self) -> f32 {
        (self.pose.phase * PI).sin().max(0.)
    }

    fn reveal(&self, position: f32) -> f32 {
        if self.pose.opening {
            ease((self.pose.phase - 0.61 * position) / 0.32)
        } else {
            1.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_station_enters_from_the_end_without_teleporting_its_neighbors() {
        let t = Tones::slate();
        let mut movement = Movement::default();
        let stations = |n| Radial::Stations(vec![t.good; n]).pins(t);
        movement.tick(stations(3), None);
        let start = movement.tick(stations(4), Some(1.));
        assert_eq!(start.pins[1].position, 0.5);
        assert_eq!(start.pins[3].value, 0.);
        let in_flight = movement.tick(stations(4), Some(1.4));
        let reverse = movement.tick(stations(3), Some(1.4));
        assert_eq!(in_flight.pins[1].position, reverse.pins[1].position);
        assert!((1. / 3. ..0.5).contains(&reverse.pins[1].position));
    }

    #[test]
    fn reversal_starts_at_the_displayed_value() {
        let t = Tones::slate();
        let mut m = Movement::default();
        let mut read = |value, now| m.tick(vec![Pin::new(value, t.accent)], now).pins[0].value;
        assert_eq!(read(1., Some(0.)), 0.);
        let shown = read(1., Some(0.45));
        assert!(shown > 0. && shown < 1.);
        assert_eq!(read(0., Some(0.45)), shown);
        assert!(read(0., Some(0.6)) < shown);
        assert_eq!(read(0.4, None), 0.4);
        assert_eq!(read(0.4, Some(0.7)), 0.4);
        assert_eq!(read(0.8, Some(1.)), 0.4);
        assert_eq!(read(0.8, Some(2.1)), 0.8);
        assert!(m.start.is_none());
    }

    #[test]
    fn coherent_shares_and_no_idle_requests() {
        let t = Tones::slate();
        let mut m = Movement::default();
        let parts = |f| Radial::Bands(vec![(f, t.good), (1. - f, t.bad)]).pins(t);
        m.tick(parts(0.2), None);
        m.tick(parts(0.9), Some(10.));
        for i in 1..45 {
            let pose = m.tick(parts(0.9), Some(10. + i as f64 / 30.));
            assert!((pose.pins[0].value + pose.pins[1].value - 1.).abs() < 1e-5);
            if i >= 32 {
                assert_eq!(pose.phase, 1.);
            }
        }
        assert!(m.start.is_none());
        let stopped = m.tick(parts(0.1), None);
        assert_eq!(stopped.phase, 1.);
        assert_eq!(stopped.pins[0].value, 0.1);
    }

    #[test]
    fn clockwise_from_midnight_and_over_the_top() {
        let close = |f, x: f32, y: f32| {
            let (s, c) = angle(f).sin_cos();
            assert!((c - x).abs() < 1e-5 && (s - y).abs() < 1e-5);
        };
        close(0., 0., -1.);
        close(0.25, 1., 0.);
        close(half(0.), -1., 0.);
        close(half(0.5), 0., -1.);
        close(half(1.), 1., 0.);
    }

    #[test]
    fn hour_levels_and_wrapped_peak() {
        let t = Tones::slate();
        let mut bins = [0; 24];
        bins[23] = 100;
        bins[0] = 50;
        bins[3] = 1;
        let pins = Radial::Hours {
            bins,
            start: 23,
            span: 3,
        }
        .pins(t);
        assert_eq!(pins.len(), 24);
        assert_eq!(pins[23].value, 1.);
        assert_eq!(pins[0].value, 5. / 9.);
        assert_eq!(pins[3].value, 1. / 9.);
        assert_eq!(pins[4].value, 0.);
        for h in [23, 0, 1] {
            assert_eq!(pins[h].ink, t.accent);
        }
        assert_eq!(pins[3].ink, t.info);
    }

    #[test]
    fn missing_share_is_not_zero_and_extremes_are_bounded() {
        let t = Tones::slate();
        assert_ne!(
            Radial::Split(None).pins(t)[0].ink,
            Radial::Split(Some(0.)).pins(t)[0].ink
        );
        for value in [f32::NAN, f32::INFINITY, -1., 2.] {
            let v = Radial::Reserve(value).pins(t)[0].value;
            assert!((0.0..=1.).contains(&v));
        }
        assert_eq!(Radial::Contact(false).pins(t)[0].value, 0.66);
        assert_eq!(Radial::Contact(true).pins(t)[0].value, 1.);
    }
}

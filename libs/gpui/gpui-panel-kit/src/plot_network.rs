//! A three-column network. One set of port coordinates drives the labels,
//! the strands, and the packet paths, even for a many-to-one fan-in.

use super::*;
use crate::{named, Input};
use gpui::{div, linear_color_stop, linear_gradient, ParentElement, Role};

#[derive(Clone, PartialEq)]
pub struct Branch {
    pub key: String,
    pub label: String,
    pub detail: String,
    pub weight: u64,
    pub failed: bool,
    /// (destination index, failed)
    pub outputs: Vec<(usize, bool)>,
}

#[derive(Clone, PartialEq)]
pub struct Network {
    pub source: String,
    pub total: u64,
    pub busiest: usize,
    pub destinations: Vec<String>,
    pub branches: Vec<Branch>,
}

pub struct WeightedLink {
    pub ink: Rgba,
    pub width: f32,
    branch: usize,
    outgoing: bool,
    cable: Cable,
}

const N: usize = 40;
type XY = [f32; 2];
pub(super) struct Cable {
    points: [XY; N + 1],
    distance: [f32; N + 1],
}

impl Cable {
    pub(super) fn new(start: XY, end: XY) -> Self {
        let points: [XY; N + 1] = std::array::from_fn(|i| {
            let t = i as f32 / N as f32;
            let u = t * t * (3. - 2. * t);
            [
                start[0] + (end[0] - start[0]) * (1.5 * t - 0.5 * u),
                start[1] + (end[1] - start[1]) * u,
            ]
        });
        let mut distance = [0.; N + 1];
        for i in 1..=N {
            let [x, y] = points[i - 1];
            distance[i] = distance[i - 1] + (points[i][0] - x).hypot(points[i][1] - y);
        }
        Self { points, distance }
    }

    pub(super) fn length(&self) -> f32 {
        self.distance[N]
    }

    pub(super) fn at(&self, t: f32) -> XY {
        let d = t.clamp(0., 1.) * self.length();
        let j = self.distance.partition_point(|&s| s < d).clamp(1, N);
        let f = (d - self.distance[j - 1]) / (self.distance[j] - self.distance[j - 1]).max(0.001);
        let a = self.points[j - 1];
        std::array::from_fn(|i| a[i] + (self.points[j][i] - a[i]) * f)
    }
}

const COLUMNS: [(f32, f32); 3] = [(0., 84.), (170., 170.), (426., 174.)];
fn seat(index: usize, n: usize, h: f32) -> f32 {
    h * (index as f32 + 0.5) / n.max(1) as f32
}

// Distance along one half of the rounded package, port to port. Two
// simultaneous fronts clear the label and reunite at its outgoing cable.
fn perimeter(u: f32) -> XY {
    let width = COLUMNS[1].1;
    let radius = 9.;
    let bend = std::f32::consts::FRAC_PI_2 * radius;
    let half = width * 0.5 - radius + bend + 7.;
    let d = 2. * half * u.min(1. - u);
    let [x, y] = if d < 7. {
        [0., 16. - d]
    } else if d < 7. + bend {
        let a = (d - 7.) / radius;
        [radius * (1. - a.cos()), radius * (1. - a.sin())]
    } else {
        [radius + (d - 7. - bend), 0.]
    };
    [if u > 0.5 { width - x } else { x }, y]
}

fn transit(u: f32, c: Rgba, light: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, (), w, _| {
            for bottom in [false, true] {
                let sample = |t| {
                    let [x, y] = perimeter(t);
                    at(b.origin, x, if bottom { 32. - y } else { y })
                };
                for j in 0..24 {
                    let q = u - j as f32 * 0.009;
                    if (0.0..=1.).contains(&q) {
                        dot(w, sample(q), 1.45, alpha(c, 1. - j as f32 / 24.));
                    }
                }
                if u <= 1. {
                    spark(w, sample(u), 2.5, c, light, 1.);
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

#[test]
fn perimeter_joins_both_ports_and_never_reverses() {
    assert_eq!(perimeter(0.), [0., 16.]);
    assert_eq!(perimeter(1.), [COLUMNS[1].1, 16.]);
    let mut prev = perimeter(0.);
    for i in 1..=100 {
        let p = perimeter(i as f32 / 100.);
        assert!(p[0] >= prev[0] && (p[0] - prev[0]).hypot(p[1] - prev[1]) < 2.1);
        prev = p;
    }
}

impl Network {
    fn height(&self) -> f32 {
        self.branches.len().max(self.destinations.len()).max(1) as f32 * 46.
    }

    pub fn links(&self, t: &Tones) -> Vec<WeightedLink> {
        let h = self.height();
        let mut result = Vec::new();
        let [(x0, w0), (x1, w1), (x2, _)] = COLUMNS;
        for (i, b) in self.branches.iter().enumerate() {
            let y = seat(i, self.branches.len(), h);
            let color = if i == self.busiest { t.accent } else { t.info };
            let share = (b.weight as f32 / self.total.max(1) as f32).min(1.);
            result.push(WeightedLink {
                ink: if b.failed { t.bad } else { color },
                width: 1.5 + 5. * share,
                branch: i,
                outgoing: false,
                cable: Cable::new([x0 + w0, h * 0.5], [x1, y]),
            });
            for &(j, failed) in &b.outputs {
                if j >= self.destinations.len() {
                    continue;
                }
                let dest = seat(j, self.destinations.len(), h);
                result.push(WeightedLink {
                    ink: if failed {
                        t.bad
                    } else {
                        mix(color, t.good, 0.56)
                    },
                    width: 1.65,
                    branch: i,
                    outgoing: true,
                    cable: Cable::new([x1 + w1, y], [x2, dest]),
                });
            }
        }
        result
    }

    /// The host owns the words; each branch flashes only when it changes.
    pub fn draw(
        self,
        id: &'static str,
        name: &'static str,
        input: &Input<'_>,
        stale: bool,
        window: &mut Window,
        app: &mut App,
    ) -> impl IntoElement + use<> {
        let held = window.use_keyed_state(
            ElementId::Name(format!("{id}-network").into()),
            app,
            |_, _| std::cell::RefCell::new(Vec::<(String, Run<Branch>)>::new()),
        );
        let mut runs = held.read(app).borrow_mut();
        runs.retain(|(key, _)| self.branches.iter().any(|b| b.key == *key));
        let mut phases = Vec::with_capacity(self.branches.len());
        for b in &self.branches {
            let index = runs
                .iter()
                .position(|(key, _)| *key == b.key)
                .unwrap_or_else(|| {
                    runs.push((
                        b.key.clone(),
                        Run {
                            sample: None,
                            start: None,
                        },
                    ));
                    runs.len() - 1
                });
            phases.push(runs[index].1.tick(b.clone(), input.plot_time(stale)));
        }
        drop(runs);
        if phases.iter().any(|p| *p < 1.) {
            window.request_animation_frame();
        }
        let t = input.tones;
        let links = self.links(&t);
        let h = self.height();
        let clocks = phases.clone();
        let wires = canvas(
            |_, _, _| (),
            move |bounds, (), w, _| {
                let o = bounds.origin;
                for link in &links {
                    let c = link.ink;
                    let curve = &link.cable;
                    let width = link.width;
                    let line = curve.points.iter().map(|&[x, y]| at(o, x, y));
                    for (weight, opacity) in [(width + 7., 0.06), (width + 2., 0.15), (width, 0.79)]
                    {
                        beam(w, line.clone(), weight, alpha(c, opacity));
                    }
                    let u = (clocks[link.branch] - if link.outgoing { 0.64 } else { 0. }) / 0.31;
                    let sample = |q: f32| {
                        let [x, y] = curve.at(q);
                        at(o, x, y)
                    };
                    for at in [sample(0.), sample(1.)] {
                        dot(w, at, 3.4, c);
                    }
                    if clocks[link.branch] >= 1. || !(0.0..1.4).contains(&u) {
                        continue;
                    }
                    for j in 0..16 {
                        let a = j as f32 / 16.;
                        let q = u - 28. * (1. - a) / curve.length();
                        if (0.0..1.).contains(&q) {
                            dot(
                                w,
                                sample(q),
                                width * 0.5 + 0.9,
                                alpha(mix(c, t.strong, a), a),
                            );
                        }
                    }
                    spark(
                        w,
                        sample(u),
                        3.1,
                        c,
                        t.strong,
                        ((1.15 - u) / 0.15).clamp(0., 1.),
                    );
                }
            },
        )
        .absolute()
        .inset_0();
        let node = |col: usize,
                    i: usize,
                    n: usize,
                    label: &str,
                    detail: Option<&str>,
                    color: Rgba,
                    intensity: f32| {
            let (x, width) = COLUMNS[col];
            let y = seat(i, n, h);
            named(
                ElementId::Name(format!("{id}-{col}-{i}").into()),
                Role::Group,
                label.to_owned(),
            )
            .absolute()
            .left(px(x))
            .top(px(y - 16.))
            .w(px(width))
            .h(px(32.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded(px(9.))
            .bg(linear_gradient(
                105.,
                linear_color_stop(mix(t.raised, color, 0.16 + 0.23 * intensity), 0.),
                linear_color_stop(t.raised, 1.),
            ))
            .border_1()
            .border_color(mix(t.edge, color, 0.58 + 0.42 * intensity))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(input.fonts.small))
                    .text_color(t.strong)
                    .child(label.to_owned()),
            )
            .children(detail.map(|d| {
                div()
                    .flex_none()
                    .text_size(px(input.fonts.tiny))
                    .font_family(input.fonts.mono.clone())
                    .text_color(color)
                    .child(d.to_owned())
            }))
        };
        let mut body = named(id, Role::Image, name)
            .relative()
            .w(px(600.))
            .h(px(h))
            .child(wires)
            .child(node(0, 0, 1, &self.source, None, t.accent, 0.));
        for (i, b) in self.branches.iter().enumerate() {
            let c = if b.failed {
                t.bad
            } else if i == self.busiest {
                t.accent
            } else {
                t.info
            };
            let through = (phases[i] - 0.31) / 0.33;
            let power = (1. - (phases[i] - 0.48).abs() * 5.).max(0.);
            body = body.child(
                node(
                    1,
                    i,
                    self.branches.len(),
                    &b.label,
                    Some(&b.detail),
                    c,
                    power,
                )
                .children(
                    (0.0..1.22)
                        .contains(&through)
                        .then(|| transit(through, c, t.strong)),
                ),
            );
        }
        for (j, label) in self.destinations.iter().enumerate() {
            let failed = self.branches.iter().any(|b| b.outputs.contains(&(j, true)));
            let arrival = self
                .branches
                .iter()
                .zip(&phases)
                .filter(|(b, _)| b.outputs.iter().any(|&(dest, _)| dest == j))
                .map(|(_, phase)| (1. - (phase - 0.94).abs() / 0.06).max(0.))
                .fold(0., f32::max);
            body = body.child(node(
                2,
                j,
                self.destinations.len(),
                label,
                None,
                if failed { t.bad } else { t.good },
                arrival,
            ));
        }
        body
    }
}

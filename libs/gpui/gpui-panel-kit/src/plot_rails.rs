//! Event rails. Wrap the labels, not the geometry: each spine is drawn in
//! its own row's final bounds so endpoints meet even after text reflows.
use super::*;

#[derive(Clone, Copy)]
pub struct StatusTrace {
    t: Tones,
    u: f32,
}

impl StatusTrace {
    /// The legend carries the track's marks, but is not an event.
    pub fn still(t: Tones) -> Self {
        Self { t, u: 1. }
    }

    /// The sample should include event identity and outcome, never elapsed
    /// wall time or palette. One clock serves the entire list.
    pub fn new(
        id: &'static str,
        sample: impl PartialEq + 'static,
        t: Tones,
        now: Option<f64>,
        window: &mut Window,
        app: &mut App,
    ) -> Self {
        Self {
            t,
            u: phase(id, sample, now, window, app),
        }
    }

    pub fn item(self, index: usize, len: usize) -> Self {
        let offset = index as f32 / len.saturating_sub(1).max(1) as f32;
        Self {
            u: if len <= 1 {
                self.u
            } else {
                (self.u * 2. - offset).clamp(0., 1.)
            },
            ..self
        }
    }

    /// A through-line with one branch to a station on each row.
    pub fn branch(self, ink: Rgba, solid: bool, last: bool) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let o = b.origin;
                let height = f32::from(b.size.height);
                let p = at(o, 30., 15.);
                tile(
                    w,
                    at(o, 6., 0.),
                    2.,
                    if last { 6. } else { height },
                    0.,
                    self.t.edge,
                );
                let cable = |u: f32| at(o, 7. + 23. * u, 5. + 10. * (1. - (1. - u).powi(3)));
                beam(w, (0..=12).map(|j| cable(j as f32 / 12.)), 2., ink);
                dot(w, cable(0.), 3., ink);
                dot(w, p, 10., alpha(ink, 0.15));
                dot(w, p, 7., ink);
                dot(w, p, 5., self.t.sunken);
                if solid {
                    dot(w, p, 3.5, ink);
                }
                spark(w, cable(self.u), 3.5, ink, self.t.strong, flare(self.u));
            },
        )
        .absolute()
        .left(px(0.))
        .top(px(0.))
        .w(px(42.))
        .h_full()
    }

    /// Reuse this shape in the key as well as the track. The leading edge
    /// remains visible on disputed stages, including disputed failures.
    pub fn sector(self, fill: Rgba, edge: Rgba, disputed: bool) -> impl IntoElement + Styled {
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let width = f32::from(b.size.width);
                let o = b.origin;
                let t = self.t;
                tile(w, o, width, 18., 5., edge);
                tile(
                    w,
                    at(o, 2., 2.),
                    width - 4.,
                    14.,
                    3.,
                    if disputed { t.sunken } else { t.ground },
                );
                tile(w, at(o, 3., 3.), width - 6., 12., 2., fill);
                if disputed || fill == t.warn || fill == t.bad {
                    for j in 0..((width - 12.) / 9.).max(0.) as usize {
                        let x = 5. + j as f32 * 9.;
                        beam(
                            w,
                            [at(o, x, 14.), at(o, x + 6., 4.)],
                            2.,
                            alpha(t.sunken, 0.42),
                        );
                    }
                }
                if fill != t.line && width > 10. {
                    spark(
                        w,
                        at(o, 5. + self.u * (width - 10.), 9.),
                        3.,
                        fill,
                        t.strong,
                        flare(self.u),
                    );
                }
            },
        )
        .h(px(18.))
        .w_full()
    }

    pub fn chip(self, ink: Rgba, filled: bool, stopped: bool) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let o = b.origin;
                tile(w, o, 16., 16., 4., ink);
                tile(w, at(o, 1., 1.), 14., 14., 3., self.t.ground);
                if stopped {
                    for (a, z) in [(4., 12.), (12., 4.)] {
                        beam(w, [at(o, 4., a), at(o, 12., z)], 2., ink);
                    }
                } else if filled {
                    tile(w, at(o, 3., 3.), 10., 10., 2., ink);
                    spark(w, at(o, 8., 8.), 2.5, ink, self.t.strong, flare(self.u));
                }
            },
        )
        .size(px(16.))
        .flex_none()
    }
}

pub const COLUMN: f32 = 112.;
pub const BAR: f32 = 96.;

#[derive(Clone, PartialEq)]
pub struct Milestone {
    pub label: String,
    pub caption: String,
    pub ok: bool,
    /// Elapsed units and whether the step failed.
    pub steps: Vec<(u64, bool)>,
}

fn gap(n: usize, width: f32) -> f32 {
    (width / (3. * n.max(1) as f32)).min(2.)
}

/// Reserve hairlines for short steps, then distribute the remaining space
/// proportionally. The gap and the minimum both shrink on dense bars.
pub fn segments(weights: &[u64], width: f32) -> Vec<f32> {
    let n = weights.len();
    if n == 0 {
        return vec![];
    }
    if !width.is_finite() || width <= 0. {
        return vec![0.; n];
    }
    let room = (width - gap(n, width) * (n - 1) as f32).max(0.);
    let unit = room / n as f32;
    let floor = 4_f32.min(unit * 0.5);
    let total = weights.iter().map(|x| *x as f64).sum::<f64>();
    if total == 0. {
        return vec![unit; n];
    }
    // Don't add a minimum to every step: if they all fit, the visible
    // lengths must be exactly proportional to the reported durations.
    let weight = |x: u64| (room as f64 * x as f64 / total - floor as f64).max(0.);
    let free = weights.iter().map(|&x| weight(x)).sum::<f64>();
    weights
        .iter()
        .map(|&x| floor + (room - floor * n as f32) * (weight(x) / free) as f32)
        .collect()
}

pub fn milestones(
    id: &'static str,
    events: Vec<Milestone>,
    input: &Input<'_>,
    now: Option<f64>,
    window: &mut Window,
    app: &mut App,
) -> impl IntoElement + use<> {
    let n = events.len();
    let t = input.tones;
    let trace = StatusTrace::new(id, events.clone(), t, now, window, app);
    div()
        .flex()
        .flex_wrap()
        .children(events.into_iter().enumerate().map(|(i, event)| {
            let ink = if event.ok { t.good } else { t.bad };
            let u = trace.item(i, n).u;
            let widths = segments(&event.steps.iter().map(|s| s.0).collect::<Vec<_>>(), BAR);
            let mark = canvas(
                |_, _, _| (),
                move |b, (), w, _| {
                    let c = at(b.origin, COLUMN * 0.5, 16.);
                    let left = if i == 0 { 0. } else { -COLUMN * 0.5 };
                    let right = if i + 1 == n { 0. } else { COLUMN * 0.5 };
                    tile(w, at(c, left, -1.), right - left, 2., 0., t.edge);
                    if !widths.is_empty() {
                        tile(w, at(c, -1., 0.), 2., 21., 0., ink);
                    }
                    dot(w, c, 12., mix(t.sunken, ink, 0.28));
                    dot(w, c, 9., ink);
                    dot(w, c, 7., t.sunken);
                    dot(w, c, 4.5, ink);
                    spark(w, at(c, left * (1. - u), 0.), 4., ink, t.strong, flare(u));
                    let mut x = -BAR * 0.5;
                    for (j, (&(duration, failed), &dx)) in
                        event.steps.iter().zip(&widths).enumerate()
                    {
                        let color = if failed {
                            t.bad
                        } else if j % 2 == 0 {
                            t.info
                        } else {
                            t.accent
                        };
                        let p = at(c, x, 20.);
                        tile(w, p, dx, 14., 3., color);
                        if duration == 0 {
                            tile(w, at(p, 1., 1.), dx - 2., 12., 2., t.sunken);
                        } else {
                            tile(w, at(p, 1., 2.), dx - 2., 2., 1., alpha(t.strong, 0.48));
                        }
                        x += dx + gap(widths.len(), BAR);
                    }
                },
            )
            .w(px(COLUMN))
            .h(px(54.));
            div()
                .flex_none()
                .w(px(COLUMN))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(
                    div()
                        .font_family(input.fonts.mono.clone())
                        .text_size(px(input.fonts.small))
                        .text_color(if i + 1 == n { t.strong } else { t.soft })
                        .child(event.label),
                )
                .child(mark)
                .child(
                    div()
                        .text_center()
                        .text_size(px(input.fonts.tiny))
                        .text_color(if event.ok { t.soft } else { t.bad })
                        .child(event.caption),
                )
        }))
}

#[test]
fn dense_and_extreme_segments_stay_inside_the_column() {
    assert!(segments(&[], BAR).is_empty());
    assert_eq!(segments(&[1, 2], 0.), [0., 0.]);
    assert_eq!(segments(&[2, 1], 92.), [60., 30.]);
    for values in [vec![u64::MAX, 0, u64::MAX], vec![0; 6], vec![1; 1000]] {
        let widths = segments(&values, BAR);
        assert!(widths.iter().all(|&x| x > 0.));
        let span = widths.iter().sum::<f32>() + gap(values.len(), BAR) * (values.len() - 1) as f32;
        assert!((span - BAR).abs() < 0.01);
    }
}

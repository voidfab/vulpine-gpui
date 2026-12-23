//! Four measured cross-sections of a flow, joined by monotone ribbons.

use super::*;
use gpui::{linear_color_stop, linear_gradient};

pub const FUNNEL_W: f32 = 560.;
pub const FUNNEL_H: f32 = 140.;
pub const COL: f32 = FUNNEL_W / 4.;
/// Keep a nonzero count visible even at the bottom of a long tail.
pub const THIN: f32 = 3.;

pub fn heights(counts: &[u32; 4]) -> [f32; 4] {
    let first = counts[0].max(1) as f32;
    counts.map(|c| {
        if c == 0 {
            0.
        } else {
            (c as f32 / first * FUNNEL_H).clamp(THIN, FUNNEL_H)
        }
    })
}

pub(super) fn profile(u: f32, a: f32, b: f32) -> f32 {
    a + (b - a) * u * u * (3. - 2. * u)
}

struct CrossSections {
    start: [f32; 4],
    shown: [f32; 4],
    target: [f32; 4],
}

impl CrossSections {
    // Retarget from the last visible cross-section, never from the
    // previous answer. The words always carry the new counts.
    fn sample(&mut self, next: [f32; 4], phase: f32) -> [f32; 4] {
        if self.target != next {
            self.start = self.shown;
            self.target = next;
        }
        let t = (phase * 2.6).clamp(0., 1.);
        self.shown = if t >= 1. {
            next
        } else {
            std::array::from_fn(|i| profile(t, self.start[i], next[i]))
        };
        self.shown
    }
}

#[test]
fn retarget_keeps_the_visible_profile_and_lands_exactly() {
    let a = heights(&[6, 4, 4, 2]);
    let b = heights(&[7, 5, 5, 3]);
    let mut sections = CrossSections {
        start: a,
        shown: a,
        target: a,
    };
    let half = sections.sample(b, 0.2);
    assert!(half[3] > a[3] && half[3] < b[3]);
    assert_eq!(sections.sample(a, 0.), half);
    assert_eq!(sections.sample(a, 1.), a);
}

/// `weakest` indexes a gap, not a column. A traveling wave traces the
/// actual edges. At a zero cross-section both edges stop at the tip.
pub fn funnel(
    id: &'static str,
    counts: [u32; 4],
    weakest: Option<usize>,
    t: Tones,
    now: Option<f64>,
    window: &mut Window,
    app: &mut App,
) -> impl IntoElement + use<> {
    let time = phase(id, counts, now, window, app);
    let next = heights(&counts);
    let held = window.use_keyed_state(
        ElementId::Name(format!("{id}-sections").into()),
        app,
        |_, _| {
            std::cell::RefCell::new(CrossSections {
                start: next,
                shown: next,
                target: next,
            })
        },
    );
    let h = held.read(app).borrow_mut().sample(next, time);
    canvas(
        |_, _, _| (),
        move |b, (), w, _| {
            let o = b.origin;
            let mid = FUNNEL_H / 2.;
            let front = (time * 1.4 - 0.15) * FUNNEL_W;
            let columns = [t.info, t.accent, mix(t.accent, t.good, 0.6), t.good];
            let x = |i: usize| COL * (i as f32 + 0.5);
            for k in 0usize..5 {
                let left = k.saturating_sub(1);
                let right = k.min(3);
                if h[left] == 0. {
                    continue;
                }
                let x0 = if k == 0 { 0. } else { x(left) };
                let x1 = if k == 4 { FUNNEL_W } else { x(right) };
                let warning = k > 0 && k < 4 && weakest == Some(left);
                let (a, z) = if warning {
                    (mix(columns[left], t.warn, 0.60), t.warn)
                } else {
                    (columns[left], columns[right])
                };
                let sample = |u: f32, v: f32| {
                    at(
                        o,
                        x0 + (x1 - x0) * u,
                        mid + profile(u, h[left], h[right]) * 0.5 * v,
                    )
                };
                let points = |v: f32| (0..=32).map(move |i| sample(i as f32 / 32., v));
                // Nested transparent volumes and a distinct leading edge.
                for (r, opacity) in [(1., 0.15), (0.87, 0.10), (0.57, 0.08)] {
                    let mut path = PathBuilder::fill();
                    path.move_to(sample(0., -r));
                    for p in points(-r).skip(1).chain(points(r).rev()) {
                        path.line_to(p);
                    }
                    path.close();
                    if let Ok(path) = path.build() {
                        w.paint_path(
                            path,
                            linear_gradient(
                                90.,
                                linear_color_stop(alpha(a, opacity), 0.),
                                linear_color_stop(alpha(z, opacity), 1.),
                            ),
                        );
                    }
                }
                for side in [-1., 1.] {
                    // A fading fork shows what left the stream. It stays
                    // within the previous stage's height, outside the band.
                    if h[left] > h[right] + 2. {
                        let loss = (h[left] - h[right]) / h[left];
                        for j in 1..=22 {
                            let u = j as f32 / 23.;
                            let x = x0 + (x1 - x0) * u;
                            let level = profile(u, h[left], h[right]);
                            let peel = profile(u, 0., 1.) * (h[left] - level);
                            let p = at(o, x, mid + side * (level + peel) * 0.5);
                            let energy = (1. - (front - x).abs() / 50.).max(0.);
                            let c = if warning { t.warn } else { t.soft };
                            dot(
                                w,
                                p,
                                0.8 + energy * 1.6,
                                alpha(c, (1. - u) * (0.5 + 0.5 * loss)),
                            );
                            if energy > 0. {
                                spark(w, p, 1.8, c, t.strong, energy * loss);
                            }
                        }
                    }
                    for (v, width, opacity) in [
                        (0.95, 5., 0.11),
                        (0.98, 1.6, 0.92),
                        (0.76, 0.9, 0.48),
                        (0.52, 0.8, 0.25),
                    ] {
                        beam(w, points(side * v), width, alpha(mix(a, z, 0.5), opacity));
                    }
                    if time < 1. {
                        for (lane, speed) in [(0.95, 0.), (0.74, 22.), (0.52, 46.)] {
                            let head = front - speed;
                            for i in 0..16 {
                                let u = (head - i as f32 * 2.5 - x0) / (x1 - x0);
                                if !(0.0..1.).contains(&u) {
                                    continue;
                                }
                                let radius = profile(u, h[left], h[right]) * 0.5;
                                let strength = (1. - i as f32 / 16.) * (radius / 12.).min(1.);
                                let p = sample(u, lane * side);
                                if i == 0 {
                                    spark(w, p, 2.7, mix(a, z, u), t.strong, strength);
                                } else {
                                    dot(w, p, 1.6, alpha(t.strong, 0.8 * strength));
                                }
                            }
                        }
                    }
                }
            }
            for i in 0..4 {
                let c = if weakest == Some(i) {
                    t.warn
                } else {
                    columns[i]
                };
                let contact = (1. - (front - x(i)).abs() / 45.).max(0.);
                for tick in 1..28 {
                    dot(w, at(o, x(i), tick as f32 * 5.), 0.8, alpha(c, 0.54));
                }
                if h[i] > 0. {
                    for s in [-1., 1.] {
                        spark(
                            w,
                            at(o, x(i), mid + s * (h[i] * 0.5 - 3.).max(0.)),
                            2.6 + contact * 2.,
                            c,
                            t.strong,
                            1.,
                        );
                    }
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

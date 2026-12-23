//! A small, caller-clocked overview of the rows passing a filter. Identity
//! is the source index, not the changing index in the filtered table.

use gpui::{
    canvas, div, fill, linear_color_stop, linear_gradient, point, px, relative, size, App, Bounds,
    Div, InteractiveElement, IntoElement, ParentElement, Rgba, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use std::rc::Rc;

use crate::a11y::labeled;
use crate::focus_ring::Ringed;

use crate::{look::with_alpha, presence::blend};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub slot: f32,
    pub visible: f32,
    pub selected: f32,
    lift: f32,
}

/// For a small fixed set of samples, one bar per source row. Rows outside
/// the filter remain on a dim lower shelf so narrowing never loses context.
pub struct Sieve<const N: usize> {
    from: [Particle; N],
    to: [Particle; N],
    elapsed: f32,
}

impl<const N: usize> Sieve<N> {
    pub fn new() -> Self {
        let all = Self::targets([true; N], None);
        Self {
            from: all,
            to: all,
            elapsed: 1.,
        }
    }

    fn targets(keep: [bool; N], picked: Option<usize>) -> [Particle; N] {
        let mut slots = [keep.iter().filter(|x| **x).count(), 0];
        std::array::from_fn(|i| {
            let slot = &mut slots[usize::from(keep[i])];
            let position = *slot;
            *slot += 1;
            Particle {
                slot: position as f32,
                visible: if keep[i] { 1. } else { 0. },
                selected: if keep[i] && picked == Some(i) { 1. } else { 0. },
                lift: 0.,
            }
        })
    }

    /// Interrupted filters take off from the drawn poses, including lift.
    pub fn filter(&mut self, keep: [bool; N], picked: Option<usize>, reduce: bool) {
        let target = Self::targets(keep, picked);
        if target != self.to {
            self.from = self.poses();
            self.to = target;
            self.elapsed = 0.;
        }
        if reduce {
            self.elapsed = 1.;
        }
    }

    pub fn advance(&mut self, seconds: f32, reduce: bool) -> bool {
        self.elapsed = if reduce {
            1.
        } else {
            (self.elapsed + seconds.max(0.) / 0.62).min(1.)
        };
        self.elapsed < 1.
    }

    pub fn poses(&self) -> [Particle; N] {
        std::array::from_fn(|i| {
            let start = self.from[i];
            let end = self.to[i];
            let lag = 0.23 * i as f32 / N.max(1) as f32;
            let t = ((self.elapsed - lag) / 0.77).clamp(0., 1.);
            if t >= 1. {
                return end;
            }
            let p = t * t * (3. - 2. * t);
            let mix = |a: f32, b: f32| a + (b - a) * p;
            let arc = if start == end { 0. } else { 4. * p * (1. - p) };
            Particle {
                slot: mix(start.slot, end.slot),
                visible: mix(start.visible, end.visible),
                selected: mix(start.selected, end.selected),
                lift: mix(start.lift, 0.) + arc * (end.visible - 0.38) * 0.22,
            }
        })
    }

    /// A named button follows each passing column. The dim shelf is context only.
    /// The callback receives the original row index even while the bars are sorting.
    pub fn interactive(
        &self,
        id: &'static str,
        samples: [(Rgba, u32); N],
        labels: [SharedString; N],
        on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Div {
        let pick = Rc::new(on_pick);
        let step = 1. / N.max(1) as f32;
        let mut chart = div().relative().size_full().child(self.view(samples));
        for (i, pose) in self.poses().into_iter().enumerate() {
            if self.to[i].visible == 0. {
                continue;
            }
            let pick = pick.clone();
            let color = samples[i].0;
            chart = chart.child(
                labeled((id, i), Role::Button, labels[i].clone())
                    .value(if self.to[i].selected > 0. {
                        "expanded"
                    } else {
                        "collapsed"
                    })
                    .absolute()
                    .top_0()
                    .left(relative(pose.slot * step))
                    .w(relative(step))
                    .h_full()
                    .rounded(px(4.))
                    .ringed(Some(color))
                    .cursor_pointer()
                    .hover(move |s| s.bg(with_alpha(color, 0.10)))
                    .on_click(move |_, window, cx| pick(i, window, cx)),
            );
        }
        chart
    }

    /// Width comes from the caller. Heights are log-scaled against the
    /// whole series, not the filtered subset. Zero has only a baseline pip.
    pub fn view(&self, samples: [(Rgba, u32); N]) -> impl IntoElement + use<N> {
        let poses = self.poses();
        let peak = samples.iter().map(|s| s.1).max().unwrap_or(1).max(1);
        canvas(
            |_, _, _| (),
            move |b, (), window, _| {
                let step = f32::from(b.size.width) / N.max(1) as f32;
                let h = f32::from(b.size.height);
                if step < 3. || h < 10. {
                    return;
                }
                let white = gpui::rgb(0xffffff);
                // Rejected samples pass behind the foreground, not over it.
                let mut order: [usize; N] = std::array::from_fn(|i| i);
                order.sort_unstable_by(|&i, &j| {
                    poses[i]
                        .visible
                        .total_cmp(&poses[j].visible)
                        .then(i.cmp(&j))
                });
                for i in order {
                    let pose = poses[i];
                    let (color, reading) = samples[i];
                    let level = (reading as f32).ln_1p() / (peak as f32).ln_1p();
                    let x = (pose.slot + 0.5) * step;
                    let y = h * (0.91 - 0.11 * pose.visible - pose.lift);
                    let height = 2. + h * level * (0.11 + 0.45 * pose.visible);
                    let width = step * (0.35 + 0.19 * pose.visible + 0.18 * pose.selected);
                    let a = 0.19 + 0.81 * pose.visible;
                    let rect = |w: f32, top, ht| {
                        Bounds::new(
                            b.origin + point(px(x - w * 0.5), px(top)),
                            size(px(w), px(ht)),
                        )
                    };
                    let ink = blend(color, white, pose.selected * 0.65);
                    let energy = (pose.lift.abs() * 5. + pose.selected).min(1.);
                    for (delta, opacity) in [(12., 0.05), (6., 0.13)] {
                        let glow = rect(width + delta, y - height - delta / 2., delta + 2.);
                        window.paint_quad(
                            fill(glow, with_alpha(color, a * opacity * (1. + energy)))
                                .corner_radii(px(delta)),
                        );
                    }
                    let ramp = linear_gradient(
                        180.,
                        linear_color_stop(with_alpha(color, a * 0.93), 0.),
                        linear_color_stop(with_alpha(color, a * 0.23), 1.),
                    );
                    window.paint_quad(
                        fill(rect(width, y - height, height), ramp).corner_radii(px(2.)),
                    );
                    // Dark cuts keep the columns readable when two cross.
                    for mark in 1..=(height / 5.).floor() as usize {
                        let cut = rect(width, y - height + mark as f32 * 5., 1.);
                        window.paint_quad(fill(cut, with_alpha(gpui::rgb(0x071326), 0.65 * a)));
                    }
                    window.paint_quad(
                        fill(
                            rect(width, y - height, 2.),
                            with_alpha(blend(ink, white, energy), a),
                        )
                        .corner_radii(px(1.)),
                    );
                    if pose.selected > 0. {
                        let pin = rect(width, y + 3., 2.);
                        window.paint_quad(
                            fill(pin, with_alpha(white, pose.selected)).corner_radii(px(1.)),
                        );
                    }
                }
            },
        )
        .size_full()
    }
}

impl<const N: usize> Default for Sieve<N> {
    fn default() -> Self {
        Self::new()
    }
}

//! A tiny thermal printer for a sequence of status colors. One block of
//! perforations per result, never an encoding of the row's contents.

use gpui::{
    canvas, fill, linear_color_stop, linear_gradient, point, px, size, Bounds, IntoElement, Rgba,
    Styled,
};

use crate::{look::with_alpha, presence::blend};

/// A host-clocked finish. On an empty read, pass the outgoing colors with
/// `retract` set; the old rows are no longer mounted or actionable.
#[derive(Clone, Copy, Debug)]
pub struct Imprint {
    phase: f32,
    from: f32,
    retract: bool,
    edge: Rgba,
}

impl Imprint {
    pub fn new(elapsed: f32, reduced: bool, retract: bool, edge: Rgba) -> Self {
        Self {
            phase: if reduced {
                1.
            } else {
                (elapsed / 0.72).clamp(0., 1.)
            },
            retract,
            from: if retract { 1. } else { 0. },
            edge,
        }
    }

    pub fn moving(self) -> bool {
        self.phase < 1.
    }

    /// Keep the last impression when a stale read retains its rows, or
    /// reverse a partial feed without snapping back to a full strip.
    pub fn from_printed(mut self, fraction: f32) -> Self {
        self.from = fraction.clamp(0., 1.);
        self
    }

    pub fn printed(self) -> f32 {
        let target = if self.retract { 0. } else { 1. };
        self.from + (target - self.from) * self.ease()
    }

    fn ease(self) -> f32 {
        self.phase * self.phase * (3. - 2. * self.phase)
    }

    fn head(self) -> f32 {
        let t = self.ease();
        if self.retract {
            1. - t
        } else {
            t
        }
    }

    /// Twin reflected highlights on a measured card's side bevels.
    pub fn bevel(self) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |b, (), window, _| {
                if !self.moving() || b.size.height < px(18.) {
                    return;
                }
                let p = self.head();
                let gain = (4. * p * (1. - p)).sqrt();
                let y = b.top() + px(9.) + (b.size.height - px(18.)) * p;
                let trail = if self.retract {
                    b.bottom() - px(8.) - y
                } else {
                    y - b.top() - px(8.)
                };
                let length = trail.min(px(82.));
                let top = if self.retract { y } else { y - length };
                // A reflection crosses the surface between the two heads.
                // Keep it translucent enough to read every row through it.
                let band = Bounds::new(point(b.left(), y - px(8.)), size(b.size.width, px(16.)));
                window.paint_quad(fill(
                    band,
                    linear_gradient(
                        0.,
                        linear_color_stop(with_alpha(self.edge, 0.085 * gain), 0.),
                        linear_color_stop(with_alpha(self.edge, 0.), 1.),
                    ),
                ));
                for x in [b.left(), b.right()] {
                    for (w, a) in [(12., 0.13), (5., 0.35), (2., 1.)] {
                        let rect = Bounds::new(point(x - px(w * 0.5), top), size(px(w), length));
                        let ramp = linear_gradient(
                            if self.retract { 180. } else { 0. },
                            linear_color_stop(with_alpha(self.edge, a * gain), 0.),
                            linear_color_stop(with_alpha(self.edge, 0.), 1.),
                        );
                        window.paint_quad(fill(rect, ramp).corner_radii(px(w / 2.)));
                    }
                    for (r, a) in [(13., 0.08), (8., 0.18), (4., 0.75), (2., 1.)] {
                        let disc =
                            Bounds::new(point(x - px(r), y - px(r)), size(px(2. * r), px(2. * r)));
                        let color = if r == 2. {
                            gpui::rgb(0xffffff)
                        } else {
                            self.edge
                        };
                        window.paint_quad(
                            fill(disc, with_alpha(color, a * gain)).corner_radii(px(r)),
                        );
                    }
                }
            },
        )
        .absolute()
        .inset_0()
    }

    /// A fixed-height strip immediately below the card, with a transparent
    /// background. The caller supplies a short summary in row order.
    pub fn strip<const N: usize>(self, colors: [Rgba; N]) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |b, (), window, _| {
                if N == 0 || b.size.width < px(24.) {
                    return;
                }
                let count = (f32::from(b.size.width) / 4.).clamp(1., 140.) as usize;
                let step = b.size.width / count as f32;
                let p = self.head();
                let coverage = self.printed();
                let gain = 4. * p * (1. - p);
                let white = gpui::rgb(0xffffff);
                for i in 0..count {
                    let x = (i as f32 + 0.5) / count as f32;
                    let index = i * N / count;
                    let heat = (1. - (x - p).abs() * 7.).max(0.).powi(2) * gain;
                    let paper = if coverage == 0. || coverage == 1. {
                        coverage
                    } else {
                        ((coverage - x) * 16. + 0.5).clamp(0., 1.)
                    };
                    let density = if index > 0 && (i - 1) * N / count != index {
                        0.
                    } else {
                        paper
                    };
                    let tooth = [13., 9., 15., 7., 13., 9., 14.][i % 7];
                    let h = px(2. + density * tooth + 10. * heat);
                    let mid = b.origin.x + step * (i as f32 + 0.5);
                    let width = px(if i % 3 == 0 { 2.7 } else { 1.5 });
                    let rect = Bounds::new(
                        point(mid - width * 0.5, b.center().y - h * 0.5),
                        size(width, h),
                    );
                    let color = blend(blend(self.edge, colors[index], density), white, heat);
                    window.paint_quad(
                        fill(rect, with_alpha(color, 0.16 + density * 0.64 + heat * 0.2))
                            .corner_radii(px(0.5)),
                    );
                }
                if gain > 0. {
                    let mid = b.left() + b.size.width * p;
                    for (width, a) in [(26., 0.07), (16., 0.12), (7., 0.34), (2., 1.)] {
                        let lens = Bounds::new(
                            point(mid - px(width / 2.), b.center().y - px(14.)),
                            size(px(width), px(28.)),
                        );
                        window.paint_quad(
                            fill(lens, with_alpha(self.edge, a * gain))
                                .corner_radii(px(width * 0.5)),
                        );
                    }
                }
            },
        )
        .w_full()
        .h(px(34.))
    }
}

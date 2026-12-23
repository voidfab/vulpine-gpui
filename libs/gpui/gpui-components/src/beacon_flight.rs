//! A handoff drawn above a live pane, on the same clock as the wave underneath.

use gpui::{
    canvas, fill, linear_color_stop, linear_gradient, point, px, size, Bounds, IntoElement,
    PathBuilder, Rgba, Styled,
};
use vulpine_gpui_motion::wavefront::smooth;

use crate::look::with_alpha;
use crate::presence::blend;

/// A beacon traveling up the outside edge and into a header indicator.
/// Coordinates are in the containing surface, not the pane's clipped bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeaconFlight {
    head: f32,
    tail: f32,
    gain: f32,
}

impl BeaconFlight {
    /// `progress` is the wave's reversible progress, `bridge` the handoff's
    /// visibility (zero at both endpoints and throughout a reduced fade).
    pub fn at(progress: f64, bridge: f32) -> Option<Self> {
        (bridge > 0.).then(|| Self {
            head: smooth(0.03, 0.61, progress) as f32,
            tail: smooth(0.26, 0.79, progress) as f32,
            gain: bridge,
        })
    }

    /// The beam turns above the header so it never strikes through the title.
    pub fn layer(
        self,
        start: [f32; 2],
        target: [f32; 2],
        scale: f32,
        accent: Rgba,
        landing: Rgba,
    ) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |b, (), window, _| {
                let [sx, sy] = start;
                let [tx, ty] = target;
                let white = gpui::rgb(0xffffff);
                let at = |t: f32, strand: f32| {
                    let u = 1. - t;
                    // A continuous bend past the top corner. Separate the
                    // strands through the turn; meet exactly at both ends.
                    let trail = (t - self.tail) / (self.head - self.tail).max(0.001);
                    let twist = (t * 14.).sin() * (trail * std::f32::consts::PI).sin() * strand;
                    let x = sx + (tx - sx) * t.powi(3) * (4. - 3. * t) + 13. * twist * u;
                    let y = ty + (sy - ty) * u.powi(5) - 38. * (1. - u.powi(5)) * (1. - t.powi(12))
                        + 13. * twist * t;
                    b.origin + point(px(x * scale), px(y * scale))
                };
                let tip = at(self.head, 0.);
                if self.head > self.tail {
                    for (width, opacity, strand) in [
                        (24., 0.055, 0.),
                        (11., 0.14, 0.),
                        (4., 0.66, 0.),
                        (1.4, 0.83, -1.),
                        (1.4, 0.83, 1.),
                        (1.5, 1., 0.),
                    ] {
                        // Stagger the layers to taper the train to one hairline.
                        let begin = self.tail + (self.head - self.tail) * (width / 80.);
                        let mut path = PathBuilder::stroke(px(width * scale));
                        path.move_to(at(begin, strand));
                        for j in 1..=56 {
                            let t = begin + (self.head - begin) * j as f32 / 56.;
                            path.line_to(at(t, strand));
                        }
                        let a = opacity * self.gain;
                        let hot = if opacity == 1. { white } else { landing };
                        if let Ok(path) = path.build() {
                            window.paint_path(
                                path,
                                linear_gradient(
                                    120.,
                                    linear_color_stop(with_alpha(hot, a), 0.),
                                    linear_color_stop(with_alpha(accent, a * 0.12), 1.),
                                ),
                            );
                        }
                    }
                }
                let color = blend(accent, landing, ((self.head - 0.6) * 2.5).clamp(0., 1.));
                // The last turn winds into the socket. The ring unwinds on close.
                let contact = ((self.tail - 0.49) * 2.).clamp(0., 1.);
                if contact > 0. {
                    let r = px((6. + contact * 22.) * scale);
                    let socket = at(1., 0.);
                    let disc = Bounds::new(socket - point(r, r), size(r * 2., r * 2.));
                    window.paint_quad(
                        fill(disc, with_alpha(landing, 0.))
                            .corner_radii(r)
                            .border_widths(px(scale * 1.5))
                            .border_color(with_alpha(
                                landing,
                                0.72 * (contact * std::f32::consts::PI).sin().max(0.),
                            )),
                    );
                }
                for (r, opacity) in [
                    (27., 0.035),
                    (22., 0.065),
                    (17., 0.12),
                    (13., 0.24),
                    (7., 0.9),
                    (3., 1.),
                ] {
                    let radius = px(r * scale);
                    let disc =
                        Bounds::new(tip - point(radius, radius), size(radius * 2., radius * 2.));
                    let ink = if r == 3. { white } else { color };
                    window.paint_quad(
                        fill(disc, with_alpha(ink, opacity * self.gain)).corner_radii(radius),
                    );
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

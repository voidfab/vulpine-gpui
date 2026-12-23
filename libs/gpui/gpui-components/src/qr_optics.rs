//! Outside-only registration optics. The plate, quiet zone and encoded data
//! are not inputs to this painter; even the reveal's first frame is clear.

use gpui::{
    canvas, fill, linear_color_stop, linear_gradient, point, px, size, Bounds, IntoElement,
    PathBuilder, Rgba, Styled,
};

use crate::look::with_alpha;
use crate::presence;

/// A single mint drives the finder brackets and the matching human-readable
/// cells. No token or token-derived colors are retained by the effect.
#[derive(Clone, Copy, Debug)]
pub struct Registration {
    pub accent: Rgba,
    phase: f32,
}

impl Registration {
    pub fn new(accent: Rgba, elapsed: Option<f64>, reduced: bool) -> Self {
        let phase = if reduced {
            1.
        } else {
            elapsed
                .filter(|s| s.is_finite())
                .map_or(1., |s| (s / 0.68).clamp(0., 1.) as f32)
        };
        Self { accent, phase }
    }

    pub fn moving(self) -> bool {
        self.phase < 1.
    }

    /// Highlight the *real* character in this cell. No scrambling,
    /// substitutions or delayed display of the new value.
    pub fn light(self, index: usize, count: usize) -> f32 {
        if !self.moving() || index >= count {
            return 0.;
        }
        let offset = index as f32 / count.saturating_sub(1).max(1) as f32;
        let t = ((self.phase - 0.16 - 0.49 * offset) / 0.35).clamp(0., 1.);
        (std::f32::consts::PI * t).sin().max(0.)
    }

    /// Layer over a square QR host with at least 9% free space outside it.
    /// All marks sit outside the host; keep its overflow visible.
    pub fn finder(self) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                if self.moving() {
                    presence::ask_frame(window);
                }
                let side = f32::from(bounds.size.width.min(bounds.size.height));
                if side < 72. {
                    return;
                }
                let k = side / 340.;
                let p = (self.phase / 0.57).min(1.);
                let settle = p * p * (3. - 2. * p);
                let flash = (self.phase * std::f32::consts::PI).sin().max(0.);
                let gap = 8. + 11. * (1. - settle);
                let reach = 29. + 134. * (1. - settle);
                let white = gpui::rgb(0xffffff);
                for (sx, sy) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                    let corner = point(
                        if sx < 0. {
                            bounds.left()
                        } else {
                            bounds.right()
                        },
                        if sy < 0. {
                            bounds.top()
                        } else {
                            bounds.bottom()
                        },
                    );
                    let at = |x: f32, y: f32| {
                        corner + point(px(sx * (gap - x) * k), px(sy * (gap - y) * k))
                    };
                    // Leave the caption's lane clear below the plate, even
                    // when the brackets are fully extended on the first frame.
                    let horizontal = if sy > 0. { reach.min(54.) } else { reach };
                    for (width, a) in [(10., 0.07), (5., 0.17), (2., 0.96)] {
                        let mut trace = PathBuilder::stroke(px(width * k));
                        trace.move_to(at(horizontal, 0.));
                        trace.line_to(at(6., 0.));
                        trace.line_to(at(0., 6.));
                        trace.line_to(at(0., reach));
                        if let Ok(path) = trace.build() {
                            window.paint_path(
                                path,
                                linear_gradient(
                                    if sx == sy { 135. } else { 45. },
                                    linear_color_stop(with_alpha(self.accent, a), 0.),
                                    linear_color_stop(
                                        with_alpha(presence::blend(self.accent, white, flash), a),
                                        1.,
                                    ),
                                ),
                            );
                        }
                    }
                    if flash > 0. {
                        for tip in [at(horizontal, 0.), at(0., reach)] {
                            for (radius, opacity) in [(7., 0.18), (4., 0.48), (2., 1.)] {
                                let r = px(k * radius);
                                let disc = Bounds::new(tip - point(r, r), size(r * 2., r * 2.));
                                let color = if radius == 2. { white } else { self.accent };
                                window.paint_quad(
                                    fill(disc, with_alpha(color, flash * opacity)).corner_radii(r),
                                );
                            }
                        }
                    }
                }
            },
        )
        .absolute()
        .inset_0()
    }

    /// The same pulse that lights a character catches its lower lip.
    /// This layer belongs in the read-back cell, never over the QR.
    pub fn key_light(self, index: usize, count: usize) -> impl IntoElement {
        let gain = self.light(index, count);
        canvas(
            |_, _, _| (),
            move |b, (), window, _| {
                if gain <= 0. {
                    return;
                }
                let w = b.size.width * (0.24 + 0.52 * gain);
                let center = b.center().x;
                for (height, a) in [(9., 0.12), (5., 0.26), (2., 1.)] {
                    let r = b.size.height * (height / 120.);
                    let lip = Bounds::new(point(center - w * 0.5, b.bottom() - r), size(w, r * 2.));
                    window.paint_quad(fill(lip, with_alpha(self.accent, a * gain)).corner_radii(r));
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

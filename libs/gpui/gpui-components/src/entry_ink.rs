//! A line of type, drawn as interwoven pen strokes. Not an audio signal.

use std::f32::consts::{PI, TAU};

use gpui::{
    canvas, fill, linear_color_stop, linear_gradient, point, px, size, Bounds, IntoElement,
    PathBuilder, Pixels, Point, Rgba, Styled, Window,
};

use crate::theme::rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InkState {
    Draft,
    Warning,
    Accepted,
}

/// A decorative signature of up to 32 public characters. Never pass a secret
/// or a masked field. The accessible value remains on the text input.
#[derive(Clone, Copy)]
pub struct InkRail {
    strokes: [f32; 32],
    len: usize,
    state: InkState,
    phase: f32,
}

impl InkRail {
    /// `elapsed` is seconds since the edit or successful submission. Pass
    /// `None` for a restored value; restoring must not replay a confirmation.
    pub fn new(words: &str, state: InkState, elapsed: Option<f32>, reduced: bool) -> Self {
        let mut strokes = [0.; 32];
        let mut len = 0;
        for (slot, letter) in strokes.iter_mut().zip(words.chars()) {
            *slot = match letter {
                c if c.is_whitespace() => 0.,
                c if c.is_uppercase() => 1.,
                'p' | 'g' | 'j' | 'q' | 'y' => -0.8,
                'l' | 'b' | 't' | 'd' | 'h' | 'k' | 'f' => 0.85,
                'i' | 'r' | 's' => 0.36,
                _ => 0.59,
            };
            len += 1;
        }
        let duration = if state == InkState::Accepted {
            0.78
        } else {
            0.12
        };
        let phase = if reduced || len == 0 {
            1.
        } else {
            elapsed.map_or(1., |s| (s / duration).clamp(0., 1.))
        };
        Self {
            strokes,
            len,
            state,
            phase,
        }
    }

    pub fn moving(self) -> bool {
        self.phase < 1.
    }

    pub fn accent(self) -> Rgba {
        rgb(match self.state {
            InkState::Accepted => 0x47f6bb,
            InkState::Warning => 0xffb652,
            InkState::Draft => 0x41e1ff,
        })
    }

    /// Size the parent to the available width and about 64 points high.
    pub fn view(self) -> impl IntoElement {
        canvas(|_, _, _| (), move |b, (), window, _| self.paint(b, window)).size_full()
    }

    fn paint(self, bounds: Bounds<Pixels>, window: &mut Window) {
        let k = f32::from(bounds.size.height) / 64.;
        let width = f32::from(bounds.size.width);
        if k <= 0. || width < 80. * k {
            return;
        }
        let accent = self.accent();
        let accepted = self.state == InkState::Accepted && self.len > 0;
        let under = rgb(match self.state {
            InkState::Warning => 0xff6058,
            InkState::Draft => 0x9763ff,
            InkState::Accepted => 0x209aff,
        });
        let span = width - 48. * k;
        let at = |x: f32, y: f32| bounds.origin + point(px(14. * k + x), px((32. + y) * k));
        // Leave a clear landing pad: the last letter never becomes part of the check.
        let pitch = (span - 23. * k) / self.len.max(9) as f32;
        let ease = self.phase * self.phase * (3. - 2. * self.phase);
        let end = pitch * self.len as f32;
        let tip = if accepted {
            span * (ease * 1.18).min(1.)
        } else {
            end - pitch * (1. - ease).powi(2)
        };
        let pulse = (PI * self.phase).sin().max(0.);
        for i in 0..=72 {
            let x = (span - 17. * k) * i as f32 / 72.;
            let a = if x <= end { 0.42 } else { 0.19 };
            bead(window, at(x, 0.), k, alpha(accent, a));
        }
        if self.len == 0 {
            return;
        }
        // The contours meet on the baseline between letters. A word
        // boundary leaves a quiet length of thread rather than a peak.
        for (strand, weight, opacity) in [
            (0., 9., 0.09),
            (0., 4., 0.19),
            (-1., 1.4, 0.7),
            (-0.6, 1., 0.55),
            (-0.2, 1., 0.52),
            (0.3, 1.1, 0.66),
            (0.7, 1.3, 0.8),
            (1., 2., 1.),
        ] {
            let mut path = PathBuilder::stroke(px(weight * k));
            path.move_to(at(0., 0.));
            for (i, height) in self.strokes[..self.len].iter().enumerate() {
                for j in 1..=20 {
                    let t = j as f32 / 20.;
                    let grow = if !accepted && i + 1 == self.len {
                        1. - (1. - ease).powi(2)
                    } else {
                        1.
                    };
                    let x = (i as f32 + t * grow) * pitch;
                    let focus = (1. - (x - tip).abs() / (k * 100.)).max(0.) * pulse;
                    let twist = (TAU * t + strand * 1.35 + focus).sin();
                    let y =
                        height * (PI * t).sin() * (twist * 20. + strand * 9.) * (1. + 0.24 * focus);
                    path.line_to(at(x, y * grow));
                }
            }
            if let Ok(path) = path.build() {
                window.paint_path(
                    path,
                    linear_gradient(
                        55. + strand * 48.,
                        linear_color_stop(alpha(under, opacity), 0.),
                        linear_color_stop(alpha(accent, opacity), 1.),
                    ),
                );
            }
        }
        if self.moving() {
            for (r, a) in [(28., 0.05), (20., 0.1), (13., 0.2), (8., 0.37), (4., 1.)] {
                bead(window, at(tip, 0.), k * r, alpha(accent, pulse * a));
            }
            bead(window, at(tip, 0.), k * 2.6, alpha(rgb(0xffffff), pulse));
        }
        if accepted {
            let seal = ((self.phase - 0.66) / 0.34).clamp(0., 1.);
            bead(
                window,
                at(span, 0.),
                k * (12. + 8. * (PI * seal).sin()),
                alpha(accent, 0.19 * seal),
            );
            let mut tick = PathBuilder::stroke(px(k * 2.8));
            tick.move_to(at(span - 6. * k, 0.));
            tick.line_to(at(span - 1.5 * k, 4.5));
            tick.line_to(at(span + 6. * k, -5.));
            if let Ok(path) = tick.build() {
                window.paint_path(path, alpha(accent, seal));
            }
        }
    }
}

fn alpha(color: Rgba, a: f32) -> Rgba {
    Rgba { a, ..color }
}

fn bead(window: &mut Window, p: Point<Pixels>, radius: f32, color: Rgba) {
    let r = px(radius);
    window.paint_quad(
        fill(Bounds::new(p - point(r, r), size(r * 2., r * 2.)), color).corner_radii(r),
    );
}
